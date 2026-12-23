use crate::app::Plaivo;
use crate::keymap::{
    AcceptPrompt, Cancel, CancelPrompt, GoBack, GoForward, MAC, NextItem, PLAYER, PreviousItem,
    SeekBack, SeekBackLarge, SeekForward, SeekForwardLarge, SkipMarker, ToggleMute, TogglePause,
    VolumeDown, VolumeUp,
};
use crate::menu::{OpenSettings, ToggleFullScreen};
use crate::settings::Settings;
use crate::ui::theme;
use crate::ui::widgets::{row, section};
use gpui::{
    Action, AnyElement, Context, Div, FontWeight, KeyBinding, KeybindingKeystroke, SharedString,
    div, prelude::*, px,
};

type Chord = Vec<SharedString>;

struct Shortcut {
    title: &'static str,
    detail: String,
    raw_key: Option<&'static str>,
    actions: Vec<Box<dyn Action>>,
}

fn shortcut(
    title: &'static str,
    detail: impl Into<String>,
    actions: Vec<Box<dyn Action>>,
) -> Shortcut {
    Shortcut {
        title,
        detail: detail.into(),
        raw_key: None,
        actions,
    }
}

fn player_shortcuts(s: &Settings) -> Vec<Shortcut> {
    vec![
        Shortcut {
            raw_key: Some("Space"),
            ..shortcut("Play or pause", "", vec![Box::new(TogglePause)])
        },
        Shortcut {
            raw_key: Some("Space"),
            ..shortcut("2× speed", "While held; not in Watch Together", vec![])
        },
        shortcut(
            "Seek",
            format!("{} s back or forward", s.seek_small),
            vec![Box::new(SeekBack), Box::new(SeekForward)],
        ),
        shortcut(
            "Seek further",
            format!("{} s back or forward", s.seek_large),
            vec![Box::new(SeekBackLarge), Box::new(SeekForwardLarge)],
        ),
        shortcut("Volume", "", vec![Box::new(VolumeUp), Box::new(VolumeDown)]),
        shortcut("Mute", "", vec![Box::new(ToggleMute)]),
        shortcut("Fullscreen", "", vec![Box::new(ToggleFullScreen)]),
        shortcut("Skip intro or credits", "", vec![Box::new(SkipMarker)]),
        shortcut(
            "Press the button on screen",
            "Skip Intro, Skip Credits or Play now",
            vec![Box::new(AcceptPrompt)],
        ),
        shortcut(
            "Cancel the countdown",
            "Automatic skip or Up next",
            vec![Box::new(CancelPrompt)],
        ),
        shortcut(
            "Previous or next episode",
            "",
            vec![Box::new(PreviousItem), Box::new(NextItem)],
        ),
    ]
}

fn app_shortcuts(s: &Settings) -> Vec<Shortcut> {
    let last = if s.stop_on_close {
        "stops playback"
    } else {
        "minimizes"
    };
    vec![
        shortcut(
            "Close or go back",
            format!("In the player: closes a panel, leaves fullscreen, then {last}"),
            vec![Box::new(Cancel)],
        ),
        shortcut(
            "Back or forward",
            "",
            vec![Box::new(GoBack), Box::new(GoForward)],
        ),
        shortcut("Fullscreen", "", vec![Box::new(ToggleFullScreen)]),
        shortcut("Settings", "", vec![Box::new(OpenSettings)]),
    ]
}

fn in_context(b: &KeyBinding, context: Option<&str>) -> bool {
    b.predicate().map(|p| p.to_string()).as_deref() == context
}

fn key_name(key: &str) -> String {
    match key {
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "escape" => "Esc".into(),
        "enter" if MAC => "Return".into(),
        "backspace" if MAC => "Delete".into(),
        _ => key[..1].to_uppercase() + &key[1..],
    }
}

fn chord(k: &KeybindingKeystroke) -> Chord {
    let m = k.modifiers();
    [
        (m.control, if MAC { "⌃" } else { "Ctrl" }),
        (m.alt, if MAC { "⌥" } else { "Alt" }),
        (m.shift, if MAC { "⇧" } else { "Shift" }),
        (m.platform, if MAC { "⌘" } else { "Win" }),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .map(|(_, name)| name.into())
    .chain([key_name(k.key()).into()])
    .collect()
}

fn key_cap(key: SharedString) -> Div {
    div()
        .h(px(28.))
        .min_w(px(28.))
        .px(px(8.))
        .rounded(px(6.))
        .bg(theme::tint(0.12))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(key)
}

fn chord_caps(i: usize, chord: Chord) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .when(i > 0, |d| {
            d.child(div().px(px(4.)).text_color(theme::muted()).child("/"))
        })
        .children(chord.into_iter().map(key_cap))
}

impl Plaivo {
    pub(crate) fn render_shortcuts(&self, cx: &mut Context<Self>) -> Div {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let render = |s: Shortcut, context: Option<&str>| -> Option<AnyElement> {
            let mut chords: Vec<Chord> = s.raw_key.map(|k| vec![k.into()]).into_iter().collect();
            for action in &s.actions {
                chords.extend(
                    keymap
                        .bindings_for_action(&**action)
                        .filter(|b| in_context(b, context))
                        .map(|b| b.keystrokes().iter().flat_map(chord).collect()),
                );
            }
            (!chords.is_empty()).then(|| {
                row(s.title, None, s.title, s.detail)
                    .child(
                        div().flex().flex_none().gap(px(4.)).children(
                            chords
                                .into_iter()
                                .enumerate()
                                .map(|(i, c)| chord_caps(i, c)),
                        ),
                    )
                    .into_any_element()
            })
        };
        let player = player_shortcuts(&self.settings);
        let app = app_shortcuts(&self.settings);
        div()
            .flex()
            .flex_col()
            .gap(px(28.))
            .child(
                section("Player")
                    .children(player.into_iter().filter_map(|s| render(s, Some(PLAYER)))),
            )
            .child(section("Everywhere").children(app.into_iter().filter_map(|s| render(s, None))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    #[test]
    fn every_player_binding_is_listed() {
        let listed = player_shortcuts(&Settings::default());
        for b in crate::keymap::defaults() {
            if in_context(&b, Some(PLAYER)) {
                assert!(
                    listed
                        .iter()
                        .flat_map(|s| &s.actions)
                        .any(|a| b.action().partial_eq(&**a)),
                    "not in Settings → Keyboard shortcuts: {}",
                    b.action().name()
                );
            }
        }
    }

    #[test]
    fn chords_name_modifiers_then_the_key() {
        let caps = |s| {
            chord(&KeybindingKeystroke::from_keystroke(
                Keystroke::parse(s).unwrap(),
            ))
        };
        let shift = if MAC { "⇧" } else { "Shift" };
        assert_eq!(caps("shift-left"), [shift, "←"]);
        assert_eq!(caps("k"), ["K"]);
        assert_eq!(caps("f11"), ["F11"]);
    }
}
