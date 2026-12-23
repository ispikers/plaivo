use crate::app::{Category, Choice, Nav, Plaivo};
use crate::player::TrackKind;
use crate::settings::{
    COUNTDOWN_STEPS, DENSITY_MAX, EpisodePoster, GridSpacing, HomeClock, SEEK_LARGE_STEPS,
    SEEK_SMALL_STEPS, SKIP_DELAY_MAX, Settings, SkipMode, Steps, ViewMode,
};
use crate::ui::item_menu::Pick;
use crate::ui::licenses::LICENSES;
use crate::ui::theme::{self, Icon};
use crate::ui::widgets::{
    Step, chip, danger_pill, drag_tracker, icon, nav_row, overlay_button, pill, round_button, row,
    scrollbar, section, stepper, toggle,
};
use crate::{logging, plex, shaders};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseUpEvent, SharedString, Stateful,
    Window, div, prelude::*, px,
};

const MPV_SOURCE: &str = "https://github.com/mpv-player/mpv";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MPV_VERSION: &str = env!("PLAIVO_MPV_VERSION");
const MPV_INFO: &str = concat!(
    "mpv ",
    env!("PLAIVO_MPV_VERSION"),
    " · FFmpeg ",
    env!("PLAIVO_FFMPEG_VERSION"),
    " · LGPL-2.1-or-later"
);
const CATEGORIES: [Category; 9] = [
    Category::General,
    Category::Appearance,
    Category::Playback,
    Category::Audio,
    Category::Services,
    Category::Downloads,
    Category::Shortcuts,
    Category::Advanced,
    Category::About,
];

pub fn nudge(value: u32, step: Step, steps: Steps, default: u32) -> u32 {
    let by = i64::from(steps.by);
    let delta = match step {
        Step::Reset => return default,
        Step::Down => -by,
        Step::Up => by,
    };
    (i64::from(value) + delta).clamp(i64::from(steps.min), i64::from(steps.max)) as u32
}

impl Plaivo {
    fn summary(&self, c: Category) -> String {
        match c {
            Category::General => {
                let home = self.home_server().map_or("No home server".into(), |s| {
                    format!("Home server: {}", s.name)
                });
                let count = |n: usize| {
                    if n == 1 {
                        "1 server".to_owned()
                    } else {
                        format!("{n} servers")
                    }
                };
                let plex = if self.account.token.is_some() {
                    count(self.account.servers.len())
                } else {
                    "Not signed in".into()
                };
                format!(
                    "{home} · Plex: {plex} · Jellyfin: {}",
                    count(self.account.jellyfin.len())
                )
            }
            Category::Appearance => format!(
                "Theme: {} · Library density: {}",
                self.settings.theme.label(),
                self.settings.density_label()
            ),
            Category::Playback => format!(
                "Default quality: {} · Autoplay {}",
                plex::quality_label(self.settings.quality, None),
                if self.settings.autoplay_next {
                    "on"
                } else {
                    "off"
                }
            ),
            Category::Advanced => format!(
                "Image cache · Debug logging {}",
                if self.settings.debug_logging {
                    "on"
                } else {
                    "off"
                }
            ),
            Category::Audio => self.languages_summary(),
            Category::Downloads => self.download_summary(),
            Category::Services => self.services.summary(),
            Category::Shortcuts => "Keys for the player and the rest of the app".into(),
            Category::Libraries
            | Category::AudioLanguage
            | Category::SubtitleLanguage
            | Category::LanguageOverride
            | Category::PlaybackOverride => String::new(),
            Category::About => match self.updates.summary() {
                Some(update) => format!("Version {VERSION} · {update}"),
                None => format!("Version {VERSION} · libmpv {MPV_VERSION}"),
            },
        }
    }

    pub fn pick_choices(&self, p: Pick) -> (&'static str, Vec<Choice>) {
        match p {
            Pick::Quality => (
                "Default quality",
                self.quality_choices(self.settings.quality, "Direct play, no transcoding".into()),
            ),
            Pick::HomeServer => ("Home server", self.home_server_choices()),
            Pick::Shader => ("Default shader", self.shader_choices(&self.settings.shader)),
            Pick::RuleQuality => ("Quality", self.rule_choices(p)),
            Pick::RuleShader => ("Shader", self.rule_choices(p)),
        }
    }

