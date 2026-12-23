use gpui::{App, Bounds, DisplayId, Window, WindowBounds, point, px, size};
use plaivo_core::store;
use serde::{Deserialize, Serialize};
use std::mem::{Discriminant, discriminant};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Placement {
    display: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

fn path() -> PathBuf {
    store::config_dir().join("window.json")
}

pub fn load() -> Option<Placement> {
    store::read_json(&path())
}

pub struct Tracker {
    last: Option<Placement>,
    mode: Discriminant<WindowBounds>,
}

impl Tracker {
    pub fn new(window: &Window, cx: &App) -> Self {
        let mut tracker = Self {
            last: None,
            mode: discriminant(&window.window_bounds()),
        };
        tracker.update(window, cx);
        tracker
    }

    // Every move and resize step lands here, and finding the display enumerates all monitors.
    pub fn bounds_changed(&mut self, window: &Window, cx: &App) {
        if discriminant(&window.window_bounds()) != self.mode {
            self.update(window, cx);
        }
    }

    pub fn update(&mut self, window: &Window, cx: &App) {
        let bounds = window.window_bounds();
        self.mode = discriminant(&bounds);
        let display = window
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|u| u.to_string());
        if let Some(p) = resolve(self.last.as_ref(), bounds, display) {
            self.last = Some(p);
        }
    }

    pub fn save(&self) {
        if let Some(p) = &self.last {
            store::write_json(&path(), p);
        }
    }
}

// Full screen reports where the window returns to, but not on which display or whether maximized.
fn resolve(
    last: Option<&Placement>,
    bounds: WindowBounds,
    display: Option<String>,
) -> Option<Placement> {
    let last_display = || last.map(|p| p.display.clone());
    let (b, display, maximized) = match bounds {
        WindowBounds::Windowed(b) => (b, display.or_else(last_display), false),
        WindowBounds::Maximized(b) => (b, display.or_else(last_display), true),
        WindowBounds::Fullscreen(b) => (b, last_display(), last.is_some_and(|p| p.maximized)),
    };
    Some(Placement {
        display: display?,
        x: b.origin.x.as_f32(),
        y: b.origin.y.as_f32(),
        width: b.size.width.as_f32(),
        height: b.size.height.as_f32(),
        maximized,
    })
}

// shortcut: trusts saved bounds on a connected display even if its resolution shrank; clamp to the display if that bites.
pub fn restore(saved: Option<&Placement>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let found = saved.and_then(|p| {
        let display = cx
            .displays()
            .into_iter()
            .find(|d| d.uuid().is_ok_and(|u| u.to_string() == p.display))?;
        let b = Bounds::new(point(px(p.x), px(p.y)), size(px(p.width), px(p.height)));
        let bounds = if p.maximized {
            WindowBounds::Maximized(b)
        } else {
            WindowBounds::Windowed(b)
        };
        Some((bounds, Some(display.id())))
    });
    found.unwrap_or_else(|| {
        let b = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        (WindowBounds::Windowed(b), None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_screen_keeps_the_display_and_maximized_state_but_takes_new_bounds() {
        let at = |y| Bounds::new(point(px(10.), px(y)), size(px(800.), px(600.)));
        let full = WindowBounds::Fullscreen(at(112.));
        assert_eq!(resolve(None, full, Some("b".into())), None);

        let last = resolve(None, WindowBounds::Maximized(at(-16.)), Some("a".into()));
        let expected = resolve(None, WindowBounds::Maximized(at(112.)), Some("a".into()));
        assert_eq!(resolve(last.as_ref(), full, Some("b".into())), expected);
    }

    #[test]
    fn an_unknown_display_falls_back_to_the_last_one() {
        let bounds = WindowBounds::Windowed(Bounds::default());
        assert_eq!(resolve(None, bounds, None), None);
        let last = resolve(None, bounds, Some("a".into()));
        assert_eq!(resolve(last.as_ref(), bounds, None), last);
    }
}
