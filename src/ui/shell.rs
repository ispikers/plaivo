use crate::app::{Choice, Nav, Page, Plaivo, Status};
use crate::plex::ItemKind;
use crate::ui::input;
use crate::ui::theme::{self, Icon};
use crate::ui::widgets::{icon, pill, scroll_handle, scrollbar, shadow};
use crate::{keymap, menu};
use gpui::{
    Action, AnyElement, AnyView, App, Context, DispatchPhase, ElementId, Entity, EventEmitter,
    FontWeight, Hsla, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, NavigationDirection,
    SharedString, StyleRefinement, Subscription, Window, canvas, div, prelude::*, px, rgb,
};
use std::time::{Duration, Instant};

const SIDEBAR_ANIM: Duration = Duration::from_millis(180);

pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(4)
}

fn elapsed(start: Option<Instant>, dur: Duration) -> f32 {
    start.map_or(1., |t0| {
        (t0.elapsed().as_secs_f32() / dur.as_secs_f32()).min(1.)
    })
}

pub fn progress(start: Option<Instant>, dur: Duration, window: &mut Window) -> f32 {
    let p = elapsed(start, dur);
    if p < 1. {
        window.request_animation_frame();
    }
    p
}

// The page is a cached view, so a miniplayer tick, overlay or toast (drawn here) doesn't rebuild it.
pub struct Root {
    pub app: Entity<Plaivo>,
    page_dirty: bool,
    _subs: [Subscription; 2],
}

pub struct MiniTick;

impl EventEmitter<MiniTick> for Plaivo {}

impl Root {
    pub fn new(app: Entity<Plaivo>, cx: &mut Context<Self>) -> Self {
        let subs = [
            cx.subscribe(&app, |_, _, _: &MiniTick, cx| cx.notify()),
            cx.observe(&app, |this, _, _| this.page_dirty = true),
        ];
        Self {
            app,
            page_dirty: false,
            _subs: subs,
        }
    }

    fn on_app<E>(
        f: fn(&mut Plaivo, &E, &mut Window, &mut Context<Plaivo>),
    ) -> impl Fn(&mut Self, &E, &mut Window, &mut Context<Self>) {
        move |this, ev, window, cx| this.app.update(cx, |app, cx| f(app, ev, window, cx))
    }