    pub fn apply_pick(&mut self, p: Pick, id: &str, cx: &mut Context<Self>) {
        match p {
            Pick::Quality => self.set_default_quality(id.parse().unwrap_or(0), cx),
            Pick::HomeServer => self.pick_home_server(id, cx),
            Pick::Shader => {
                id.clone_into(&mut self.settings.shader);
                self.save_settings_soon(cx);
            }
            Pick::RuleQuality | Pick::RuleShader => self.pick_rule(p, id, cx),
        }
    }

    fn render_playback_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let rules = self.render_playback_rules(cx);
        let s = &self.settings;
        let d = Settings::default();
        let skip_row = |id: &'static str,
                        title: &'static str,
                        detail: &'static str,
                        current: SkipMode,
                        credits: bool,
                        cx: &mut Context<Self>| {
            row(id, None, title, detail).child(div().flex().gap(px(6.)).children(
                SkipMode::ALL.map(|m| {
                    chip((id, m as usize), m.label(), m == current).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if credits {
                                this.settings.skip_credits = m;
                            } else {
                                this.settings.skip_intro = m;
                            }
                            this.save_settings_soon(cx);
                            cx.notify();
                        },
                    ))
                }),
            ))
        };
        let seek_row = |id: &'static str,
                        title: &'static str,
                        detail: &'static str,
                        value: u32,
                        large: bool,
                        cx: &mut Context<Self>| {
            let nudged = move |v: u32, step: Step| match large {
                true => nudge(v, step, SEEK_LARGE_STEPS, d.seek_large),
                false => nudge(v, step, SEEK_SMALL_STEPS, d.seek_small),
            };
            row(id, None, title, detail).child(stepper(
                id,
                format!("{value} s"),
                (
                    nudged(value, Step::Down) != value,
                    nudged(value, Step::Up) != value,
                ),
                cx.listener(move |this, step: &Step, _, cx| {
                    let s = &mut this.settings;
                    if large {
                        s.seek_large = nudged(s.seek_large, *step);
                    } else {
                        s.seek_small = nudged(s.seek_small, *step);
                    }
                    this.save_settings_soon(cx);
                    cx.notify();
                }),
            ))
        };
        let delay_row = |id: &'static str,
                         detail: &'static str,
                         value: i32,
                         field: fn(&mut Settings) -> &mut i32,
                         cx: &mut Context<Self>| {
            row(id, None, "Delay", detail).child(stepper(
                id,
                format!("{value:+} s"),
                (value > -SKIP_DELAY_MAX, value < SKIP_DELAY_MAX),
                cx.listener(move |this, step: &Step, _, cx| {
                    let v = field(&mut this.settings);
                    *v = match step {
                        Step::Reset => 0,
                        Step::Down => (*v - 1).max(-SKIP_DELAY_MAX),
                        Step::Up => (*v + 1).min(SKIP_DELAY_MAX),
                    };
                    this.save_settings_soon(cx);
                    cx.notify();
                }),
            ))
        };
        let up_next = section("Up next")
            .child(
                toggle_row(
                    "autoplay",
                    "Autoplay next episode",
                    "Plays the next episode in the queue when one ends",
                    s.autoplay_next,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.autoplay_next.toggle();
                    this.save_settings_soon(cx);
                    cx.notify();
                })),
            )
            .when(s.autoplay_next, |d| {
                d.child(
                    row(
                        "countdown",
                        None,
                        "Countdown",
                        "Seconds before the next video plays",
                    )
                    .child(stepper(
                        "countdown",
                        format!("{} s", s.autoplay_countdown),
                        (
                            s.autoplay_countdown > COUNTDOWN_STEPS.min,
                            s.autoplay_countdown < COUNTDOWN_STEPS.max,
                        ),
                        cx.listener(|this, step: &Step, _, cx| {
                            this.settings.autoplay_countdown = nudge(
                                this.settings.autoplay_countdown,
                                *step,
                                COUNTDOWN_STEPS,
                                Settings::default().autoplay_countdown,
                            );
                            this.save_settings_soon(cx);
                            cx.notify();
                        }),
                    )),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap(px(28.))
            .child(
                section("Video")
                    .child(
                        nav_row(
                            "quality",
                            Icon::HighQuality,
                            "Default quality",
                            plex::quality_label(s.quality, None),
                        )
                        .on_click(
                            cx.listener(|this, _, _, cx| this.open_picker(Pick::Quality, cx)),
                        ),
                    )
                    .child(
                        nav_row(
                            "shader",
                            Icon::Sparkle,
                            "Default shader",
                            shaders::name(&s.shader),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.open_picker(Pick::Shader, cx))),
                    ),
            )
            .child(rules)
            .child(up_next)
            .child(
                section("Skip markers")
                    .child(skip_row(
                        "skip-intro",
                        "Intro",
                        "Opening titles and recaps",
                        s.skip_intro,
                        false,
                        cx,
                    ))
                    .when(s.skip_intro == SkipMode::Auto, |d| {
                        d.child(delay_row(
                            "skip-intro-delay",
                            "Seconds after the intro starts to skip it; negative skips earlier",
                            s.skip_intro_delay,
                            |s| &mut s.skip_intro_delay,
                            cx,
                        ))
                    })
                    .child(skip_row(
                        "skip-credits",
                        "Credits",
                        "End credits",
                        s.skip_credits,
                        true,
                        cx,
                    ))
                    .when(s.skip_credits == SkipMode::Auto, |d| {
                        d.child(delay_row(
                            "skip-credits-delay",
                            "Seconds after the credits start to skip them; negative skips earlier",
                            s.skip_credits_delay,
                            |s| &mut s.skip_credits_delay,
                            cx,
                        ))
                    }),
            )
            .child(
                section("Seeking")
                    .child(seek_row(
                        "seek-small",
                        "Small step",
                        "← and → keys, and the seek buttons",
                        s.seek_small,
                        false,
                        cx,
                    ))
                    .child(seek_row(
                        "seek-large",
                        "Large step",
                        "Shift + ← and Shift + →",
                        s.seek_large,
                        true,
                        cx,
                    )),
            )
            .child(
                section("Player").child(
                    toggle_row(
                        "stop-on-close",
                        "Close stops playback",
                        "Close and Esc stop playback instead of minimizing",
                        s.stop_on_close,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.stop_on_close.toggle();
                        this.save_settings_soon(cx);
                        cx.notify();
                    })),
                ),
            )
    }

    fn render_library_manager(&mut self, cx: &mut Context<Self>) -> Div {
        let groups = self.sections_in_order(true);
        let mut body = div().flex().flex_col().gap(px(28.));
        for (server, rows) in groups {
            let last = rows.len().saturating_sub(1);
            body = body.child(section(server.to_owned()).children(
                rows.into_iter().enumerate().map(|(i, x)| {
                    let id = x.id.clone();
                    let server = x.server.clone();
                    let hidden = self.settings.library_hidden(&id);
                    let mover = |n: usize, i_: Icon, step: isize, enabled: bool| {
                        let id = id.clone();
                        overlay_button(
                            (SharedString::from(format!("move-{id}")), n),
                            i_,
                            36.,
                            22.,
                            theme::black(0.),
                            theme::tint(0.08),
                            theme::text(),
                        )
                        .when(!enabled, |d| d.opacity(0.3).cursor_default())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if enabled {
                                this.move_library(&id, step, cx);
                            }
                        }))
                    };
                    let up = mover(0, Icon::ExpandLess, -1, i > 0);
                    let down = mover(1, Icon::ExpandMore, 1, i < last);
                    row(
                        SharedString::from(format!("lib-{id}")),
                        Some(if x.kind == plex::ItemKind::Movie {
                            Icon::Movie
                        } else {
                            Icon::Tv
                        }),
                        x.title.clone(),
                        if hidden { "Hidden" } else { "" },
                    )
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::tint(0.12)))
                    .child(up)
                    .child(down)
                    .child(toggle(!hidden))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.set_library_hidden(&id, !hidden);
                        this.save_settings_soon(cx);
                        this.sync_server_hidden(&server, cx);
                        this.load_home(cx);
                        cx.notify();
                    }))
                }),
            ));
        }
        let unlisted: Vec<(String, String)> = self
            .servers
            .iter()
            .filter(|s| !self.sections.iter().any(|x| x.server == s.id))
            .map(|s| (s.id.clone(), s.name.clone()))
            .chain(self.offline_servers.iter().cloned())
            .collect();
        for (id, name) in unlisted {
            let hidden = self.settings.server_hidden(&id);
            let detail = if hidden {
                "Hidden · Plaivo won't connect to this server"
            } else if plex::is_down(&id) {
                "Couldn't connect, so its libraries aren't listed"
            } else {
                "Loading libraries…"
            };
            body = body.child(
                section(name).child(
                    row(
                        SharedString::from(format!("server-{id}")),
                        Some(Icon::Server),
                        "All libraries",
                        detail,
                    )
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::tint(0.12)))
                    .child(toggle(!hidden))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_server_hidden(&id, !hidden, cx)),
                    ),
                ),
            );
        }
        body
    }

    fn move_library(&mut self, id: &str, step: isize, cx: &mut Context<Self>) {
        let arranged: Vec<String> = self
            .sections_in_order(true)
            .into_iter()
            .flat_map(|(_, rows)| rows.into_iter().map(|r| r.id.clone()))
            .collect();
        self.settings.move_library(&arranged, id, step);
        self.save_settings_soon(cx);
        if self.home_ready {
            self.build_home(cx);
        }
        cx.notify();
    }

    fn render_advanced_settings(&mut self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(28.))
            .child(
                section("Storage").child(
                    row(
                        "clear-cache",
                        Some(Icon::Refresh),
                        "Clear cache",
                        "Removes cached artwork and library data",
                    )
                    .child(
                        pill("clear-cache-button", "Clear", None, false)
                            .on_click(cx.listener(|this, _, _, cx| this.clear_image_cache(cx))),
                    ),
                ),
            )
            .child(
                section("Logging")
                    .child(
                        toggle_row(
                            "debug-logging",
                            "Debug logging",
                            "Useful when reporting a problem",
                            self.settings.debug_logging,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.debug_logging.toggle();
                            this.save_settings_soon(cx);
                            logging::set_debug(this.settings.debug_logging);
                            if let Some(m) = &this.player.mpv {
                                m.sync_log_level();
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        nav_row(
                            "logs",
                            Icon::Info,
                            "Logs",
                            "Kept in memory until Plaivo closes; export to share them",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(Nav::Logs, true, cx))),
                    ),
            )
            .child(
                section("Reset").child(
                    row(
                        "reset-data",
                        Some(Icon::Delete),
                        "Delete all data",
                        "Signs you out and deletes settings, cache, logs and downloads",
                    )
                    .child(
                        danger_pill("reset-data-button", "Delete").on_click(
                            cx.listener(|this, _, window, cx| this.confirm_reset(window, cx)),
                        ),
                    ),
                ),
            )
    }

    pub fn render_settings_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let category = self.settings_page;
        let body = match category {
            None => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(CATEGORIES.map(|c| {
                    let entry = if c == Category::About && self.updates.attention() {
                        row(c.title(), Some(c.icon()), c.title(), self.summary(c))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::tint(0.12)))
                            .child(
                                pill("about-restart-to-update", "Restart to update", None, true)
                                    .occlude()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.restart_to_update(cx)),
                                    ),
                            )
                            .child(icon(Icon::ChevronRight, 22., theme::muted()))
                    } else {
                        nav_row(c.title(), c.icon(), c.title(), self.summary(c))
                    };
                    entry.on_click(cx.listener(move |this, _, _, cx| {
                        if c == Category::Audio {
                            this.sync_languages(cx);
                        }
                        this.navigate(Nav::Settings(Some(c)), true, cx);
                    }))
                })),
            Some(Category::General) => {
                let home = match self.home_server() {
                    Some(home) => nav_row("home-server", Icon::Home, "Home server", home.name)
                        .on_click(
                            cx.listener(|this, _, _, cx| this.open_picker(Pick::HomeServer, cx)),
                        )
                        .into_any_element(),
                    None => {
                        note("No servers found. Sign in to Plex or add a Jellyfin server below.")
                            .into_any_element()
                    }
                };
                let servers = section("Servers")
                    .child(home)
                    .child(
                        nav_row(
                            "libraries",
                            Icon::Sort,
                            "Manage libraries",
                            "Choose which libraries and servers Plaivo uses, and their order",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.navigate(Nav::Settings(Some(Category::Libraries)), true, cx);
                        })),
                    )
                    .child(
                        nav_row(
                            "watch-relay",
                            Icon::Group,
                            "Watch Together relay",
                            if self.settings.watch_relay.is_empty() {
                                "Public relays".to_owned()
                            } else {
                                self.settings.watch_relay.clone()
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.open_relay_picker(cx))),
                    );
                div()
                    .flex()
                    .flex_col()
                    .gap(px(28.))
                    .child(servers)
                    .child(section("Accounts").children(self.account_rows(cx)))
            }
            Some(Category::Libraries) => self.render_library_manager(cx),
            Some(Category::Appearance) => self.render_appearance(cx),
            Some(Category::Playback) => self.render_playback_settings(cx),
            Some(Category::Audio) => self.render_audio_settings(cx),
            Some(Category::AudioLanguage) => self.render_language_list(TrackKind::Audio, cx),
            Some(Category::SubtitleLanguage) => self.render_language_list(TrackKind::Subtitle, cx),
            Some(Category::LanguageOverride) => self.render_language_override(cx),
            Some(Category::PlaybackOverride) => self.render_playback_override(cx),
            Some(Category::Downloads) => self.render_download_settings(cx),
            Some(Category::Services) => self.render_services(cx),
            Some(Category::Shortcuts) => self.render_shortcuts(cx),
            Some(Category::Advanced) => self.render_advanced_settings(cx),
            Some(Category::About) => div()
                .flex()
                .flex_col()
                .gap(px(28.))
                .child(self.render_updates(cx))
                .child(
                    section("Plaivo")
                        .child(row(
                            "version",
                            Some(Icon::PlayCircle),
                            "Plaivo",
                            format!("Version {VERSION}"),
                        ))
                        .child(
                            row("libmpv", Some(Icon::Movie), "libmpv", MPV_INFO).child(
                                pill("mpv-source", "Source", Some(Icon::OpenInNew), false)
                                    .on_click(|_, _, cx| cx.open_url(MPV_SOURCE)),
                            ),
                        )
                        .child(
                            nav_row(
                                "licenses",
                                Icon::Info,
                                "Open-source licenses",
                                format!("libmpv, FFmpeg and {} more", LICENSES.len() - 2),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.navigate(Nav::Licenses(None), true, cx);
                            })),
                        )
                        .child(note(
                            "Plaivo uses Trakt but is not endorsed or certified by Trakt.",
                        )),
                ),
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .when(category.is_some(), |d| {
                d.child(
                    round_button(
                        "settings-back",
                        Icon::Back,
                        40.,
                        22.,
                        theme::black(0.),
                        theme::tint(0.08),
                        theme::text(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                )
            })
            .child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(category.map_or("Settings", Category::title)),
            )
            .when(category == Some(Category::LanguageOverride), |d| {
                d.child(div().flex_1()).children(self.rule_actions(cx))
            })
            .when(category == Some(Category::PlaybackOverride), |d| {
                d.child(div().flex_1())
                    .children(self.playback_rule_actions(cx))
            });
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id(("settings", category.map_or(0, |c| c as usize + 1)))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_scroll)
                    .child(
                        div()
                            .w_full()
                            .px(px(32.))
                            .py(px(32.))
                            .flex()
                            .flex_col()
                            .gap(px(28.))
                            .child(header)
                            .child(body),
                    ),
            )
            .child(scrollbar(&self.settings_scroll))
            .into_any_element()
    }
}

