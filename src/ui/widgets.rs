use crate::app::{Card, Choice, Plaivo, Shape};
use crate::ui::home::{art_height, card_height};
use crate::ui::theme::{self, Icon};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, DispatchPhase, Div, ElementId,
    FontWeight, HitboxBehavior, Hsla, Img, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, Pixels, ScrollDelta, ScrollEvent, ScrollHandle, SharedString,
    Stateful, Svg, UniformListScrollHandle, Window, canvas, div, fill, img, point, prelude::*, px,
    rgb, size, svg,
};
use plaivo_core::plex::ItemKind;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub trait NoContextMenu: InteractiveElement + Sized {
    fn no_context_menu(self) -> Self {
        self.on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
    }
}

impl<T: InteractiveElement> NoContextMenu for T {}

fn kind_icon(kind: ItemKind) -> Icon {
    match kind {
        ItemKind::Show | ItemKind::Season | ItemKind::Episode => Icon::Tv,
        ItemKind::Person => Icon::Person,
        ItemKind::Movie
        | ItemKind::Clip
        | ItemKind::Mixed
        | ItemKind::Collection
        | ItemKind::Other => Icon::Movie,
    }
}

pub fn icon(i: Icon, size: f32, color: impl Into<Hsla>) -> Svg {
    svg()
        .path(i.path())
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub fn shadow(blur: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: theme::black(alpha),
        offset: point(px(0.), px(blur / 4.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

pub fn skeleton(w: impl Into<gpui::Length>, h: f32) -> Div {
    div()
        .w(w.into())
        .h(px(h))
        .rounded(px(4.))
        .bg(theme::surface())
}

pub fn progress_bar(value: f32, height: f32, track: impl Into<Hsla>) -> Div {
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(track.into())
        .child(
            div()
                .h_full()
                .rounded_full()
                .w(gpui::relative(value.clamp(0., 1.)))
                .bg(theme::accent()),
        )
}

pub fn pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon_: Option<Icon>,
    primary: bool,
) -> Stateful<Div> {
    let (bg, fg) = if primary {
        (Hsla::from(theme::accent()), Hsla::from(theme::on_accent()))
    } else {
        (Hsla::from(theme::surface()), Hsla::from(theme::text()))
    };
    let label = label.into();
    div()
        .id(id.into())
        .h(px(44.))
        .px(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .bg(bg)
        .when(!primary, |d| d.border_1().border_color(theme::outline()))
        .cursor_pointer()
        .no_context_menu()
        .hover(move |s| {
            s.bg(if primary {
                bg.opacity(0.88)
            } else {
                theme::tint(0.12)
            })
        })
        .when_some(icon_, |d, i| d.child(icon(i, 20., fg)))
        .when(!label.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(label),
            )
        })
}

pub fn danger_pill(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    let bg = Hsla::from(rgb(0xB3261E));
    div()
        .id(id.into())
        .h(px(44.))
        .px(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .bg(bg)
        .cursor_pointer()
        .no_context_menu()
        .hover(move |s| s.bg(bg.opacity(0.88)))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(gpui::white())
                .child(label),
        )
}

pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(36.))
        .px(px(16.))
        .rounded(px(18.))
        .flex()
        .items_center()
        .flex_none()
        .cursor_pointer()
        .no_context_menu()
        .text_size(px(14.))
        .when(selected, |d| {
            d.bg(theme::accent())
                .text_color(theme::on_accent())
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!selected, |d| {
            d.bg(theme::surface())
                .text_color(theme::text())
                .hover(|s| s.bg(theme::tint(0.12)))
        })
        .child(label.into())
}

pub fn round_button(
    id: impl Into<ElementId>,
    i: Icon,
    size: f32,
    icon_size: f32,
    idle: Hsla,
    hover: Hsla,
    fg: impl Into<Hsla>,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .size(px(size))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(idle)
        .cursor_pointer()
        .no_context_menu()
        .hover(move |s| s.bg(hover))
        .child(icon(i, icon_size, fg))
}

pub fn backdrop(
    id: impl Into<ElementId>,
    close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let close = Rc::new(close);
    let right = close.clone();
    floating(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .on_mouse_down(MouseButton::Left, move |e, w, cx| close(e, w, cx))
        .on_mouse_down(MouseButton::Right, move |e, w, cx| right(e, w, cx))
}

pub fn floating(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id.into()).occlude()
}

pub fn overlay_button(
    id: impl Into<ElementId>,
    i: Icon,
    size: f32,
    icon_size: f32,
    idle: Hsla,
    hover: Hsla,
    fg: impl Into<Hsla>,
) -> Stateful<Div> {
    round_button(id, i, size, icon_size, idle, hover, fg).block_mouse_except_scroll()
}

struct ScrollDrag {
    handle: ScrollHandle,
    start_y: f32,
    start_offset: f32,
    ratio: f32,
    max: f32,
}

struct Glide {
    handle: ScrollHandle,
    to: f32,
    last: f32,
    tick: Instant,
}

thread_local! {
    static SCROLL_DRAG: RefCell<Option<ScrollDrag>> = const { RefCell::new(None) };
    static GLIDE: RefCell<Option<Glide>> = const { RefCell::new(None) };
}

const GLIDE_TAU: Duration = Duration::from_millis(60);

const PX_PER_LINE: f32 = 100. / 3.;

fn notch_px(delta: &ScrollDelta, page: f32) -> Option<f32> {
    match delta {
        ScrollDelta::Lines(d) if d.y.abs() > d.x.abs() && notch_sized(d.y) => {
            Some(d.y * PX_PER_LINE)
        }
        ScrollDelta::Pages(d) if d.y.abs() > d.x.abs() && d.y.abs() >= 1. => Some(d.y * page),
        _ => None,
    }
}

fn notch_sized(lines: f32) -> bool {
    !cfg!(windows) || lines.abs() >= wheel_lines_per_notch()
}

#[cfg(windows)]
pub fn wheel_lines_per_notch() -> f32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
    };
    let mut per_notch: u32 = 3;
    // SAFETY: SPI_GETWHEELSCROLLLINES writes one u32 into per_notch.
    unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut per_notch).cast(), 0) };
    per_notch.max(1) as f32
}