    fn player<A: Action>(
        f: fn(&mut Plaivo, &mut Window, &mut Context<Plaivo>),
    ) -> impl Fn(&mut Self, &A, &mut Window, &mut Context<Self>) {
        move |this, _, window, cx| {
            this.app.update(cx, |app, cx| {
                app.wake_controls(cx);
                f(app, window, cx);
                cx.notify();
            });
        }
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page_dirty = std::mem::take(&mut self.page_dirty);
        let (page, typing, focus, mini, overlays, toast) = self.app.update(cx, |app, cx| {
            if app.start_frame(window, page_dirty) {
                let id = cx.entity_id();
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
            let mini = app.mini_shown().then(|| app.render_mini(cx));
            let notice = app.notice_open();
            let overlays = match app.page {
                Page::Splash => Vec::new(),
                Page::Player if !notice => Vec::new(),
                _ => app.render_overlays(window, cx),
            };
            let lift = if mini.is_some() { theme::MINI_BAR } else { 0. };
            let toast = app
                .toast
                .clone()
                .map(|msg| app.render_toast(msg, lift, cx).into_any_element());
            let typing = notice || app.language_picker_open();
            (app.page, typing, app.focus.clone(), mini, overlays, toast)
        });
        let context = match page {
            Page::Player if !typing => Some(keymap::PLAYER),
            Page::Logs => Some(keymap::LOGS),
            _ => None,
        };
        div()
            .id("root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(theme::FONT)
            .text_color(theme::text())
            .text_size(px(14.))
            .track_focus(&focus)
            .when_some(context, gpui::InteractiveElement::key_context)
            .on_key_down(cx.listener(Self::on_app(Plaivo::on_key)))
            .on_key_up(cx.listener(Self::on_app(Plaivo::on_key_up)))
            .on_action(cx.listener(Self::on_app(Plaivo::cancel)))
            .on_action(cx.listener(Self::on_app(Plaivo::go_back)))
            .on_action(cx.listener(Self::on_app(Plaivo::go_forward)))
            .when(page == Page::Player, |d| {
                use keymap::*;
                d.on_action(
                    cx.listener(Self::player::<TogglePause>(|app, _, _| app.toggle_pause())),
                )
                .on_action(cx.listener(Self::player::<SeekBack>(|app, _, _| {
                    app.seek_by(-app.seek_step(false));
                })))
                .on_action(cx.listener(Self::player::<SeekForward>(|app, _, _| {
                    app.seek_by(app.seek_step(false));
                })))
                .on_action(cx.listener(Self::player::<SeekBackLarge>(|app, _, _| {
                    app.seek_by(-app.seek_step(true));
                })))
                .on_action(cx.listener(Self::player::<SeekForwardLarge>(|app, _, _| {
                    app.seek_by(app.seek_step(true));
                })))
                .on_action(cx.listener(Self::player::<VolumeUp>(|app, _, cx| {
                    app.nudge_volume(5., cx);
                })))
                .on_action(cx.listener(Self::player::<VolumeDown>(|app, _, cx| {
                    app.nudge_volume(-5., cx);
                })))
                .on_action(
                    cx.listener(Self::player::<ToggleMute>(|app, _, cx| app.toggle_mute(cx))),
                )
                .on_action(cx.listener(Self::player::<SkipMarker>(|app, _, _| app.skip_marker())))
                .on_action(cx.listener(Self::player::<AcceptPrompt>(|app, _, cx| {
                    app.accept_prompt(cx);
                })))
                .on_action(cx.listener(Self::player::<CancelPrompt>(|app, _, _| {
                    app.cancel_prompt();
                })))
                .on_action(cx.listener(Self::player::<NextItem>(|app, _, cx| {
                    app.play_neighbor(1, cx);
                })))
                .on_action(cx.listener(Self::player::<PreviousItem>(|app, _, cx| {
                    app.play_neighbor(-1, cx);
                })))
            })
            .when(page == Page::Logs, |d| {
                d.on_action(cx.listener(Self::on_app(|app, _: &input::Copy, _, cx| {
                    app.copy_logs(cx);
                })))
                .on_action(cx.listener(Self::on_app(
                    |app, _: &input::SelectAll, _, cx| {
                        let span = crate::logging::span();
                        app.log_selection = Some((span.start, span.end.saturating_sub(1)));
                        cx.notify();
                    },
                )))
            })
            .on_action(cx.listener(|this, _: &menu::OpenSettings, _, cx| {
                this.app.update(cx, |app, cx| {
                    if !matches!(app.page, Page::Splash | Page::Auth) {
                        app.open_from_player(Nav::Settings(None), cx);
                    }
                });
            }))
            .on_action(cx.listener(Self::on_app(
                |app, _: &menu::ToggleFullScreen, window, cx| {
                    if app.page == Page::Player {
                        app.wake_controls(cx);
                        cx.notify();
                    }
                    window.toggle_fullscreen();
                },
            )))
            .on_action(|_: &menu::Minimize, window, _| window.minimize_window())
            .on_action(|_: &menu::Zoom, window, _| window.zoom_window())
            .child(
                AnyView::from(self.app.clone())
                    .cached(StyleRefinement::default().flex_1().min_h_0().w_full()),
            )
            .children(mini)
            .children(overlays)
            .children(toast)
            .child(
                canvas(
                    |_, _, _| {},
                    |_, (), window, _| window.on_mouse_event(mouse_nav),
                )
                .absolute(),
            )
    }
}

// Registered on the window rather than an element so it fires over occluding bars, panels and menus.
fn mouse_nav(ev: &MouseDownEvent, phase: DispatchPhase, window: &mut Window, cx: &mut App) {
    if phase != DispatchPhase::Bubble {
        return;
    }
    match ev.button {
        MouseButton::Navigate(NavigationDirection::Back) => {
            window.dispatch_action(keymap::GoBack.boxed_clone(), cx);
        }
        MouseButton::Navigate(NavigationDirection::Forward) => {
            window.dispatch_action(keymap::GoForward.boxed_clone(), cx);
        }
        _ => {}
    }
}

impl Render for Plaivo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let standalone = self.add_server_standalone();
        let content = match self.page {
            Page::Splash => self.render_splash(),
            Page::Auth => self.render_auth(cx),
            Page::Player => self.render_player(window, cx),
            Page::AddServer if standalone => self.render_add_server(window, cx),
            _ => self.render_chrome(window, cx),
        };
        let background: Option<Hsla> = match self.page {
            Page::Player if self.player.video_ready => None,
            Page::Player | Page::Splash => Some(rgb(0x000000).into()),
            _ => Some(theme::bg().into()),
        };
        div()
            .size_full()
            .when_some(background, gpui::Styled::bg)
            .child(content)
    }
}