impl Category {
    fn title(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Libraries => "Manage libraries",
            Category::Appearance => "Appearance",
            Category::Playback => "Playback",
            Category::Audio => "Audio & Subtitles",
            Category::AudioLanguage => "Audio language",
            Category::SubtitleLanguage => "Subtitle language",
            Category::LanguageOverride => "Language override",
            Category::PlaybackOverride => "Playback override",
            Category::Downloads => "Downloads",
            Category::Services => "Services",
            Category::Shortcuts => "Keyboard shortcuts",
            Category::Advanced => "Advanced",
            Category::About => "About",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Category::General | Category::Libraries => Icon::Settings,
            Category::Appearance => Icon::Palette,
            Category::Playback | Category::PlaybackOverride => Icon::PlayCircle,
            Category::Audio
            | Category::AudioLanguage
            | Category::SubtitleLanguage
            | Category::LanguageOverride => Icon::Subtitles,
            Category::Downloads => Icon::Download,
            Category::Services => Icon::Check,
            Category::Shortcuts => Icon::Keyboard,
            Category::Advanced => Icon::Build,
            Category::About => Icon::Info,
        }
    }
}

struct CardToggle {
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    on: bool,
    field: fn(&mut Settings) -> &mut bool,
    rebuild: bool,
}

fn option_block(i: Icon, title: &'static str, body: impl IntoElement) -> Div {
    div()
        .w_full()
        .p(px(16.))
        .rounded(px(12.))
        .bg(theme::surface())
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(icon(i, 24., theme::muted()))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                ),
        )
        .child(body)
}