#[cfg(not(windows))]
pub fn wheel_lines_per_notch() -> f32 {
    1.
}

fn set_y(handle: &ScrollHandle, y: f32) {
    handle.set_offset(point(handle.offset().x, px(y)));
}

fn gliding(handle: &ScrollHandle) -> bool {
    GLIDE.with_borrow(|g| {
        g.as_ref()
            .is_some_and(|s| s.handle.bounds() == handle.bounds())
    })
}

fn start_glide(handle: &ScrollHandle, before: f32, notch: Option<f32>) {
    let after = f32::from(handle.offset().y);
    if after == before {
        return;
    }
    let delta = notch.unwrap_or(after - before);
    let max = f32::from(handle.max_offset().y);
    GLIDE.with_borrow_mut(|g| match g.as_mut() {
        Some(s) if s.handle.bounds() == handle.bounds() && s.last == before => {
            s.to = (s.to + delta).clamp(-max, 0.);
        }
        _ => {
            if let Some(other) = g.take() {
                set_y(&other.handle, other.to);
            }
            *g = Some(Glide {
                handle: handle.clone(),
                to: (before + delta).clamp(-max, 0.),
                last: before,
                tick: Instant::now(),
            });
        }
    });
    set_y(handle, before);
}

fn step_glide(handle: &ScrollHandle) {
    GLIDE.with_borrow_mut(|g| {
        let Some(s) = g.as_mut().filter(|s| s.handle.bounds() == handle.bounds()) else {
            return;
        };
        if f32::from(handle.offset().y) != s.last {
            *g = None;
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(s.tick).as_secs_f32();
        s.tick = now;
        s.last += (s.to - s.last) * (1. - (-dt / GLIDE_TAU.as_secs_f32()).exp());
        if (s.to - s.last).abs() < 0.5 {
            s.last = s.to;
        }
        set_y(handle, s.last);
        if s.last == s.to {
            *g = None;
        }
    });
}

const SCROLLBAR_W: f32 = 6.;
const SCROLLBAR_MIN_THUMB: f32 = 40.;
// Content masks are rectangular, so the track stays clear of rounded corners.
const SCROLLBAR_INSET: f32 = 10.;

pub fn scrollbar(handle: &ScrollHandle) -> impl IntoElement {
    step_glide(handle);
    let handle = handle.clone();
    let area = handle.clone();
    canvas(
        move |_, window, _| {
            (area.max_offset().y > px(0.)).then(|| {
                let bounds = area.bounds();
                let track_h = (f32::from(bounds.size.height) - 2. * SCROLLBAR_INSET).max(0.);
                let track = Bounds::new(
                    point(
                        bounds.right() - px(SCROLLBAR_W + 10.),
                        bounds.top() + px(SCROLLBAR_INSET),
                    ),
                    size(px(SCROLLBAR_W + 12.), px(track_h)),
                );
                window.insert_hitbox(track, HitboxBehavior::Normal)
            })
        },
        move |_, hitbox, window, _| {
            let Some(hitbox) = hitbox else {
                return;
            };
            let max = f32::from(handle.max_offset().y);
            let track = hitbox.bounds;
            let track_h = f32::from(track.size.height);
            let thumb_h = (track_h * track_h / (track_h + max))
                .clamp(SCROLLBAR_MIN_THUMB.min(track_h), track_h);
            let ratio = max / (track_h - thumb_h).max(1.);
            let offset = (-f32::from(handle.offset().y)).clamp(0., max);
            let thumb = Bounds::new(
                point(track.left() + px(6.), track.top() + px(offset / ratio)),
                size(px(SCROLLBAR_W), px(thumb_h)),
            );
            let dragging = SCROLL_DRAG.with_borrow(|d| {
                d.as_ref()
                    .is_some_and(|s| s.handle.bounds() == handle.bounds())
            });
            window.paint_quad(
                fill(thumb, theme::tint(if dragging { 0.5 } else { 0.25 }))
                    .corner_radii(px(SCROLLBAR_W / 2.)),
            );
            if gliding(&handle) {
                window.request_animation_frame();
            }
            let wheel = handle.clone();
            window.on_mouse_event(move |e: &ScrollEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let notch = notch_px(&e.delta, wheel.bounds().size.height.as_f32());
                if notch.is_some() || gliding(&wheel) {
                    let before = f32::from(wheel.offset().y);
                    let wheel = wheel.clone();
                    cx.defer(move |_| start_glide(&wheel, before, notch));
                }
            });
            let down = handle;
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble
                    || e.button != MouseButton::Left
                    || !hitbox.is_hovered(window)
                {
                    return;
                }
                let y = f32::from(e.position.y);
                let start_offset = if thumb.contains(&e.position) {
                    offset
                } else {
                    ((y - f32::from(track.top()) - thumb_h / 2.) * ratio).clamp(0., max)
                };
                set_y(&down, -start_offset);
                SCROLL_DRAG.set(Some(ScrollDrag {
                    handle: down.clone(),
                    start_y: y,
                    start_offset,
                    ratio,
                    max,
                }));
                cx.stop_propagation();
                window.refresh();
            });
            window.on_mouse_event(|e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                SCROLL_DRAG.with_borrow(|d| {
                    if let Some(s) = d.as_ref().filter(|_| e.dragging()) {
                        let next = (s.start_offset
                            + (f32::from(e.position.y) - s.start_y) * s.ratio)
                            .clamp(0., s.max);
                        set_y(&s.handle, -next);
                        window.refresh();
                    }
                });
            });
            window.on_mouse_event(|_: &MouseUpEvent, _, window, _| {
                if SCROLL_DRAG.take().is_some() {
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

pub fn list_with_scrollbar(list: impl IntoElement, handle: &UniformListScrollHandle) -> Div {
    let base = handle.0.borrow().base_handle.clone();
    div()
        .flex_1()
        .min_h_0()
        .relative()
        .child(list)
        .child(scrollbar(&base))
}

pub fn scroll_handle(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> ScrollHandle {
    window
        .use_keyed_state(id, cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone()
}

pub fn scroll_box(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id.into())
        .overflow_y_scroll()
        .on_scroll(|_, _, cx| cx.stop_propagation())
}

pub fn section(title: impl Into<SharedString>) -> Div {
    div().flex().flex_col().gap(px(8.)).child(
        div()
            .pb(px(4.))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::muted())
            .child(title.into()),
    )
}

pub fn row(
    id: impl Into<ElementId>,
    i: Option<Icon>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Stateful<Div> {
    let detail = detail.into();
    div()
        .id(id.into())
        .w_full()
        .min_h(px(64.))
        .px(px(20.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(theme::surface())
        .flex()
        .items_center()
        .gap(px(16.))
        .when_some(i, |d, i| d.child(icon(i, 24., theme::muted())))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(title.into()),
                )
                .when(!detail.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::muted())
                            .truncate()
                            .child(detail),
                    )
                }),
        )
}

pub fn toggle(on: bool) -> Div {
    let (track, knob) = if on {
        (Hsla::from(theme::accent()), Hsla::from(theme::on_accent()))
    } else {
        (theme::tint(0.2), Hsla::from(theme::text()))
    };
    div()
        .w(px(40.))
        .h(px(24.))
        .flex_none()
        .p(px(3.))
        .rounded_full()
        .flex()
        .when(on, gpui::Styled::justify_end)
        .bg(track)
        .child(div().size(px(18.)).rounded_full().bg(knob))
}

pub fn nav_row(
    id: impl Into<ElementId>,
    i: Icon,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
) -> Stateful<Div> {
    row(id, Some(i), title, detail)
        .cursor_pointer()
        .hover(|s| s.bg(theme::tint(0.12)))
        .child(icon(Icon::ChevronRight, 22., theme::muted()))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Down,
    Reset,
    Up,
}

pub fn stepper(
    id: &'static str,
    value: impl Into<SharedString>,
    (down, up): (bool, bool),
    on: impl Fn(&Step, &mut Window, &mut App) + 'static,
) -> Div {
    let on = Rc::new(on);
    let click = |step: Step| {
        let on = on.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| on(&step, window, cx)
    };
    let button = |n: usize, i: Icon, step: Step, enabled: bool| {
        let (hover, fg) = if enabled {
            (theme::tint(0.08), theme::text().into())
        } else {
            (theme::black(0.), theme::tint(0.3))
        };
        round_button((id, n), i, 32., 18., theme::black(0.), hover, fg)
            .when(enabled, |b| b.on_click(click(step)))
            .when(!enabled, gpui::Styled::cursor_default)
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(button(0, Icon::Remove, Step::Down, down))
        .child(
            div()
                .id((id, 1usize))
                .min_w(px(72.))
                .flex()
                .justify_center()
                .text_size(px(14.))
                .cursor_pointer()
                .tooltip(tip("Reset"))
                .child(value.into())
                .on_click(click(Step::Reset)),
        )
        .child(button(2, Icon::Add, Step::Up, up))
}

pub struct Tip(pub SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::outline())
            .shadow(shadow(8., 0.4))
            .text_size(px(13.))
            .text_color(theme::text())
            .child(self.0.clone())
    }
}

