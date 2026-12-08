use crate::app::{Category, Nav, Page, Plaivo, join};
use crate::player::TrackKind;
use crate::prefs::{LANGUAGES, LanguageRule, SubtitleMode, language_name};
use crate::settings::library_key;
use crate::ui::settings::note;
use crate::ui::theme::{self, Icon};
use crate::ui::widgets::{
    TypeAhead, Typed, chip, icon, nav_row, pill, round_button, row, scroll_box, scrollbar, section,
};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, Keystroke, ScrollHandle, SharedString,
    Stateful, Window, div, prelude::*, px,
};

pub const ADD_LIST_H: f32 = 260.;

pub struct RuleDraft {
    index: Option<usize>,
    rule: LanguageRule,
    adding: Option<TrackKind>,
    add_keys: TypeAhead,
    add_scroll: ScrollHandle,
}

pub fn toggle(list: &mut Vec<String>, value: &str) {
    match list.iter().position(|v| v.eq_ignore_ascii_case(value)) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(value.to_owned()),
    }
}

pub fn check_row(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(40.))
        .px(px(14.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::tint(0.08)))
        .when(on, |d| d.bg(theme::tint(0.06)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(if on {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .child(title.into()),
        )
        .when(on, |d| d.child(icon(Icon::Check, 18., theme::text())))
}

pub fn card(title: &'static str, hint: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .p(px(16.))
        .rounded(px(12.))
        .bg(theme::surface())
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::muted())
                        .child(hint.into()),
                ),
        )
}

impl Plaivo {
    fn rule_detail(r: &LanguageRule) -> String {
        let names = |codes: &[String]| {
            codes
                .iter()
                .map(|c| language_name(c))
                .collect::<Vec<_>>()
                .join(", ")
        };
        join(&[
            if r.audio.is_empty() {
                String::new()
            } else {
                format!("Audio: {}", names(&r.audio))
            },
            if r.subtitles.is_empty() {
                String::new()
            } else {
                format!("Subtitles: {}", names(&r.subtitles))
            },
            r.subtitle_mode.label().to_owned(),
        ])
    }

