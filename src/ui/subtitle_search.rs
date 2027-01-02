use crate::app::{Plaivo, first, join};
use crate::player::{Panel, score_label};
use crate::plex::{Ctx, Source, Stream, SubtitleResult};
use crate::ui::theme::{self, Icon};
use crate::ui::widgets::{Typed, backdrop, floating, icon, scroll_handle, scrollbar, shadow};
use gpui::{Context, FontWeight, Keystroke, SharedString, Window, div, prelude::*, px};
use plaivo_core::prefs::{LANGUAGES, language_label, two_letter};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(1500);
const POLL_TRIES: usize = 10;

fn subtitle_keys(streams: &[Stream]) -> Vec<String> {
    streams
        .iter()
        .filter(|s| s.is_external_subtitle())
        .map(|s| s.key.clone())
        .collect()
}

fn search_languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES
        .iter()
        .filter_map(|(name, c)| Some((*name, c.iter().copied().find(|c| c.len() == 2)?)))
}

impl Plaivo {
    pub fn language_picker_open(&self) -> bool {
        self.player.sub_search.picking && self.player.panel == Some(Panel::SubtitleSearch)
    }

    fn toggle_language_picker(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.player.sub_search;
        s.picking = !s.picking;
        s.langs
            .open(search_languages().position(|(_, code)| code == s.language));
        cx.notify();
    }