pub fn tip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

pub fn bounds_probe(
    store: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| store(bounds, window, cx),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

pub fn frac_in(x: f32, bounds: Bounds<Pixels>) -> f32 {
    let w = f32::from(bounds.size.width).max(1.);
    ((x - f32::from(bounds.origin.x)) / w).clamp(0., 1.)
}

pub fn drag_tracker(on_move: impl Fn(&f32, &mut Window, &mut App) + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && e.dragging() {
                    on_move(&frac_in(f32::from(e.position.x), bounds), window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

pub fn fmt_time(t: f64) -> String {
    let s = t.max(0.0) as u64;
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

impl Plaivo {
    pub fn choice_list(
        &self,
        prefix: &'static str,
        i: Option<Icon>,
        choices: Vec<Choice>,
        highlight: Option<usize>,
        pick: impl Fn(&mut Self, &str, &mut Context<Self>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        choices
            .into_iter()
            .enumerate()
            .map(|(n, c)| {
                let id = c.id;
                row((prefix, n), i, c.label, c.sub)
                    .cursor_pointer()
                    .when(c.selected, |d| {
                        d.bg(theme::tint(0.10))
                            .child(icon(Icon::Check, 20., theme::text()))
                    })
                    .when(highlight == Some(n), |d| d.bg(theme::tint(0.12)))
                    .hover(|s| s.bg(theme::tint(0.12)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        pick(this, &id, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    pub fn picture(&mut self, thumb: Option<&crate::app::Thumb>, shape: Shape) -> Option<Img> {
        let im = self.image(thumb, shape)?;
        Some(img(im).opacity(self.image_alpha()))
    }

    pub fn media_card(
        &mut self,
        id: impl Into<ElementId>,
        card: &Card,
        width: f32,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pad = self.settings.card_pad();
        let art_w = width - 2. * pad;
        let art_h = art_height(width, wide, pad);
        let check = card.watched && self.settings.watched_indicators;
        let image = self.picture(
            card.thumb.as_ref(),
            if wide { Shape::Wide } else { Shape::Poster },
        );
        let placeholder = card.key.is_empty();
        let no_art =
            image.is_none() && !placeholder && (card.thumb.is_none() || self.last_image_failed());
        let art = div()
            .relative()
            .w(px(art_w))
            .h(px(art_h))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(theme::surface())
            .when_some(image, |d, im| {
                d.child(im.size_full().rounded(px(8.)).object_fit(ObjectFit::Cover))
            })
            .when(no_art, |d| {
                d.flex().items_center().justify_center().child(icon(
                    kind_icon(card.kind),
                    art_w.min(art_h) * 0.3,
                    theme::tint(0.25),
                ))
            })
            .when(card.progress > 0. && !card.watched, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(6.))
                        .left(px(6.))
                        .right(px(6.))
                        .child(progress_bar(card.progress, 4., theme::surface())),
                )
            })
            .when(check, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(24.))
                        .rounded_full()
                        .bg(theme::text())
                        .flex()
                        .items_center()
                        .justify_center()
                        .shadow(shadow(4., 0.3))
                        .child(icon(Icon::Check, 16., theme::bg())),
                )
            })
            .when(!card.watched && card.unwatched > 0, |d| {
                let n = if card.unwatched > 999 {
                    "999+".to_owned()
                } else {
                    card.unwatched.to_string()
                };
                d.child(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .h(px(24.))
                        .min_w(px(24.))
                        .px(px(6.))
                        .rounded_full()
                        .bg(theme::text())
                        .flex()
                        .items_center()
                        .justify_center()
                        .shadow(shadow(4., 0.3))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::bg())
                        .child(n),
                )
            });
        let caption = if placeholder {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(7.))
                .child(skeleton(px(art_w * 0.7), 10.))
                .child(skeleton(px(art_w * 0.4), 8.))
        } else {
            div()
                .flex()
                .flex_col()
                .pt(px(2. + pad * 2. / 3.))
                .w(px(art_w))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .truncate()
                        .child(card.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme::muted())
                        .truncate()
                        .child(card.subtitle.clone()),
                )
        };
        div()
            .id(id.into())
            .w(px(width))
            .h(px(card_height(width, wide, pad)))
            .flex_none()
            .p(px(pad))
            .rounded(px(8.))
            .flex()
            .flex_col()
            .when(!placeholder, |d| {
                let open = card.clone();
                let (menu_server, menu_key) = (card.server.clone(), card.key.clone());
                d.cursor_pointer()
                    .hover(|s| s.bg(theme::tint(0.05)))
                    .on_click(cx.listener(move |this, _, _, cx| this.open(&open, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_item_menu(
                                menu_server.to_string(),
                                menu_key.to_string(),
                                ev.position,
                                cx,
                            );
                        }),
                    )
            })
            .child(art)
            .child(caption)
            .into_any_element()
    }
}

#[derive(Default)]
pub struct TypeAhead {
    pub highlight: Option<usize>,
    reveal: Rc<Cell<bool>>,
}

#[derive(Debug, PartialEq)]
pub enum Typed {
    Ignored,
    Moved,
    Picked(usize),
}

impl TypeAhead {
    pub fn open(&mut self, at: Option<usize>) {
        self.highlight = at;
        self.reveal.set(at.is_some());
    }

    pub fn key(&mut self, k: &Keystroke, labels: &[&str]) -> Typed {
        let n = labels.len();
        if n == 0 || k.modifiers.modified() {
            return Typed::Ignored;
        }
        let to = match k.key.as_str() {
            "enter" => {
                return self
                    .highlight
                    .filter(|&i| i < n)
                    .map_or(Typed::Moved, Typed::Picked);
            }
            "down" => Some(self.highlight.map_or(0, |i| (i + 1).min(n - 1))),
            "up" => Some(self.highlight.map_or(0, |i| i.saturating_sub(1))),
            key if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
                let start = self.highlight.map_or(0, |i| i + 1);
                (0..n).map(|o| (start + o) % n).find(|&i| {
                    labels[i]
                        .get(..1)
                        .is_some_and(|c| c.eq_ignore_ascii_case(key))
                })
            }
            _ => return Typed::Ignored,
        };
        if let Some(i) = to {
            self.highlight = Some(i);
            self.reveal.set(true);
        }
        Typed::Moved
    }

    pub fn reveal_in(
        &self,
        viewport: &ScrollHandle,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
        let (at, pending, viewport) = (self.highlight, self.reveal.clone(), viewport.clone());
        move |rows, window, _| {
            let Some(row) = at.and_then(|i| rows.get(i)).filter(|_| pending.take()) else {
                return;
            };
            let view = viewport.bounds();
            let shift = if row.top() < view.top() {
                view.top() - row.top()
            } else if row.bottom() > view.bottom() {
                view.bottom() - row.bottom()
            } else {
                return;
            };
            let mut offset = viewport.offset();
            offset.y += shift;
            viewport.set_offset(offset);
            window.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_ahead_jumps_cycles_and_picks() {
        let labels = ["English", "Afrikaans", "Arabic", "Basque"];
        let mut t = TypeAhead::default();
        let mut press = |k: &'static str| t.key(&Keystroke::parse(k).unwrap(), &labels);
        assert_eq!(press("a"), Typed::Moved);
        assert_eq!(press("enter"), Typed::Picked(1));
        press("a");
        assert_eq!(press("enter"), Typed::Picked(2));
        press("a");
        assert_eq!(press("enter"), Typed::Picked(1));
        press("z");
        press("down");
        press("down");
        press("down");
        assert_eq!(press("enter"), Typed::Picked(3));
        press("up");
        assert_eq!(press("enter"), Typed::Picked(2));
        assert_eq!(press("ctrl-a"), Typed::Ignored);
        assert_eq!(press("1"), Typed::Ignored);
    }

    #[test]
    fn page_wheel_notches_glide_one_viewport() {
        let pages = |x, y| ScrollDelta::Pages(point(x, y));
        assert_eq!(notch_px(&pages(0., -1.), 600.), Some(-600.));
        assert_eq!(notch_px(&pages(0., 0.25), 600.), None);
        assert_eq!(notch_px(&pages(1., 0.), 600.), None);
    }

    #[test]
    fn times_format_like_players_do() {
        assert_eq!(fmt_time(0.0), "0:00");
        assert_eq!(fmt_time(65.9), "1:05");
        assert_eq!(fmt_time(3725.0), "1:02:05");
        assert_eq!(fmt_time(-3.0), "0:00");
    }
}
