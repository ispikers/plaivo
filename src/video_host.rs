use raw_window_handle::RawWindowHandle;

pub use imp::VideoHost;
#[cfg(windows)]
pub use imp::hide_window;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Region {
    pub x: f32,
    pub bottom: f32,
    pub w: f32,
    pub h: f32,
}

pub fn create(raw: RawWindowHandle) -> Result<VideoHost, String> {
    imp::VideoHost::new(raw)
}

#[cfg(windows)]
mod imp {
    use super::{RawWindowHandle, Region};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static SHOWN: AtomicBool = AtomicBool::new(false);
    static REGION: Mutex<Option<Region>> = Mutex::new(None);
    static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

    // mpv renders into a disabled child window; GPUI's DirectComposition visual composites above it.
    pub struct VideoHost {
        app: HWND,
        host: HWND,
    }

    impl VideoHost {
        pub fn new(raw: RawWindowHandle) -> Result<Self, String> {
            let RawWindowHandle::Win32(h) = raw else {
                return Err("not a Win32 window".into());
            };
            let app = h.hwnd.get() as HWND;
            // SAFETY: app is GPUI's live window; class and wc outlive the calls that read them.
            unsafe {
                let class: Vec<u16> = "PlaivoVideoHost\0".encode_utf16().collect();
                let instance = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    hInstance: instance,
                    lpszClassName: class.as_ptr(),
                    hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
                    ..std::mem::zeroed()
                };
                RegisterClassW(&raw const wc);
                // Without WS_CLIPCHILDREN a paused mpv re-renders its frame continuously (~30% of a core).
                let host = CreateWindowExW(
                    WS_EX_NOPARENTNOTIFY,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                    0,
                    0,
                    1,
                    1,
                    app,
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if host.is_null() {
                    return Err("CreateWindowExW failed".into());
                }
                SetWindowSubclass(app, Some(follow), 1, host as usize);
                Ok(Self { app, host })
            }
        }

        pub fn wid(&self) -> i64 {
            self.host as i64
        }

        pub fn set_visible(&self, on: bool) {
            SHOWN.store(on, Ordering::Relaxed);
            if on {
                place(self.app, self.host);
            }
            // SAFETY: host is the child window this VideoHost owns.
            unsafe { ShowWindow(self.host, if on { SW_SHOWNA } else { SW_HIDE }) };
        }

        pub fn sync(&self) {
            place(self.app, self.host);
        }

        pub fn set_region(&self, region: Option<Region>) {
            *REGION.lock().unwrap() = region;
            self.sync();
        }

        pub fn set_cursor_hidden(&self, hidden: bool) {
            CURSOR_HIDDEN.store(hidden, Ordering::Relaxed);
            // SAFETY: SetCursor accepts null, and IDC_ARROW is a system cursor.
            unsafe {
                SetCursor(if hidden {
                    std::ptr::null_mut()
                } else {
                    LoadCursorW(std::ptr::null_mut(), IDC_ARROW)
                })
            };
        }
    }

    impl Drop for VideoHost {
        fn drop(&mut self) {
            // SAFETY: app outlives this VideoHost and host is ours to destroy; the subclass is removed first.
            unsafe {
                RemoveWindowSubclass(self.app, Some(follow), 1);
                DestroyWindow(self.host);
            }
        }
    }

    pub fn hide_window(raw: RawWindowHandle) {
        if let RawWindowHandle::Win32(h) = raw {
            // SAFETY: the handle comes from a live GPUI window.
            unsafe { ShowWindow(h.hwnd.get() as HWND, SW_HIDE) };
        }
    }