impl Plaivo {
    // Per-frame setup, run by `Root` even when the page is served from cache; true while an image fades in.
    fn start_frame(&mut self, window: &Window, page_dirty: bool) -> bool {
        theme::apply(self.settings.theme, window.appearance());
        self.scale = window.scale_factor();
        self.viewport_w = (f32::from(window.viewport_size().width) * self.scale) as u32;
        // A cached page draws no images, so advancing here would strip the eviction guard from on-screen art.
        if page_dirty {
            self.lru.start_frame();
        }
        self.arrivals
            .retain(|_, t| t.elapsed() < crate::app::IMAGE_FADE);
        self.arrivals.keys().any(|k| self.lru.used_last_frame(k))
    }

    pub fn sidebar_width(&self) -> f32 {
        if matches!(self.page, Page::Detail | Page::HubList) {
            0.
        } else if self.settings.sidebar_compact {
            theme::SIDEBAR_COMPACT
        } else {
            theme::SIDEBAR
        }
    }

    fn in_chrome(&self) -> bool {
        !matches!(self.page, Page::Splash | Page::Auth | Page::Player)
            && !self.add_server_standalone()
    }

    fn mini_shown(&self) -> bool {
        self.in_chrome() && self.player.mini && self.playing()
    }

    fn sub_page(&self) -> bool {
        match self.page {
            Page::Detail | Page::HubList | Page::Licenses | Page::Logs => true,
            Page::Settings => self.settings_page.is_some(),
            Page::Downloads => self.offline_view.is_some(),
            Page::Library => matches!(self.nav.last(), Some(Nav::Collection(..))),
            Page::AddServer => self.nav.len() > 1 && !self.add_server_standalone(),
            _ => false,
        }
    }

    fn seek_step(&self, large: bool) -> f64 {
        if large {
            f64::from(self.settings.seek_large)
        } else {
            f64::from(self.settings.seek_small)
        }
    }

    fn nudge_volume(&mut self, delta: f64, cx: &mut Context<Self>) {
        self.set_volume(self.player.volume + delta);
        self.hint_volume(cx);
    }

    fn cancel(&mut self, _: &keymap::Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_overlays() {
            return cx.notify();
        }
        match self.page {
            Page::Player => {
                self.wake_controls(cx);
                if self.language_picker_open() {
                    self.player.sub_search.picking = false;
                } else if self.player.panel.is_some() {
                    self.player.panel = None;
                } else if window.is_fullscreen() {
                    window.toggle_fullscreen();
                } else if self.settings.stop_on_close {
                    self.stop_playback(cx);
                } else {
                    self.minimize_player(cx);
                }
            }
            Page::Logs if self.log_selection.is_some() => self.log_selection = None,
            _ if self.override_list_open() => self.close_override_list(),
            _ if self.sub_page() => self.back(cx),
            _ => return,
        }
        cx.notify();
    }

    fn go_back(&mut self, _: &keymap::GoBack, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Player {
            self.cancel(&keymap::Cancel, window, cx);
        } else if self.close_overlays() {
            cx.notify();
        } else if self.in_chrome() && self.nav.len() > 1 {
            self.back(cx);
        }
    }

    fn go_forward(&mut self, _: &keymap::GoForward, _: &mut Window, cx: &mut Context<Self>) {
        if self.close_overlays() {
            cx.notify();
        } else if self.in_chrome() {
            self.forward(cx);
        }
    }