    pub fn subtitle_language_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let names: Vec<&str> = search_languages().map(|(name, _)| name).collect();
        match self.player.sub_search.langs.key(k, &names) {
            Typed::Ignored => return false,
            Typed::Moved => cx.notify(),
            Typed::Picked(i) => {
                if let Some((_, code)) = search_languages().nth(i) {
                    self.search_subtitles(code.to_owned(), cx);
                }
            }
        }
        true
    }

    pub fn open_subtitle_search(&mut self, cx: &mut Context<Self>) {
        let language = two_letter(self.preferred_subtitle_language())
            .unwrap_or("en")
            .to_owned();
        self.open_panel(Panel::SubtitleSearch, cx);
        self.search_subtitles(language, cx);
    }

    fn search_subtitles(&mut self, language: String, cx: &mut Context<Self>) {
        let Some(srv) = self.player.server.clone() else {
            return;
        };
        let (c, key) = (self.client.clone(), self.player.key.clone());
        let s = &mut self.player.sub_search;
        s.generation += 1;
        let generation = s.generation;
        s.language.clone_from(&language);
        s.picking = false;
        s.results = None;
        Self::bg(
            cx,
            move || srv.search_subtitles(&c, &key, &language),
            move |this, r, _| {
                let s = &mut this.player.sub_search;
                if s.generation == generation {
                    s.results = Some(r);
                }
            },
        );
        cx.notify();
    }

    fn use_subtitle(&mut self, result: SubtitleResult, cx: &mut Context<Self>) {
        let Some(subtitle) = self.player.media.downloaded_subtitle(&result) else {
            return self.download_subtitle(result, cx);
        };
        if self.select_subtitle_stream(subtitle, cx) {
            self.player.panel = None;
            cx.notify();
        } else {
            self.toast("Could not load this subtitle", cx);
        }
    }

    fn download_subtitle(&mut self, result: SubtitleResult, cx: &mut Context<Self>) {
        let Some(srv) = self.player.server.clone() else {
            return;
        };
        if self
            .player
            .sub_search
            .downloading
            .as_ref()
            .is_some_and(|(item, _)| *item == self.player.key)
        {
            return self.toast("A subtitle is already downloading", cx);
        }
        let job = (self.player.key.clone(), result.key.clone());
        self.player.sub_search.downloading = Some(job.clone());
        let (c, key, language) = (
            self.client.clone(),
            self.player.key.clone(),
            self.player.sub_search.language.clone(),
        );
        let (part, before) = self
            .player
            .media
            .part
            .first()
            .map_or_default(|p| (p.id, subtitle_keys(&p.stream)));
        let watching = key.clone();
        Self::bg(
            cx,
            move || -> Result<Option<Stream>, String> {
                srv.download_subtitle(&c, &key, &result, &language)?;
                let ctx = Ctx::new(c.clone(), Source::Live);
                for _ in 0..POLL_TRIES {
                    std::thread::sleep(POLL);
                    let Ok(it) = srv.metadata(&ctx, &key) else {
                        continue;
                    };
                    let streams = it
                        .media
                        .into_iter()
                        .flat_map(|m| m.part)
                        .filter(|p| p.id == part)
                        .flat_map(|p| p.stream);
                    if let Some(new) = streams
                        .filter(plaivo_core::plex::Stream::is_external_subtitle)
                        .find(|s| !before.contains(&s.key))
                    {
                        return Ok(Some(new));
                    }
                }
                Ok(None)
            },
            move |this, r, cx| {
                if this.player.sub_search.downloading.as_ref() == Some(&job) {
                    this.player.sub_search.downloading = None;
                }
                if this.player.key != watching {
                    return;
                }
                match r {
                    Ok(Some(st)) => {
                        let url = this.player.server.as_ref().map_or_default(|s| s.media_url(&st.key));
                        if let Some(part) = this.player.media.part.first_mut() {
                            part.stream.push(st.clone());
                        }
                        this.add_external_subtitle(url, st);
                        if this.player.panel == Some(Panel::SubtitleSearch) {
                            this.player.panel = None;
                        }
                        this.toast("Subtitle added", cx);
                    }
                    Ok(None) => this.toast("Plex is still fetching the subtitle. It will be listed next time you play this.", cx),
                    Err(e) => this.toast(format!("Could not download the subtitle: {e}"), cx),
                }
            },
        );
        cx.notify();
    }

    pub fn render_subtitle_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let vh = f32::from(window.viewport_size().height);
        let scroll = scroll_handle("sub-results", window, cx);
        let s = &self.player.sub_search;
        let lang_scroll = s.lang_scroll.clone();
        let current = s.language.as_str();
        let picker = div().p(px(12.)).flex().child(
            div()
                .id("sub-lang")
                .h(px(36.))
                .pl(px(14.))
                .pr(px(8.))
                .rounded(px(18.))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .bg(theme::tint(0.08))
                .hover(|s| s.bg(theme::tint(0.14)))
                .text_size(px(14.))
                .child(language_label(current).unwrap_or(current).to_owned())
                .child(icon(
                    if s.picking {
                        Icon::ExpandLess
                    } else {
                        Icon::ExpandMore
                    },
                    20.,
                    theme::muted(),
                ))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_language_picker(cx))),
        );
        let dropdown = s.picking.then(|| {
            let rows = search_languages().enumerate().map(|(i, (name, code))| {
                let selected = code == current;
                div()
                    .id(("sub-lang-option", i))
                    .h(px(36.))
                    .flex_none()
                    .px(px(10.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .when(s.langs.highlight == Some(i), |d| d.bg(theme::tint(0.08)))
                    .hover(|s| s.bg(theme::tint(0.08)))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(14.))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(name),
                    )
                    .when(selected, |d| d.child(icon(Icon::Check, 18., theme::text())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.search_subtitles(code.to_owned(), cx);
                    }))
            });
            backdrop(
                "sub-lang-backdrop",
                cx.listener(|this, _, _, cx| {
                    this.player.sub_search.picking = false;
                    cx.notify();
                }),
            )
            .child(
                floating("sub-lang-list")
                    .absolute()
                    .top_0()
                    .left(px(12.))
                    .bottom(px(12.))
                    .w(px(220.))
                    .rounded(px(12.))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::outline())
                    .shadow(shadow(24., 0.5))
                    .child(
                        div()
                            .id("sub-langs")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&lang_scroll)
                            .p(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .on_children_prepainted(s.langs.reveal_in(&lang_scroll))
                                    .children(rows),
                            )
                            .child(scrollbar(&lang_scroll)),
                    ),
            )
        });
        let downloading = &s.downloading;
        let body = match &s.results {
            None => div()
                .p(px(16.))
                .text_color(theme::muted())
                .child("Searching…")
                .into_any_element(),
            Some(Err(e)) => div()
                .p(px(16.))
                .text_color(theme::muted())
                .child(format!("Search failed: {e}"))
                .into_any_element(),
            Some(Ok(list)) if list.is_empty() => div()
                .p(px(16.))
                .text_color(theme::muted())
                .child("No subtitles found for this language.")
                .into_any_element(),
            Some(Ok(list)) => div()
                .id("sub-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .px(px(8.))
                .pb(px(8.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(list.iter().enumerate().map(|(i, r)| {
                    let busy = downloading
                        .as_ref()
                        .is_some_and(|(item, res)| *item == self.player.key && *res == r.key);
                    let tags = [
                        r.provider_title.clone(),
                        score_label(r.score),
                        if r.perfect_match {
                            "Perfect match".into()
                        } else {
                            String::new()
                        },
                        if r.hearing_impaired {
                            "SDH".into()
                        } else {
                            String::new()
                        },
                        if r.forced {
                            "Forced".into()
                        } else {
                            String::new()
                        },
                    ];
                    let result = r.clone();
                    div()
                        .id(("sub-result", i))
                        .min_h(px(44.))
                        .px(px(12.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::tint(0.06)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(14.)).truncate().child(
                                    SharedString::from(
                                        first(&[&r.title, &r.display_title]).to_owned(),
                                    ),
                                ))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::muted())
                                        .truncate()
                                        .child(join(&tags)),
                                ),
                        )
                        .child(if busy {
                            div()
                                .text_size(px(12.))
                                .text_color(theme::muted())
                                .child("Downloading…")
                                .into_any_element()
                        } else if self.player.media.downloaded_subtitle(r).is_some() {
                            icon(Icon::DownloadDone, 20., theme::text()).into_any_element()
                        } else {
                            icon(Icon::Download, 20., theme::muted()).into_any_element()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.use_subtitle(result.clone(), cx);
                        }))
                }))
                .child(scrollbar(&scroll))
                .into_any_element(),
        };
        self.panel_shell("sub-search", Panel::SubtitleSearch, cx)
            .w(px(640.))
            .h(px((vh - 220.).clamp(240., 620.)))
            .child(picker)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .font_weight(FontWeight::NORMAL)
                    .child(body)
                    .children(dropdown),
            )
    }
}