    fn place(app: HWND, host: HWND) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: app is GPUI's live window and rc is a valid RECT.
        unsafe { GetClientRect(app, &raw mut rc) };
        let (x, y, w, h) = match *REGION.lock().unwrap() {
            None => (0, 0, rc.right, rc.bottom),
            Some(r) => {
                // SAFETY: app is GPUI's live window.
                let k = unsafe { GetDpiForWindow(app) } as f32 / 96.0;
                let px = |v: f32| (v * k).round() as i32;
                (
                    px(r.x),
                    rc.bottom - px(r.bottom) - px(r.h),
                    px(r.w),
                    px(r.h),
                )
            }
        };
        // SAFETY: host is the child window this VideoHost owns.
        unsafe { SetWindowPos(host, HWND_BOTTOM, x, y, w.max(1), h.max(1), SWP_NOACTIVATE) };
    }

    unsafe extern "system" fn follow(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _id: usize,
        data: usize,
    ) -> LRESULT {
        // SAFETY: Windows calls this with a live hwnd, and data is the host HWND registered in new.
        unsafe {
            if msg == WM_SIZE && SHOWN.load(Ordering::Relaxed) {
                place(hwnd, data as HWND);
            }
            // GPUI sets the cursor on every WM_SETCURSOR; while the player has hidden it, answer first.
            if msg == WM_SETCURSOR
                && (lp & 0xffff) as u32 == HTCLIENT
                && CURSOR_HIDDEN.load(Ordering::Relaxed)
            {
                SetCursor(std::ptr::null_mut());
                return 1;
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{RawWindowHandle, Region};
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSBox, NSBoxType, NSColor, NSCursor, NSEvent, NSTitlePosition,
        NSView, NSWindow, NSWindowOrderingMode,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use std::cell::Cell;

    // mpv's Metal layer lives here (deps/mpv-macos-embed.patch adds --wid to macvk), below GPUI's transparent view.
    pub struct VideoHost {
        view: Retained<NSView>,
        backdrop: Retained<NSBox>,
        cursor_hidden: Cell<bool>,
    }

    impl VideoHost {
        pub fn new(raw: RawWindowHandle) -> Result<Self, String> {
            let RawWindowHandle::AppKit(h) = raw else {
                return Err("not an AppKit window".into());
            };
            let mtm =
                MainThreadMarker::new().ok_or("video host must be created on the main thread")?;
            // SAFETY: GPUI's AppKit handle points at its live NSView.
            let gpui: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
            // SAFETY: MainThreadMarker above proves this runs on the main thread.
            let content = unsafe { gpui.superview() }.ok_or("GPUI view has no superview")?;
            // Black under everything: GPUI presents independently of AppKit's resize commit, so a gap would show the desktop.
            let backdrop = NSBox::initWithFrame(mtm.alloc(), content.bounds());
            backdrop.setBoxType(NSBoxType::Custom);
            backdrop.setTitlePosition(NSTitlePosition::NoTitle);
            backdrop.setBorderWidth(0.0);
            backdrop.setFillColor(&NSColor::blackColor());
            backdrop.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            content.addSubview_positioned_relativeTo(
                &backdrop,
                NSWindowOrderingMode::Below,
                Some(gpui),
            );
            let view = NSView::initWithFrame(mtm.alloc(), content.bounds());
            view.setHidden(true);
            content.addSubview_positioned_relativeTo(
                &view,
                NSWindowOrderingMode::Below,
                Some(gpui),
            );
            let host = Self {
                view,
                backdrop,
                cursor_hidden: Cell::new(false),
            };
            host.set_region(None);
            Ok(host)
        }

        pub fn wid(&self) -> i64 {
            Retained::as_ptr(&self.view) as i64
        }

        pub fn set_visible(&self, on: bool) {
            self.view.setHidden(!on);
        }

        pub fn set_region(&self, region: Option<Region>) {
            // SAFETY: VideoHost only lives on the main thread, where GPUI runs.
            let Some(content) = (unsafe { self.view.superview() }) else {
                return;
            };
            let (frame, mask) = match region {
                None => (
                    content.bounds(),
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                ),
                Some(r) => (
                    NSRect::new(
                        NSPoint::new(f64::from(r.x), f64::from(r.bottom)),
                        NSSize::new(f64::from(r.w), f64::from(r.h)),
                    ),
                    NSAutoresizingMaskOptions::ViewMaxXMargin
                        | NSAutoresizingMaskOptions::ViewMaxYMargin,
                ),
            };
            self.view.setAutoresizingMask(mask);
            self.view.setFrame(frame);
        }

        // hide/unhide are counted, so only real transitions may call them; setHiddenUntilMouseMoves is undone by AppKit on fullscreen transitions.
        pub fn set_cursor_hidden(&self, hidden: bool) {
            let hidden = hidden && self.under_cursor();
            if self.cursor_hidden.replace(hidden) == hidden {
                return;
            }
            if hidden {
                NSCursor::hide();
            } else {
                NSCursor::unhide();
            }
        }

        fn under_cursor(&self) -> bool {
            let (Some(window), Some(mtm)) = (self.view.window(), MainThreadMarker::new()) else {
                return false;
            };
            NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(
                NSEvent::mouseLocation(),
                0,
                mtm,
            ) == window.windowNumber()
        }
    }

    impl Drop for VideoHost {
        fn drop(&mut self) {
            self.view.removeFromSuperview();
            self.backdrop.removeFromSuperview();
        }
    }
}