    // Space stays a raw key: tap pauses on release and hold boosts, which a binding can't express.
    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Splash && self.notice_open() {
            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                self.dialog = None;
                cx.notify();
            }
            return cx.stop_propagation();
        }
        if self.override_list_open() && self.override_language_key(&ev.keystroke, cx) {
            return cx.stop_propagation();
        }
        if let Some(kind) = self.language_list_open()
            && self.language_list_key(kind, &ev.keystroke, cx)
        {
            return cx.stop_propagation();
        }
        if self.page != Page::Player {
            return;
        }
        if self.language_picker_open() && self.subtitle_language_key(&ev.keystroke, cx) {
            return cx.stop_propagation();
        }
        if ev.keystroke.key != "space" {
            return self.wake_controls(cx);
        }
        if !ev.is_held {
            self.view.space_down = true;
        } else if self.view.space_down {
            self.start_boost();
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn on_key_up(&mut self, ev: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key != "space" || !std::mem::take(&mut self.view.space_down) {
            return;
        }
        if !self.end_boost() && self.page == Page::Player {
            self.toggle_pause();
            self.wake_controls(cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn render_toast(
        &self,
        msg: SharedString,
        lift: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .absolute()
            .bottom(px(24. + lift))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("toast")
                    .occlude()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss_toast(cx)))
                    .max_w(px(560.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(12.))
                    .bg(theme::surface())
                    .shadow(shadow(16., 0.5))
                    .text_color(theme::text())
                    .child(msg),
            )
    }

    fn render_chrome(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = match self.page {
            Page::Servers => self.render_servers(window, cx),
            Page::Home => self.render_home(window, cx),
            Page::Library => self.render_library(window, cx),
            Page::HubList => self.render_hub_list(window, cx),
            Page::Search => self.render_search(window, cx),
            Page::Detail => self.render_detail(window, cx),
            Page::Settings => self.render_settings_page(cx),
            Page::Licenses => self.render_licenses(cx),
            Page::Logs => self.render_logs(cx),
            Page::AddServer => self.render_add_server(window, cx),
            Page::Downloads => self.render_downloads(window, cx),
            Page::Watch => self.render_watch(window, cx),
            Page::Splash | Page::Auth | Page::Player => div().into_any_element(),
        };
        let sidebar = (self.sidebar_width() > 0.).then(|| self.render_sidebar(window, cx));
        div()
            .size_full()
            .flex()
            .bg(theme::bg())
            .children(sidebar)
            .child(div().flex_1().min_w_0().h_full().relative().child(page))
            .into_any_element()
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.settings.sidebar_compact.toggle();
        self.save_settings_soon(cx);
        let shown = ease_out(elapsed(self.view.sidebar_anim, SIDEBAR_ANIM));
        let now = Instant::now();
        // Inverts ease_out so a reversal mid-animation starts from the current width.
        let start = now.checked_sub(SIDEBAR_ANIM.mul_f32(1. - shown.powf(0.25)));
        self.view.sidebar_anim = Some(start.unwrap_or(now));
        cx.notify();
    }

    fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.settings.sidebar_compact;
        let p = ease_out(progress(self.view.sidebar_anim, SIDEBAR_ANIM, window));
        let (from, to) = if compact {
            (theme::SIDEBAR, theme::SIDEBAR_COMPACT)
        } else {
            (theme::SIDEBAR_COMPACT, theme::SIDEBAR)
        };
        let width = from + (to - from) * p;
        let label_alpha = if compact { 1. - p } else { p };
        let item = |id: ElementId, i: Icon, label: SharedString, selected: bool| {
            div()
                .id(id)
                .h(px(40.))
                .w_full()
                .flex_none()
                .rounded(px(10.))
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(12.))
                .pl(px(14.))
                .cursor_pointer()
                .when(selected, |d| d.bg(theme::tint(0.10)))
                .when(!selected, |d| d.hover(|s| s.bg(theme::tint(0.05))))
                .child(icon(
                    i,
                    20.,
                    if selected {
                        Hsla::from(theme::accent())
                    } else {
                        theme::muted()
                    },
                ))
                .child(
                    div()
                        .flex_none()
                        .w(px(150.))
                        .opacity(label_alpha)
                        .text_size(px(14.))
                        .whitespace_nowrap()
                        .truncate()
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if selected {
                            Hsla::from(theme::text())
                        } else {
                            theme::muted()
                        })
                        .child(label),
                )
        };
        let groups = self.sections_in_order(false);
        let multi = groups.len() > 1;
        let active = if self.page == Page::Library {
            self.nav
                .iter()
                .rev()
                .take_while(|n| matches!(n, Nav::Library(..) | Nav::Collection(..)))
                .find_map(|n| match n {
                    Nav::Library(server, section) => Some((server.as_str(), section.as_str())),
                    _ => None,
                })
        } else {
            None
        };
        let libs_scroll = scroll_handle("libs", window, cx);
        let mut libs = div()
            .id("libs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&libs_scroll)
            .flex()
            .flex_col()
            .gap(px(2.));
        let mut n = 0usize;
        for (server_name, rows) in groups {
            if multi {
                libs = libs.child(
                    div()
                        .h(px(28.))
                        .flex_none()
                        .flex()
                        .items_end()
                        .pb(px(4.))
                        .pl(px(14.))
                        .opacity(label_alpha)
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::muted())
                        .whitespace_nowrap()
                        .child(server_name.to_owned()),
                );
            }
            for x in rows {
                let selected = active == Some((x.server.as_str(), x.key.as_str()));
                let (server, key) = (x.server.clone(), x.key.clone());
                libs = libs.child(
                    item(
                        ("lib", n).into(),
                        if x.kind == ItemKind::Movie {
                            Icon::Movie
                        } else {
                            Icon::Tv
                        },
                        x.title.clone(),
                        selected,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(Nav::Library(server.clone(), key.clone()), true, cx);
                    })),
                );
                n += 1;
            }
        }
        let fullscreen = window.is_fullscreen();
        div()
            .w(px(width))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .border_r_1()
            .border_color(theme::outline())
            .bg(theme::bg())
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(12.))
            .pt(px(16.))
            .child(
                item("menu".into(), Icon::Menu, "Plaivo".into(), false)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
            )
            .child(div().h(px(8.)).flex_none())
            .child(
                item(
                    "home".into(),
                    Icon::Home,
                    "Home".into(),
                    self.page == Page::Home,
                )
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Nav::Home, true, cx))),
            )
            .child(
                item(
                    "search".into(),
                    Icon::Search,
                    "Search".into(),
                    self.page == Page::Search,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.navigate(Nav::Search, true, cx);
                    let focus = this.search.read(cx).focus.clone();
                    window.focus(&focus, cx);
                })),
            )
            .when(self.account.token.is_some(), |d| {
                let on = self.page == Page::Library && self.nav.last() == Some(&Nav::Watchlist);
                d.child(
                    item("watchlist".into(), Icon::Bookmark, "Watchlist".into(), on).on_click(
                        cx.listener(|this, _, _, cx| this.navigate(Nav::Watchlist, true, cx)),
                    ),
                )
            })
            .child(
                item(
                    "watch".into(),
                    Icon::Group,
                    "Watch Together".into(),
                    self.page == Page::Watch,
                )
                .on_click(cx.listener(|this, _, _, cx| this.navigate(Nav::Watch, true, cx))),
            )
            .child(
                item(
                    "downloads".into(),
                    Icon::Download,
                    "Downloads".into(),
                    self.page == Page::Downloads,
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.navigate(Nav::Downloads(None), true, cx)),
                ),
            )
            .child(
                div()
                    .h(px(36.))
                    .flex_none()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .bottom(px(6.))
                            .left(px(12.))
                            .opacity(label_alpha)
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::muted())
                            .whitespace_nowrap()
                            .child("LIBRARIES"),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(12.))
                            .left(px(12.))
                            .w(px(24.))
                            .h(px(1.))
                            .opacity(1. - label_alpha)
                            .bg(theme::outline()),
                    ),
            )
            .child(libs.child(scrollbar(&libs_scroll)))
            .child(
                item(
                    "fullscreen".into(),
                    if fullscreen {
                        Icon::FullscreenExit
                    } else {
                        Icon::Fullscreen
                    },
                    if fullscreen {
                        "Exit fullscreen"
                    } else {
                        "Fullscreen"
                    }
                    .into(),
                    false,
                )
                .on_click(|_, window, _| window.toggle_fullscreen()),
            )
            .child(
                item(
                    "settings".into(),
                    Icon::Settings,
                    "Settings".into(),
                    matches!(self.page, Page::Settings | Page::Licenses | Page::Logs),
                )
                .relative()
                .when(self.updates.attention(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .left(px(30.))
                            .size(px(8.))
                            .rounded_full()
                            .bg(theme::accent()),
                    )
                })
                .on_click(
                    cx.listener(|this, _, _, cx| this.navigate(Nav::Settings(None), true, cx)),
                ),
            )
    }

    fn render_splash(&self) -> AnyElement {
        let rows = self.splash.iter().flat_map(|s| &s.servers);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(logo())
            .child(div().h(px(36.)))
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(theme::muted())
                    .child("Connecting to servers…"),
            )
            .children(rows.map(|(_, name, status)| {
                let status = *status;
                let dot = match status {
                    Status::Pending => div().size(px(8.)).rounded_full().bg(theme::muted()),
                    Status::Ok => div()
                        .size(px(14.))
                        .rounded_full()
                        .bg(rgb(0x2E9E5B))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Check, 10., rgb(0xFFFFFF))),
                    Status::Error => div()
                        .size(px(14.))
                        .rounded_full()
                        .bg(rgb(0xD9453B))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Close, 10., rgb(0xFFFFFF))),
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(14.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(dot),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(if status == Status::Error {
                                theme::muted()
                            } else {
                                theme::text().into()
                            })
                            .child(name.clone()),
                    )
            }))
            .into_any_element()
    }

    fn render_auth(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let right = if self.auth_waiting {
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .items_center()
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme::muted())
                        .text_center()
                        .child("Waiting for authentication…"),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme::muted())
                        .text_center()
                        .child("Finish signing in in your browser."),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(
                            pill("retry", "Retry", None, false)
                                .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                        )
                        .child(
                            pill("cancel", "Cancel", None, false)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_sign_in(cx))),
                        ),
                )
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    pill("signin", "Sign in with Plex", None, true)
                        .h(px(52.))
                        .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
                )
                .child(
                    pill(
                        "add-jellyfin",
                        "Add a Jellyfin server",
                        Some(Icon::Server),
                        false,
                    )
                    .h(px(52.))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.navigate(Nav::AddServer, true, cx)),
                    ),
                )
                .when(self.account.has_servers(), |d| {
                    d.child(
                        pill("auth-back", "Back", None, false)
                            .h(px(52.))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_sign_in(cx))),
                    )
                })
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(48.))
                    .p(px(24.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(24.))
                            .child(logo())
                            .child(
                                div()
                                    .text_size(px(28.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("Plaivo"),
                            ),
                    )
                    .child(
                        div()
                            .w(px(340.))
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .child(right)
                            .when_some(self.auth_error.clone(), |d, e| {
                                d.child(
                                    div().text_size(px(13.)).text_color(theme::error()).child(e),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scroll = scroll_handle("servers", window, cx);
        div()
            .id("servers")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(520.))
                    .py(px(48.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .child("Home server"),
                    )
                    .child(div().text_size(px(13.)).text_color(theme::muted()).child(
                        "Home shows Continue Watching and recommendations from this server.",
                    ))
                    .when_some(self.servers_error.as_ref(), |d, e| {
                        d.child(div().text_color(theme::error()).child(e.to_string()))
                    })
                    .when(self.servers_loading && self.servers.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(theme::muted())
                                .child("Looking for servers…"),
                        )
                    })
                    .children(self.server_rows(cx)),
            )
            .child(scrollbar(&scroll))
            .into_any_element()
    }

    pub fn server_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.choice_list(
            "srv",
            Some(Icon::Server),
            self.home_server_choices(),
            None,
            super::super::app::Plaivo::pick_home_server,
            cx,
        )
    }

    pub fn home_server_choices(&self) -> Vec<Choice> {
        let home = self.home_server().map_or_default(|s| s.id);
        self.servers
            .iter()
            .map(|s| {
                let sub = if s.is_jellyfin() {
                    "Jellyfin"
                } else if s.owned {
                    "Owned"
                } else {
                    "Shared with you"
                };
                Choice {
                    id: s.id.clone().into(),
                    label: s.name.clone().into(),
                    sub: sub.into(),
                    selected: s.id == home,
                }
            })
            .collect()
    }
}

pub fn logo() -> impl IntoElement {
    div()
        .size(px(112.))
        .rounded(px(28.))
        .bg(theme::surface())
        .flex()
        .items_center()
        .justify_center()
        .child(icon(Icon::Play, 68., theme::accent()))
}