impl Plaivo {
    fn segmented<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        options: &[(T, &'static str)],
        current: T,
        set: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded_full()
            .bg(theme::tint(0.06))
            .children(options.iter().enumerate().map(|(i, &(value, label))| {
                let selected = value == current;
                div()
                    .id((id, i))
                    .flex_1()
                    .h(px(36.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(theme::text())
                            .text_color(theme::bg())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!selected, |d| d.hover(|s| s.bg(theme::tint(0.08))))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| set(this, value, cx)))
            }))
    }

    fn set_density(&mut self, d: u32, cx: &mut Context<Self>) {
        if self.settings.density != d {
            self.settings.density = d;
            self.save_settings_soon(cx);
            cx.notify();
        }
    }

    fn density_slider(&self, cx: &mut Context<Self>) -> Div {
        let at = self.settings.density.clamp(1, DENSITY_MAX);
        let frac = (at - 1) as f32 / (DENSITY_MAX - 1) as f32;
        let stops = (0..DENSITY_MAX).map(|i| {
            let filled = i < at - 1;
            div()
                .absolute()
                .top(px(10.))
                .left(gpui::relative(i as f32 / (DENSITY_MAX - 1) as f32))
                .ml(px(-2.))
                .size(px(4.))
                .rounded_full()
                .bg(if filled {
                    theme::bg().into()
                } else {
                    theme::muted()
                })
        });
        let zones = (1..=DENSITY_MAX).map(|d| {
            div()
                .id(("density-stop", d as usize))
                .flex_1()
                .h_full()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.view.density_drag = true;
                        this.set_density(d, cx);
                        cx.notify();
                    }),
                )
        });
        let end_drag =
            |this: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
                if std::mem::take(&mut this.view.density_drag) {
                    cx.notify();
                }
            };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .relative()
                    .h(px(24.))
                    .mx(px(4.))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(9.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(theme::tint(0.12)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(9.))
                            .h(px(6.))
                            .w(gpui::relative(frac))
                            .rounded_full()
                            .bg(theme::text()),
                    )
                    .children(stops)
                    .child(
                        div()
                            .absolute()
                            .top(px(2.))
                            .left(gpui::relative(frac))
                            .ml(px(-2.))
                            .w(px(4.))
                            .h(px(20.))
                            .rounded(px(2.))
                            .bg(theme::text()),
                    )
                    .child(div().absolute().size_full().flex().children(zones))
                    .on_mouse_up(MouseButton::Left, cx.listener(end_drag))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(end_drag))
                    .when(self.view.density_drag, |d| {
                        d.child(drag_tracker(cx.listener(|this, f: &f32, _, cx| {
                            this.set_density(
                                ((*f * DENSITY_MAX as f32) as u32 + 1).min(DENSITY_MAX),
                                cx,
                            );
                        })))
                    }),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(12.))
                    .text_color(theme::muted())
                    .child("Compact")
                    .child("Comfortable"),
            )
    }

    fn render_appearance(&mut self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let toggles = [
            CardToggle {
                id: "episode-numbers",
                title: "Show episode numbers on cards",
                detail: "Show season and episode number on episode cards",
                on: s.episode_numbers,
                field: |s| &mut s.episode_numbers,
                rebuild: true,
            },
            CardToggle {
                id: "season-posters",
                title: "Show season posters on tabs",
                detail: "Show each season's poster above its tab",
                on: s.season_posters,
                field: |s| &mut s.season_posters,
                rebuild: false,
            },
            CardToggle {
                id: "hide-spoilers",
                title: "Hide spoilers for unwatched episodes",
                detail: "Blur thumbnails and hide descriptions of unwatched episodes",
                on: s.hide_spoilers,
                field: |s| &mut s.hide_spoilers,
                rebuild: true,
            },
            CardToggle {
                id: "watched-indicators",
                title: "Show watched indicators",
                detail: "Show a checkmark on watched movies, shows and episodes",
                on: s.watched_indicators,
                field: |s| &mut s.watched_indicators,
                rebuild: false,
            },
        ];
        let toggles: Vec<_> = toggles
            .into_iter()
            .map(
                |CardToggle {
                     id,
                     title,
                     detail,
                     on,
                     field,
                     rebuild,
                 }| {
                    toggle_row(id, title, detail, on).on_click(cx.listener(
                        move |this, _, _, cx| {
                            let v = field(&mut this.settings);
                            *v = !*v;
                            if rebuild {
                                this.cards_changed(cx);
                            } else {
                                this.save_settings_soon(cx);
                                cx.notify();
                            }
                        },
                    ))
                },
            )
            .collect();
        let view = self.segmented(
            "view-mode",
            &ViewMode::ALL.map(|m| (m, m.label())),
            s.view_mode,
            |this, m, cx| {
                this.settings.view_mode = m;
                this.cards_changed(cx);
            },
            cx,
        );
        let spacing = self.segmented(
            "grid-spacing",
            &GridSpacing::ALL.map(|g| (g, g.label())),
            s.grid_spacing,
            |this, g, cx| {
                this.settings.grid_spacing = g;
                this.save_settings_soon(cx);
                cx.notify();
            },
            cx,
        );
        let poster = self.segmented(
            "episode-poster",
            &EpisodePoster::ALL.map(|p| (p, p.label())),
            s.episode_poster,
            |this, p, cx| {
                this.settings.episode_poster = p;
                this.cards_changed(cx);
            },
            cx,
        );
        let clock = self.segmented(
            "home-clock",
            &HomeClock::ALL.map(|c| (c, c.label())),
            s.home_clock,
            |this, c, cx| {
                this.settings.home_clock = c;
                this.save_settings_soon(cx);
                cx.notify();
            },
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(28.))
            .child(
                section("Display")
                    .child(
                        row(
                            "theme",
                            Some(Icon::Contrast),
                            "Theme",
                            self.settings.theme.label(),
                        )
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::tint(0.12)))
                        .child(icon(Icon::ChevronRight, 22., theme::muted()))
                        .on_click(cx.listener(|this, _, _, cx| this.open_theme_picker(cx))),
                    )
                    .child(option_block(Icon::Schedule, "Home screen clock", clock)),
            )
            .child(
                section("Library & cards")
                    .child(option_block(Icon::ViewList, "View mode", view))
                    .child(option_block(
                        Icon::GridView,
                        "Library density",
                        self.density_slider(cx),
                    ))
                    .child(option_block(Icon::ScaleFill, "Grid spacing", spacing))
                    .child(option_block(Icon::Image, "Episode poster style", poster))
                    .children(toggles),
            )
    }
}

pub fn note(text: &'static str) -> Div {
    div()
        .pb(px(4.))
        .text_size(px(13.))
        .text_color(theme::muted())
        .child(text)
}

pub fn toggle_row(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    row(id, None, title, detail)
        .cursor_pointer()
        .hover(|s| s.bg(theme::tint(0.12)))
        .child(toggle(on))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steppers_clamp_and_reset() {
        assert_eq!(nudge(10, Step::Up, SEEK_SMALL_STEPS, 10), 15);
        assert_eq!(nudge(60, Step::Up, SEEK_SMALL_STEPS, 10), 60);
        assert_eq!(nudge(5, Step::Down, SEEK_SMALL_STEPS, 10), 5);
        assert_eq!(nudge(0, Step::Down, COUNTDOWN_STEPS, 5), 0);
        assert_eq!(nudge(25, Step::Reset, SEEK_SMALL_STEPS, 10), 10);
    }
}