    pub fn render_language_rules(&mut self, cx: &mut Context<Self>) -> Div {
        let rows: Vec<AnyElement> = self
            .settings
            .language_rules
            .iter()
            .enumerate()
            .map(|(i, r)| {
                row(
                    ("language-rule", i),
                    Some(Icon::Sort),
                    self.rule_targets(&r.libraries),
                    Self::rule_detail(r),
                )
                .cursor_pointer()
                .hover(|s| s.bg(theme::tint(0.12)))
                .child(icon(Icon::ChevronRight, 22., theme::muted()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_language_rule(Some(i), cx)))
                .into_any_element()
            })
            .collect();
        section("Overrides").children(rows).child(
            nav_row(
                "language-rule-add",
                Icon::Add,
                "Add override",
                "Pick libraries and the languages to use",
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_language_rule(None, cx))),
        )
    }

    fn open_language_rule(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let rule = index
            .and_then(|i| self.settings.language_rules.get(i).cloned())
            .unwrap_or_else(|| LanguageRule {
                subtitle_mode: SubtitleMode::Always,
                ..Default::default()
            });
        self.rule_draft = Some(RuleDraft {
            index,
            rule,
            adding: None,
            add_keys: TypeAhead::default(),
            add_scroll: ScrollHandle::new(),
        });
        self.navigate(Nav::Settings(Some(Category::LanguageOverride)), true, cx);
    }

    pub fn override_list_open(&self) -> bool {
        self.page == Page::Settings
            && self.settings_page == Some(Category::LanguageOverride)
            && self.rule_draft.as_ref().is_some_and(|d| d.adding.is_some())
    }

    pub fn close_override_list(&mut self) {
        if let Some(d) = &mut self.rule_draft {
            d.adding = None;
        }
    }

    pub fn override_language_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(d) = &mut self.rule_draft else {
            return false;
        };
        let Some(kind) = d.adding else {
            return false;
        };
        let options = addable(&d.rule, kind);
        let names: Vec<&str> = options.iter().map(|(name, _)| *name).collect();
        match d.add_keys.key(k, &names) {
            Typed::Ignored => return false,
            Typed::Moved => {}
            Typed::Picked(i) => add_language(d, kind, options[i].1),
        }
        cx.notify();
        true
    }

    fn edit_rule(&mut self, f: impl FnOnce(&mut RuleDraft), cx: &mut Context<Self>) {
        if let Some(d) = &mut self.rule_draft {
            f(d);
        }
        cx.notify();
    }

    fn save_rule(&mut self, delete: bool, cx: &mut Context<Self>) {
        let Some(d) = self.rule_draft.take() else {
            return;
        };
        let rules = &mut self.settings.language_rules;
        match (d.index, delete) {
            (Some(i), true) if i < rules.len() => {
                rules.remove(i);
            }
            (Some(i), false) if i < rules.len() => rules[i] = d.rule,
            (None, false) => rules.push(d.rule),
            _ => {}
        }
        self.save_settings_soon(cx);
        self.close_page(cx);
    }

    pub fn rule_actions(&self, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.rule_draft.as_ref()?;
        Some(rule_buttons(
            d.index.is_some(),
            !d.rule.libraries.is_empty(),
            Self::save_rule,
            cx,
        ))
    }

    fn language_order(&self, d: &RuleDraft, kind: TrackKind, cx: &mut Context<Self>) -> Div {
        let list = languages(&d.rule, kind);
        let prefix = match kind {
            TrackKind::Audio => "rule-audio",
            TrackKind::Subtitle => "rule-sub",
        };
        let n = list.len();
        let rows = list.iter().enumerate().map(|(i, code)| {
            let mv = move |delta: isize| {
                move |this: &mut Self,
                      _: &gpui::ClickEvent,
                      _: &mut Window,
                      cx: &mut Context<Self>| {
                    this.edit_rule(
                        |d| {
                            let list = languages_mut(&mut d.rule, kind);
                            if let Some(j) = i.checked_add_signed(delta).filter(|j| *j < list.len())
                            {
                                list.swap(i, j);
                            }
                        },
                        cx,
                    );
                }
            };
            let remove = move |this: &mut Self,
                               _: &gpui::ClickEvent,
                               _: &mut Window,
                               cx: &mut Context<Self>| {
                this.edit_rule(
                    |d| {
                        let list = languages_mut(&mut d.rule, kind);
                        if i < list.len() {
                            list.remove(i);
                        }
                    },
                    cx,
                );
            };
            div()
                .h(px(44.))
                .pl(px(14.))
                .pr(px(4.))
                .rounded(px(8.))
                .bg(theme::tint(0.06))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .w(px(18.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::muted())
                        .child(format!("{}", i + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(language_name(code)),
                )
                .child(
                    round_button(
                        (prefix, i * 3),
                        Icon::ExpandLess,
                        34.,
                        20.,
                        theme::black(0.),
                        theme::tint(0.1),
                        theme::text(),
                    )
                    .when(i == 0, |b| b.opacity(0.3))
                    .when(i > 0, |b| b.on_click(cx.listener(mv(-1)))),
                )
                .child(
                    round_button(
                        (prefix, i * 3 + 1),
                        Icon::ExpandMore,
                        34.,
                        20.,
                        theme::black(0.),
                        theme::tint(0.1),
                        theme::text(),
                    )
                    .when(i + 1 == n, |b| b.opacity(0.3))
                    .when(i + 1 < n, |b| b.on_click(cx.listener(mv(1)))),
                )
                .child(
                    round_button(
                        (prefix, i * 3 + 2),
                        Icon::Close,
                        34.,
                        18.,
                        theme::black(0.),
                        theme::tint(0.1),
                        theme::muted(),
                    )
                    .on_click(cx.listener(remove)),
                )
        });
        let open = d.adding == Some(kind);
        let add_list = open.then(|| {
            let scroll = &d.add_scroll;
            scroll_box((prefix, 9999usize))
                .track_scroll(scroll)
                .max_h(px(ADD_LIST_H))
                .rounded(px(8.))
                .border_1()
                .border_color(theme::outline())
                .p(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .on_children_prepainted(d.add_keys.reveal_in(scroll))
                        .children(addable(&d.rule, kind).into_iter().enumerate().map(
                            |(i, (name, code))| {
                                check_row((prefix, 10_000 + i), name, false)
                                    .h(px(24.))
                                    .when(d.add_keys.highlight == Some(i), |r| {
                                        r.bg(theme::tint(0.08))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.edit_rule(|d| add_language(d, kind, code), cx);
                                    }))
                            },
                        )),
                )
                .child(scrollbar(scroll))
        });
        let title = match kind {
            TrackKind::Audio => "Audio",
            TrackKind::Subtitle => "Subtitles",
        };
        card(title, "The first language the video has is used")
            .when(list.is_empty(), |c| {
                c.child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::muted())
                        .child("Uses your account language"),
                )
            })
            .children(rows)
            .child(
                div().flex().child(
                    chip(
                        (prefix, 9998usize),
                        if open { "Done" } else { "Add language" },
                        false,
                    )
                    .gap(px(6.))
                    .child(icon(
                        if open { Icon::ExpandLess } else { Icon::Add },
                        16.,
                        theme::text(),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_rule(
                            |d| {
                                d.adding = if d.adding == Some(kind) {
                                    None
                                } else {
                                    Some(kind)
                                };
                                d.add_keys = TypeAhead::default();
                                d.add_scroll = ScrollHandle::new();
                            },
                            cx,
                        );
                    })),
                ),
            )
            .children(add_list)
    }

    pub fn render_language_override(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(d) = self.rule_draft.as_ref() else {
            return div().child(note("Open an override from Audio & Subtitles to edit it."));
        };
        let r = &d.rule;
        let libraries = self.library_card(
            &r.libraries,
            |this, id, cx| this.edit_rule(|d| toggle(&mut d.rule.libraries, id), cx),
            cx,
        );
        let modes = SubtitleMode::ALL.into_iter().map(|m| {
            chip(("rule-mode", m as usize), m.label(), m == r.subtitle_mode).on_click(
                cx.listener(move |this, _, _, cx| this.edit_rule(|d| d.rule.subtitle_mode = m, cx)),
            )
        });
        let mode = card("Show subtitles", "Forced subtitles always show")
            .child(div().flex().gap(px(6.)).children(modes));
        rule_columns(
            libraries,
            column("Languages")
                .child(self.language_order(d, TrackKind::Audio, cx))
                .child(self.language_order(d, TrackKind::Subtitle, cx))
                .child(mode),
        )
    }

    pub fn library_card(
        &self,
        selected: &[String],
        on_toggle: fn(&mut Self, &str, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let multi = self.servers.len() > 1;
        let mut libraries = card("Libraries", "every video in the library");
        for srv in &self.servers {
            let sections: Vec<_> = self
                .sections
                .iter()
                .enumerate()
                .filter(|(_, s)| s.server == srv.id)
                .collect();
            if sections.is_empty() {
                continue;
            }
            if multi {
                libraries = libraries.child(
                    div()
                        .pt(px(6.))
                        .px(px(14.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::muted())
                        .child(srv.name.clone()),
                );
            }
            for (i, s) in sections {
                let id = library_key(&s.server, &s.key);
                let on = selected.contains(&id);
                libraries = libraries.child(
                    check_row(("rule-library", i), s.title.clone(), on)
                        .on_click(cx.listener(move |this, _, _, cx| on_toggle(this, &id, cx))),
                );
            }
        }
        libraries
    }

    pub fn rule_targets(&self, libraries: &[String]) -> String {
        let names = libraries.iter().map(|id| {
            self.sections
                .iter()
                .find(|s| &s.id == id)
                .map_or_else(|| "Missing library".to_owned(), |s| s.title.to_string())
        });
        names.collect::<Vec<_>>().join(", ")
    }
}

fn languages(rule: &LanguageRule, kind: TrackKind) -> &[String] {
    match kind {
        TrackKind::Audio => &rule.audio,
        TrackKind::Subtitle => &rule.subtitles,
    }
}

fn languages_mut(rule: &mut LanguageRule, kind: TrackKind) -> &mut Vec<String> {
    match kind {
        TrackKind::Audio => &mut rule.audio,
        TrackKind::Subtitle => &mut rule.subtitles,
    }
}

fn addable(rule: &LanguageRule, kind: TrackKind) -> Vec<(&'static str, &'static str)> {
    let list = languages(rule, kind);
    LANGUAGES
        .iter()
        .filter(|(_, codes)| !list.iter().any(|c| c == codes[0]))
        .map(|(name, codes)| (*name, codes[0]))
        .collect()
}

fn add_language(d: &mut RuleDraft, kind: TrackKind, code: &str) {
    languages_mut(&mut d.rule, kind).push(code.to_owned());
    d.adding = None;
}

pub fn rule_buttons(
    editing: bool,
    targeted: bool,
    save: fn(&mut Plaivo, bool, &mut Context<Plaivo>),
    cx: &mut Context<Plaivo>,
) -> Div {
    div()
        .flex()
        .gap(px(12.))
        .when(editing, |a| {
            a.child(
                pill("rule-delete", "Delete", Some(Icon::Delete), false)
                    .on_click(cx.listener(move |this, _, _, cx| save(this, true, cx))),
            )
        })
        .child(
            pill("rule-save", "Save", Some(Icon::Check), true)
                .when(!targeted, |p| p.opacity(0.4))
                .when(targeted, |p| {
                    p.on_click(cx.listener(move |this, _, _, cx| save(this, false, cx)))
                }),
        )
}

pub fn column(label: &'static str) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::muted())
                .child(label),
        )
}

pub fn rule_columns(libraries: Div, right: Div) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(24.))
        .child(column("Applies to").child(libraries))
        .child(right)
}
