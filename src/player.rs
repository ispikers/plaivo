use crate::app::{Card, Choice, Nav, Page, Plaivo, card_for, first, join};
use crate::downloads::Local;
use crate::plex::{
    self, Ctx, Item, ItemKind, MarkerKind, Media, Picks, Quality, Server, SkipLabels, Source,
    Timeline, Transcode, resolve_playable,
};
use crate::prefs::{self, LanguagePrefs, LanguageRule, TrackInfo};
use crate::settings::{
    CardPrefs, Scale, SkipMode, auto_skip_due, auto_skip_notice_at, auto_skip_notice_shown,
    library_key, seek_cancels_auto_skip, skip_button_shown,
};
use crate::ui::theme::{self, Icon};
use crate::ui::widgets::Step;
use crate::video_host::{self, Region};
use crate::{media_session, mpv, shaders, store};
use futures::StreamExt;
use gpui::{Context, ScrollStrategy, SharedString, Task, UniformListScrollHandle};
use plaivo_core::prefs::language_label;
use plaivo_core::show_tracks::{SubtitleChoice, TrackChoices};
use plaivo_core::trackers::{self, PlayState};
use plaivo_core::watch_together::HOST_PICKS;
use serde::Deserialize;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CONTROLS_FOR: Duration = Duration::from_secs(3);
const HINT_FOR: Duration = Duration::from_millis(1200);
pub const WATCH_HINT_FOR: Duration = Duration::from_secs(4);
const QUIT_REPORT_WAIT: Duration = Duration::from_secs(2);
const REPORT_EVERY: Duration = Duration::from_secs(10);
const HOME_REFRESH: Duration = Duration::from_secs(120);
const CACHE_RENDER: Duration = Duration::from_millis(250);
const ENDS_DRIFT: Duration = Duration::from_secs(2);
const SESSION_SYNC_SECS: f64 = 5.0;
const MAX_TICK_GAP: f64 = 2.0;
const SESSION_POSTER: (u32, u32) = (400, 600);

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum MpvTrackType {
    Audio,
    Sub,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct MpvTrack {
    id: i64,
    #[serde(rename = "type")]
    kind: MpvTrackType,
    title: Option<String>,
    lang: Option<String>,
    codec: Option<String>,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    forced: bool,
    #[serde(default)]
    default: bool,
    #[serde(default)]
    external: bool,
    #[serde(rename = "external-filename")]
    external_filename: Option<String>,
    #[serde(rename = "demux-channel-count")]
    channels: Option<i64>,
}

fn codec_name(codec: &str) -> String {
    match codec {
        "subrip" => "SRT",
        "ass" => "ASS",
        "ssa" => "SSA",
        "webvtt" => "WebVTT",
        "mov_text" => "TX3G",
        "hdmv_pgs_subtitle" => "PGS",
        "hdmv_text_subtitle" => "TextST",
        "dvd_subtitle" => "VobSub",
        "dvb_subtitle" => "DVB",
        "arib_caption" => "ARIB",
        "truehd" => "TrueHD",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "h264" => "H.264",
        "mpeg2video" => "MPEG-2",
        c if c.starts_with("pcm_") => "PCM",
        c => return c.to_uppercase(),
    }
    .into()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Tracks,
    SubtitleSearch,
    Settings,
    Quality,
    Speed,
    Output,
    Shader,
    Info,
    Queue,
}

impl Panel {
    pub fn root(self) -> Panel {
        match self {
            Panel::Tracks | Panel::SubtitleSearch => Panel::Tracks,
            Panel::Queue => Panel::Queue,
            Panel::Settings
            | Panel::Quality
            | Panel::Speed
            | Panel::Output
            | Panel::Shader
            | Panel::Info => Panel::Settings,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

impl TrackKind {
    pub fn prop(self) -> &'static str {
        match self {
            TrackKind::Audio => "aid",
            TrackKind::Subtitle => "sid",
        }
    }
}

#[derive(Default)]
pub struct SubSearch {
    pub language: String,
    pub picking: bool,
    pub langs: crate::ui::widgets::TypeAhead,
    pub lang_scroll: gpui::ScrollHandle,
    pub results: Option<Result<Vec<plex::SubtitleResult>, String>>,
    pub downloading: Option<(String, String)>,
    pub generation: u64,
}

#[derive(Clone)]
pub struct Skip {
    pub labels: SkipLabels,
    pub start: f64,
    pub end: f64,
    auto: bool,
    at: f64,
    notice: f64,
}

pub type Crumb = (SharedString, Option<Nav>);

#[derive(Default)]
pub struct Player {
    pub server: Option<Server>,
    pub mpv: Option<mpv::Mpv>,
    pub host: Option<video_host::VideoHost>,
    session: Option<media_session::Session>,
    session_synced: f64,
    pub active: bool,
    pub key: String,
    pub time: f64,
    pub duration: f64,
    pub cached: f64,
    pub speed: f64,
    pub audio_delay: f64,
    pub sub_delay: f64,
    languages: LanguagePrefs,
    rule: Option<LanguageRule>,
    choices: TrackChoices,
    tracks_picked: bool,
    pub media: Media,
    pub skips: Vec<Skip>,
    credits: Option<f64>,
    last_seek: Option<f64>,
    up_next_cancelled: bool,
    up_next_anchor: Option<f64>,
    advancing: bool,
    pub shader: String,
    pub quality: u32,
    library: String,
    pub shader_applied: &'static str,
    shader_failed: &'static str,
    transcode: Option<String>,
    transcode_audio: Option<usize>,
    burned_sub: Option<usize>,
    pending_sub: Option<String>,
    local: bool,
    pub paused: bool,
    last_report: Option<Instant>,
    reported: Option<PlayState>,
    session_released: bool,
    stop_sent: bool,
    reloads: u64,
    sub_batch: u64,
    subs_pending: usize,
    pub tracker: Option<trackers::Media>,
    external_subs: ExternalSubs,
    pub title: SharedString,
    pub title_link: Option<Nav>,
    pub crumbs: Vec<Crumb>,
    pub queue: Vec<Card>,
    queue_show: (String, String),
    pub queue_scroll: UniformListScrollHandle,
    pub buffering: bool,
    pub switching: bool,
    pub click_paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub audio_tracks: Vec<Choice>,
    pub sub_tracks: Vec<Choice>,
    pub video_ready: bool,
    pub mini: bool,
    pub controls: bool,
    pub panel: Option<Panel>,
    pub info: Vec<(SharedString, SharedString)>,
    pub devices: Vec<Choice>,
    hide_task: Option<Task<()>>,
    controls_until: Option<Instant>,
    play_gen: u64,
    pub opening: bool,
    pub sub_search: SubSearch,
    home_refreshed: Option<Instant>,
    cache_render: bool,
    pub hint: Option<(Icon, SharedString)>,
    hint_task: Option<Task<()>>,
    clock_task: Option<Task<()>>,
    report_task: Option<Task<()>>,
    ends: Option<(SystemTime, SharedString)>,
    reports: Reports,
}

struct Reports(mpsc::Sender<Box<dyn FnOnce() + Send>>);

impl Default for Reports {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::spawn(move || rx.into_iter().for_each(|job| job()));
        Self(tx)
    }
}

impl Reports {
    // One thread, so a playback's reports reach the server in order and "stopped" is always last.
    fn queue<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> mpsc::Receiver<T> {
        let (tx, rx) = mpsc::channel();
        let _ = self.0.send(Box::new(move || {
            let _ = tx.send(job());
        }));
        rx
    }
}

const AUDIO_CODECS: &str = "aac,ac3,eac3,mp3";

struct Opened {
    url: String,
    transcode: Option<Transcode>,
    picks: Picks,
    local: Option<Local>,
}

struct StartTracks {
    aid: String,
    sid: String,
    pending_sub: Option<String>,
}

impl StartTracks {
    fn auto() -> Self {
        Self {
            aid: "auto".into(),
            sid: "auto".into(),
            pending_sub: None,
        }
    }
}

type ExternalSubs = Vec<(String, plex::Stream)>;

pub fn score_label(score: Option<f64>) -> String {
    score.map_or_default(|s| format!("Score {s:.0}"))
}

fn external_label(score: Option<f64>) -> String {
    match score {
        Some(_) => format!("External ({})", score_label(score)),
        None => "External".into(),
    }
}

fn loaded_stream<'a>(
    subs: &'a [(String, plex::Stream)],
    track: &MpvTrack,
) -> Option<&'a plex::Stream> {
    let file = track.external_filename.as_deref()?;
    subs.iter().find(|(url, _)| url == file).map(|(_, st)| st)
}

fn remote_tracks(
    srv: &Server,
    media: &Media,
    t: Option<&Transcode>,
    picks: Picks,
) -> (ExternalSubs, StartTracks) {
    let transcoding = t.is_some();
    let subs = media
        .part
        .first()
        .map_or_default(|p| remote_subs(srv, p, transcoding));
    let aid = match (t, picks.audio) {
        (None, Some(i)) => (i + 1).to_string(),
        _ => "auto".into(),
    };
    let wanted = picks
        .subtitle
        .filter(|_| t.is_none_or(|t| t.burn.is_none()))
        .and_then(|i| Some((i, media.subtitle_streams().nth(i)?)));
    let (sid, pending_sub) = match wanted.map(|(i, s)| (i, s.subtitle_file(transcoding))) {
        Some((_, Some((key, _)))) => ("no".to_owned(), Some(srv.media_url(key))),
        Some((i, None)) if !transcoding => (embedded_track_id(media, i).to_string(), None),
        _ => ("no".to_owned(), None),
    };
    (
        subs,
        StartTracks {
            aid,
            sid,
            pending_sub,
        },
    )
}

fn embedded_track_id(media: &Media, subtitle: usize) -> usize {
    media
        .subtitle_streams()
        .take(subtitle)
        .filter(|s| s.key.is_empty())
        .count()
        + 1
}

fn remote_subs(srv: &Server, part: &plex::Part, transcoding: bool) -> ExternalSubs {
    part.stream
        .iter()
        .filter_map(|st| {
            let (key, _) = st.subtitle_file(transcoding)?;
            Some((srv.media_url(key), st.clone()))
        })
        .collect()
}

fn heading(it: &Item) -> (String, Vec<String>) {
    let duration = it.duration.map_or_default(plex::fmt_duration);
    let (title, parts) = match it.kind {
        ItemKind::Episode => (
            it.grandparent_title.clone(),
            vec![it.episode_label(), it.title.clone(), duration],
        ),
        _ => (
            it.title.clone(),
            vec![it.year.map_or_default(|y| y.to_string()), duration],
        ),
    };
    (title, parts.into_iter().filter(|p| !p.is_empty()).collect())
}

fn queue_card(e: &Item, server: &str, prefs: &CardPrefs) -> Card {
    Card {
        meta: e.duration.map_or_default(plex::fmt_duration).into(),
        ..card_for(e, true, server, prefs)
    }
}

impl Plaivo {
    fn ensure_player(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.player.mpv.is_some() {
            return Ok(());
        }
        let host = video_host::create(self.window)?;
        let wid = host.wid().to_string();
        let conf_dir = store::config_dir().to_string_lossy().into_owned();
        let (mut last_time, mut last_cache) = (0.0f64, 0.0f64);
        let device = self.audio_device();
        let [aspect, panscan] = self.settings.scale.mpv();
        let volume = self.settings.volume.to_string();
        let opts = [
            aspect,
            panscan,
            ("audio-device", device),
            ("volume", volume.as_str()),
            ("mute", if self.settings.muted { "yes" } else { "no" }),
            ("wid", wid.as_str()),
            ("vo", "gpu-next"),
            ("hwdec", "auto-safe"),
            // Default lanczos upscaling was ~30% GPU for 1080p on an M4 Air; hermite ~16%, softer but no ringing.
            ("scale", "hermite"),
            ("target-colorspace-hint", "yes"),
            ("af", "scaletempo2"),
            ("idle", "yes"),
            ("keep-open", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-cursor", "no"),
            ("cursor-autohide", "no"),
            ("cache", "yes"),
            ("cache-secs", "60"),
            ("demuxer-max-bytes", "150MiB"),
            ("demuxer-max-back-bytes", "32MiB"),
            ("stream-lavf-o", "reconnect_delay_max=120"),
            ("user-agent", "Plaivo"),
            ("audio-client-name", "Plaivo"),
            ("config-dir", conf_dir.as_str()),
            ("config", "yes"),
            (
                "gpu-context",
                if cfg!(target_os = "macos") {
                    "macvk"
                } else {
                    "auto"
                },
            ),
        ];
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let mpv = mpv::Mpv::new(&opts, move |e| {
            let throttle = |last: &mut f64, t: f64, step: f64| {
                if (t - *last).abs() < step {
                    return true;
                }
                *last = t;
                false
            };
            match e {
                mpv::Event::Time(t) if throttle(&mut last_time, t, 0.25) => return,
                mpv::Event::Cached(t) if throttle(&mut last_cache, t, 1.0) => return,
                _ => {}
            }
            let _ = tx.unbounded_send(e);
        })?;
        cx.spawn(async move |this, cx| {
            while let Some(e) = rx.next().await {
                if this.update(cx, |this, cx| this.on_mpv(e, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        match media_session::Session::new(self.window, move |c| {
            let _ = tx.unbounded_send(c);
        }) {
            Ok(s) => self.player.session = Some(s),
            Err(e) => log::warn!("media session: {e}"),
        }
        cx.spawn(async move |this, cx| {
            while let Some(c) = rx.next().await {
                if this
                    .update(cx, |this, cx| this.on_media_command(c, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        self.player.host = Some(host);
        self.player.mpv = Some(mpv);
        self.player.volume = f64::from(self.settings.volume);
        self.player.muted = self.settings.muted;
        self.player.speed = 1.0;
        self.apply_sub_style();
        Ok(())
    }

    pub fn play(&mut self, server: String, key: String, cx: &mut Context<Self>) {
        self.play_with(server, key, None, false, cx);
    }

    fn play_with(
        &mut self,
        server: String,
        key: String,
        version: Option<usize>,
        from_start: bool,
        cx: &mut Context<Self>,
    ) {
        log::info!("play request {server}/{key}");
        if !self.watch.can_start(&server, &key) {
            return self.toast(HOST_PICKS, cx);
        }
        if version.is_none()
            && self.playing()
            && self.player.key == key
            && self.player.server.as_ref().is_some_and(|s| s.id == server)
        {
            if self.player.paused {
                self.toggle_pause();
            }
            self.cancel_pending_play();
            return self.expand_player(cx);
        }
        self.player.play_gen += 1;
        let gen_ = self.player.play_gen;
        let downloaded = || {
            self.offline
                .iter()
                .any(|(s, it)| *s == server && it.rating_key == key)
        };
        let Some(srv) = self.server(&server).or_else(|| {
            downloaded().then(|| Server {
                id: server.clone(),
                ..Default::default()
            })
        }) else {
            return self.advance_failed();
        };
        self.show_opening(&server, &key, cx);
        let (c, requested) = (self.client.clone(), key.clone());
        let (token, local, downloads, rules) = (
            self.account.token.clone(),
            self.settings.languages(),
            self.downloads.clone(),
            self.settings.language_rules.clone(),
        );
        Self::bg(
            cx,
            move || {
                // Loads libmpv and its DLLs here instead of on the UI thread at first play.
                mpv::preload();
                if let Some(d) = &downloads
                    && let Some(file) = d.local(&srv.id, &key)
                    && let Some(it) = d.item(&srv.id, &key)
                {
                    let rule = prefs::language_rule(&srv.id, &it, &rules);
                    return (srv, Ok(it), local, rule, Some(file));
                }
                let it = resolve_playable(&srv, &Ctx::new(c.clone(), Source::Live), &key);
                let rule = it
                    .as_ref()
                    .ok()
                    .and_then(|it| prefs::language_rule(&srv.id, it, &rules));
                let languages = prefs::for_server(&c, &srv, token.as_deref(), &local);
                (srv, it, languages, rule, None)
            },
            move |this, (srv, r, languages, rule, file), cx| match r {
                _ if this.player.play_gen != gen_ => {}
                Ok(it) => {
                    if rule.is_some() {
                        log::info!("language override applies to {}: {rule:?}", it.rating_key);
                    }
                    this.player.languages = languages;
                    this.player.rule = rule;
                    this.player.choices = this.show_tracks.choices(&srv.id, &it);
                    let same = it.rating_key == requested;
                    let version = version.filter(|_| same);
                    if let Err(e) = this.start_item(srv, it, file, version, from_start && same, cx)
                    {
                        this.start_failed(e, cx);
                    }
                }
                Err(e) => {
                    this.advance_failed();
                    this.abort_opening(cx);
                    this.toast(format!("Could not play: {e}"), cx);
                }
            },
        );
    }

    pub fn play_from_start(&mut self, server: String, key: String, cx: &mut Context<Self>) {
        if self.playing()
            && self.player.key == key
            && self.player.server.as_ref().is_some_and(|s| s.id == server)
        {
            self.player.last_seek = None;
            self.seek_to(0.0);
            return self.expand_player(cx);
        }
        self.play_with(server, key, None, true, cx);
    }

    pub fn play_version(
        &mut self,
        server: String,
        key: String,
        version: usize,
        cx: &mut Context<Self>,
    ) {
        self.play_with(server, key, Some(version), false, cx);
    }

    fn start_failed(&mut self, e: String, cx: &mut Context<Self>) {
        self.advance_failed();
        self.abort_opening(cx);
        self.toast(e, cx);
    }

    fn start_item(
        &mut self,
        srv: Server,
        mut it: Item,
        local: Option<Local>,
        version: Option<usize>,
        from_start: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(v) = version.filter(|v| *v < it.media.len() && local.is_none()) {
            it.media.swap(0, v);
        }
        if it.media.first().and_then(|m| m.part.first()).is_none() {
            return Err("This item has no playable media".into());
        }
        if let Some(l) = local {
            let opened = Opened {
                url: l.file.to_string_lossy().into_owned(),
                transcode: None,
                picks: Picks::default(),
                local: Some(l),
            };
            return self.begin_item(srv, it, opened, from_start, cx);
        }
        let media = it.media[0].clone();
        let quality = self
            .settings
            .quality_for(&library_key(&srv.id, &it.library_section_id));
        let picks = prefs::pick_source(
            &media,
            &self.player.languages,
            self.player.rule.as_ref(),
            &self.player.choices,
        );
        let (c, gen_) = (self.client.clone(), self.player.play_gen);
        Self::bg(
            cx,
            move || {
                let (url, transcode) = srv.stream_url(
                    &c,
                    &it.rating_key,
                    &media,
                    quality,
                    false,
                    AUDIO_CODECS,
                    picks,
                );
                let opened = Opened {
                    url,
                    transcode,
                    picks,
                    local: None,
                };
                (srv, it, opened)
            },
            move |this, (srv, it, opened), cx| {
                if this.player.play_gen != gen_ {
                    return this.drop_transcode(srv, opened.transcode, cx);
                }
                if let Err(e) = this.begin_item(srv, it, opened, from_start, cx) {
                    this.start_failed(e, cx);
                }
            },
        );
        Ok(())
    }

    fn begin_item(
        &mut self,
        srv: Server,
        it: Item,
        opened: Opened,
        from_start: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let advancing = self.player.advancing;
        let resume = it.resume_ms().filter(|_| !from_start);
        let (title, parts) = heading(&it);
        let subtitle = join(&parts);
        let media = it.media[0].clone();
        let library = library_key(&srv.id, &it.library_section_id);
        let local = opened.local.is_some();
        let (subs, tracks) = match &opened.local {
            Some(l) => (
                l.subtitles
                    .iter()
                    .map(|(file, st)| (file.to_string_lossy().into_owned(), st.clone()))
                    .collect(),
                StartTracks::auto(),
            ),
            None => remote_tracks(&srv, &media, opened.transcode.as_ref(), opened.picks),
        };
        if self.playing() {
            self.report(PlayState::Stopped, cx);
            self.end_transcode(cx);
        }
        let server_id = srv.id.clone();
        self.player.server = Some(srv);
        self.player.home_refreshed = None;
        self.launch(
            &opened.url,
            &it.rating_key,
            &title,
            &subtitle,
            it.duration.unwrap_or(0) as f64 / 1000.0,
            resume.map(|ms| ms as f64 / 1000.0),
            subs,
            &tracks,
            &library,
            cx,
        )?;
        self.player.local = local;
        self.player.pending_sub = tracks.pending_sub;
        self.adopt_transcode(opened.transcode);
        self.resolve_tracker_media(&it, cx);
        let at = resume.unwrap_or(0) as i64;
        self.watch_share(
            server_id.clone(),
            it.rating_key.clone(),
            Some(it.clone()),
            at,
            advancing,
            cx,
        );
        let link = |key: &str, season: Option<&str>| {
            (!key.is_empty())
                .then(|| Nav::Detail(server_id.clone(), key.to_owned(), season.map(str::to_owned)))
        };
        let (title_link, crumbs): (_, Vec<Crumb>) = match it.kind {
            ItemKind::Episode => {
                let ep = link(&it.rating_key, None);
                let season = link(
                    &it.grandparent_rating_key,
                    Some(&it.parent_rating_key)
                        .filter(|k| !k.is_empty())
                        .map(std::string::String::as_str),
                );
                let parts = [
                    (it.parent_index.map(|s| format!("S{s}")), season),
                    (
                        Some(
                            it.index
                                .map(|e| format!("E{e}"))
                                .into_iter()
                                .chain(Some(it.title.clone()).filter(|t| !t.is_empty()))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        ),
                        ep,
                    ),
                    (it.duration.map(plex::fmt_duration), None),
                ];
                (
                    link(&it.grandparent_rating_key, None),
                    parts
                        .into_iter()
                        .filter_map(|(t, n)| Some((t.filter(|t| !t.is_empty())?.into(), n)))
                        .collect(),
                )
            }
            _ => (
                link(&it.rating_key, None),
                parts.into_iter().map(|s| (s.into(), None)).collect(),
            ),
        };
        if it.kind == ItemKind::Episode {
            self.load_queue(it.grandparent_rating_key.clone(), cx);
            if self.player.local && self.player.queue.is_empty() {
                let prefs = self.settings.card_prefs();
                self.player.queue = crate::ui::downloads::offline_episodes(
                    &self.offline,
                    &server_id,
                    &it.grandparent_rating_key,
                )
                .into_iter()
                .map(|e| queue_card(e, &server_id, &prefs))
                .collect();
            }
        } else {
            self.player.queue.clear();
            self.player.queue_show = Default::default();
        }
        self.show_in_session(&title, &subtitle, it.card_art(false), cx);
        let p = &mut self.player;
        p.title_link = title_link;
        p.crumbs = crumbs;
        p.media = media;
        p.credits = it
            .marker
            .iter()
            .find(|m| m.kind == MarkerKind::Credits)
            .map(|m| m.start_time_offset as f64 / 1000.0);
        p.skips = it
            .marker
            .iter()
            .filter_map(|m| {
                let labels = m.kind.labels()?;
                let mode = self.settings.skip_mode(m.kind);
                let start = m.start_time_offset as f64 / 1000.0;
                let at = self.settings.auto_skip_at(m.kind, start);
                (mode != SkipMode::Off).then(|| Skip {
                    labels,
                    start,
                    end: m.end_time_offset as f64 / 1000.0,
                    auto: mode == SkipMode::Auto,
                    at,
                    notice: auto_skip_notice_at(start, at),
                })
            })
            .collect();
        Ok(())
    }

    fn load_queue(&mut self, show: String, cx: &mut Context<Self>) {
        let Some(srv) = self.player.server.clone() else {
            return;
        };
        let wanted = (srv.id.clone(), show);
        if self.player.queue_show != wanted {
            self.player.queue.clear();
            self.player.queue_show = wanted.clone();
        }
        let c = self.client.clone();
        Self::bg(
            cx,
            move || {
                srv.all_episodes(&Ctx::new(c, Source::Network), &wanted.1)
                    .map(|eps| (wanted, eps))
            },
            |this, r, _| match r {
                Ok((wanted, eps)) if this.player.queue_show == wanted => {
                    let prefs = this.settings.card_prefs();
                    this.player.queue = eps
                        .iter()
                        .map(|e| queue_card(e, &wanted.0, &prefs))
                        .collect();
                    this.sync_session();
                }
                Ok(_) => {}
                Err(e) => log::warn!("could not load episode queue: {e}"),
            },
        );
    }

    pub fn queue_index(&self) -> Option<usize> {
        self.player
            .queue
            .iter()
            .position(|c| c.key.as_ref() == self.player.key)
    }

    pub fn neighbor(&self, step: isize) -> Option<Card> {
        let i = self.queue_index()?.checked_add_signed(step)?;
        self.player.queue.get(i).cloned()
    }

    fn show_in_session(
        &mut self,
        title: &str,
        subtitle: &str,
        poster: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = &mut self.player.session else {
            return;
        };
        s.set_item(title, subtitle);
        self.sync_session();
        let Some(srv) = self.player.server.as_ref().map(|s| s.id.clone()) else {
            return;
        };
        if poster.is_empty() {
            return;
        }
        let local = self.downloads.as_ref().and_then(|d| d.image(&srv, poster));
        let url = self.image_url(&srv, poster, SESSION_POSTER);
        let (c, key) = (self.client.clone(), self.player.key.clone());
        Self::bg(
            cx,
            move || {
                let bytes = match (local, url) {
                    (Some(file), _) => std::fs::read(file).map_err(|e| e.to_string()),
                    (None, Some(url)) => c.fetch(&url),
                    (None, None) => Err("no poster url".into()),
                };
                bytes
                    .inspect_err(|e| log::warn!("media session poster: {e}"))
                    .ok()
                    .and_then(media_session::artwork)
            },
            move |this, art, _| {
                if let Some(art) = art.filter(|_| this.player.key == key)
                    && let Some(s) = &mut this.player.session
                {
                    s.set_artwork(art);
                }
            },
        );
    }

    fn sync_session(&mut self) {
        let state = media_session::State {
            playing: !self.player.paused,
            speed: self.speed(),
            position: self.player.time,
            duration: self.player.duration,
            previous: self.neighbor(-1).is_some(),
            next: self.neighbor(1).is_some(),
        };
        self.player.session_synced = self.player.time;
        if let Some(s) = &mut self.player.session {
            s.set_state(&state);
        }
    }

    fn on_media_command(&mut self, c: media_session::Command, cx: &mut Context<Self>) {
        use media_session::Command::{Next, Pause, Play, Previous, Seek, Stop, Toggle};
        if !self.playing() {
            return;
        }
        match c {
            Play if !self.player.paused => {}
            Pause if self.player.paused => {}
            Play | Pause | Toggle => self.toggle_pause(),
            Stop => self.stop_playback(cx),
            Next => self.play_neighbor(1, cx),
            Previous => self.play_neighbor(-1, cx),
            Seek(t) => self.jump_to(t),
        }
        cx.notify();
    }

    pub fn play_card(&mut self, card: Card, cx: &mut Context<Self>) {
        if card.key.as_ref() == self.player.key {
            return;
        }
        self.report(PlayState::Stopped, cx);
        self.player.switching = true;
        self.player.advancing = true;
        self.play(card.server.to_string(), card.key.to_string(), cx);
    }

    pub(crate) fn cancel_pending_play(&mut self) {
        self.player.play_gen += 1;
        self.advance_failed();
    }

    fn known_item(&self, server: &str, key: &str) -> Option<&Item> {
        let detail = self
            .detail
            .as_ref()
            .filter(|d| *d.server == *server)
            .map(|d| &d.item);
        let on_deck = detail
            .and_then(|it| it.on_deck.as_ref())
            .and_then(|d| d.metadata.as_ref());
        let extras = detail.map_or(&[][..], |it| it.extras());
        let episodes = self
            .episode_items
            .iter()
            .filter(|_| self.detail_id.0 == server);
        detail
            .into_iter()
            .chain(on_deck)
            .chain(extras)
            .chain(episodes)
            .find(|it| it.rating_key == key)
    }

    fn known_card(&self, server: &str, key: &str) -> Option<Card> {
        let hubs = self
            .hubs
            .iter()
            .chain(self.lib_hubs.iter().flatten())
            .flat_map(|h| h.items.iter())
            .chain(self.hub_list.iter().flat_map(|l| l.cards.iter()));
        let library = self.library.iter().flat_map(|l| l.items.iter().flatten());
        let related = self
            .detail
            .iter()
            .flat_map(|d| d.related.iter().flat_map(|(_, cards)| cards.iter()));
        hubs.chain(library)
            .chain(&self.results)
            .chain(&self.player.queue)
            .chain(related)
            .find(|c| *c.key == *key && *c.server == *server)
            .cloned()
    }

    fn show_opening(&mut self, server: &str, key: &str, cx: &mut Context<Self>) {
        self.player.switching = true;
        if self.playing() {
            return self.expand_player(cx);
        }
        let (title, parts, duration) = match self.known_item(server, key) {
            Some(it) => {
                let (title, parts) = heading(it);
                (title, parts, it.duration.unwrap_or(0) as f64 / 1000.0)
            }
            None => self
                .known_card(server, key)
                .map_or_else(Default::default, |c| {
                    let parts = c.subtitle.split(" · ").map(str::to_owned).collect();
                    (c.title.to_string(), parts, 0.0)
                }),
        };
        self.player.opening = true;
        self.player.video_ready = false;
        self.player.title = title.into();
        self.player.crumbs = parts
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(|s| (SharedString::from(s), None))
            .collect();
        self.player.time = 0.0;
        self.player.duration = duration;
        self.page = Page::Player;
        self.wake_controls(cx);
    }

    pub fn abort_opening(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.player.opening) {
            return;
        }
        self.player.play_gen += 1;
        self.player.switching = false;
        if let Some(nav) = self.nav.last().cloned() {
            self.navigate(nav, false, cx);
        }
    }

    fn advance_failed(&mut self) {
        let p = &mut self.player;
        p.up_next_cancelled |= p.advancing;
        p.stop_sent &= !p.advancing;
        p.advancing = false;
        p.switching = false;
    }

    fn up_next_left(&mut self) -> Option<f64> {
        if self.view.seek_drag.is_some() || self.watch_following() {
            return None;
        }
        let p = &mut self.player;
        if p.up_next_cancelled || p.advancing {
            return None;
        }
        let left = self.settings.up_next_in(
            p.time,
            p.duration,
            p.credits,
            p.last_seek,
            &mut p.up_next_anchor,
        )?;
        let next = self.queue_index()? + 1;
        (next < self.player.queue.len()).then_some(left)
    }

    pub fn up_next(&mut self) -> Option<(Card, f64)> {
        let left = self.up_next_left()?;
        Some((self.neighbor(1)?, left))
    }

    pub fn accept_prompt(&mut self, cx: &mut Context<Self>) {
        if self.up_next_left().is_some() {
            self.play_neighbor(1, cx);
        } else {
            self.skip_marker();
        }
    }

    pub fn cancel_prompt(&mut self) {
        if self.up_next_left().is_some() {
            self.player.up_next_cancelled = true;
        } else if let Some((i, Some(_))) = self.active_skip_index() {
            self.player.skips[i].auto = false;
        }
    }

    fn can_auto_skip(&self) -> bool {
        self.view.seek_drag.is_none() && (!self.watch_holds() || self.watch_controls())
    }

    fn auto_skip(&mut self, cx: &mut Context<Self>) {
        if !self.can_auto_skip() {
            return;
        }
        let t = self.player.time;
        let Some(s) = self
            .player
            .skips
            .iter_mut()
            .find(|s| s.auto && auto_skip_due(t, s.at, s.end))
        else {
            return;
        };
        s.auto = false;
        let (end, label) = (s.end, s.labels.skipped);
        self.player.time = end;
        self.seek_to(end);
        self.hint(Icon::FastForward, label, cx);
    }

    pub fn set_shader(&mut self, id: &str, cx: &mut Context<Self>) {
        id.clone_into(&mut self.player.shader);
        self.sync_shader(cx);
    }

    fn sync_shader(&mut self, cx: &mut Context<Self>) {
        let Some(m) = &self.player.mpv else { return };
        let hdr = || {
            shaders::is_hdr(
                &m.get("video-params/primaries").unwrap_or_default(),
                &m.get("video-params/gamma").unwrap_or_default(),
            )
        };
        let preset =
            shaders::find(&self.player.shader).filter(|p| p.id != shaders::NVSCALER || !hdr());
        let id = preset.map_or("", |p| p.id);
        if id == self.player.shader_applied || (!id.is_empty() && id == self.player.shader_failed) {
            return;
        }
        let dir = shaders::dir();
        let files = preset.map_or(&[][..], |p| p.files);
        if let Some(missing) = files.iter().map(|f| dir.join(f)).find(|f| !f.is_file()) {
            self.player.shader_failed = id;
            return self.toast(format!("Shader file missing: {}", missing.display()), cx);
        }
        log::info!("shaders: {}", if id.is_empty() { "off" } else { id });
        m.command(&["change-list", "glsl-shaders", "clr", ""]);
        for f in files {
            m.command(&[
                "change-list",
                "glsl-shaders",
                "append",
                &dir.join(f).to_string_lossy(),
            ]);
        }
        self.player.shader_applied = id;
    }

    pub fn play_neighbor(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(card) = self.neighbor(step) {
            self.play_card(card, cx);
        }
    }

    fn adopt_transcode(&mut self, t: Option<Transcode>) {
        let p = &mut self.player;
        p.transcode_audio = t.as_ref().and_then(|t| t.audio);
        p.burned_sub = t.as_ref().and_then(|t| t.burn);
        p.transcode = t.map(|t| t.session);
    }

    fn current_picks(&self) -> Picks {
        if self.player.tracks_picked {
            Picks {
                audio: self.source_audio(),
                subtitle: self.source_sub(),
            }
        } else {
            prefs::pick_source(
                &self.player.media,
                &self.player.languages,
                self.player.rule.as_ref(),
                &self.player.choices,
            )
        }
    }

    fn subtitle_url(&self, subtitle: usize) -> Option<String> {
        let srv = self.player.server.as_ref()?;
        let s = self.player.media.subtitle_streams().nth(subtitle)?;
        let (key, _) = s.subtitle_file(self.player.transcode.is_some())?;
        Some(srv.media_url(key))
    }

    fn source_sub(&self) -> Option<usize> {
        self.source_sub_in(&self.mpv_tracks())
    }

    fn source_sub_in(&self, tracks: &[MpvTrack]) -> Option<usize> {
        if self.player.burned_sub.is_some() {
            return self.player.burned_sub;
        }
        let count = self.player.media.subtitle_streams().count();
        let by_url = |url: &str| (0..count).find(|&i| self.subtitle_url(i).as_deref() == Some(url));
        if let Some(url) = &self.player.pending_sub {
            return by_url(url);
        }
        let subs: Vec<&MpvTrack> = tracks
            .iter()
            .filter(|t| t.kind == MpvTrackType::Sub)
            .collect();
        let selected = subs.iter().find(|t| t.selected)?;
        if selected.external {
            return by_url(selected.external_filename.as_deref()?);
        }
        let embedded = subs
            .iter()
            .filter(|t| !t.external)
            .position(|t| t.selected)?;
        self.player
            .media
            .subtitle_streams()
            .enumerate()
            .filter(|(_, s)| s.key.is_empty())
            .nth(embedded)
            .map(|(i, _)| i)
    }

    fn sub_track_for(&self, subtitle: usize) -> Option<i64> {
        let tracks = self.mpv_tracks();
        let mut subs = tracks.iter().filter(|t| t.kind == MpvTrackType::Sub);
        match self.subtitle_url(subtitle) {
            Some(url) => subs.find(|t| t.external_filename.as_deref() == Some(url.as_str())),
            None if self.player.transcode.is_none() => subs
                .filter(|t| !t.external)
                .nth(embedded_track_id(&self.player.media, subtitle) - 1),
            None => None,
        }
        .map(|t| t.id)
    }

    fn source_audio(&self) -> Option<usize> {
        match (&self.player.transcode, self.player.transcode_audio) {
            (_, Some(i)) => Some(i),
            (Some(_), None) => None,
            (None, None) => self
                .mpv_tracks()
                .iter()
                .filter(|t| t.kind == MpvTrackType::Audio && !t.external)
                .position(|t| t.selected),
        }
    }

    fn drop_transcode(&self, srv: Server, t: Option<Transcode>, cx: &mut Context<Self>) {
        if let Some(t) = t {
            let c = self.client.clone();
            Self::detach(cx, move || srv.stop_transcode(&c, &t.session));
        }
    }

    fn end_transcode(&mut self, cx: &mut Context<Self>) {
        if let (Some(session), Some(srv)) =
            (self.player.transcode.take(), self.player.server.clone())
        {
            let c = self.client.clone();
            Self::detach(cx, move || srv.stop_transcode(&c, &session));
        }
    }

    pub fn set_quality(&mut self, kbps: u32, cx: &mut Context<Self>) {
        self.settings.set_quality_for(&self.player.library, kbps);
        self.save_settings_soon(cx);
        self.apply_quality(kbps, cx);
    }

    pub fn set_default_quality(&mut self, kbps: u32, cx: &mut Context<Self>) {
        self.settings.quality = kbps;
        self.save_settings_soon(cx);
        if self.settings.quality_for(&self.player.library) == kbps {
            self.apply_quality(kbps, cx);
        }
    }

    fn apply_quality(&mut self, kbps: u32, cx: &mut Context<Self>) {
        if kbps == self.player.quality {
            return;
        }
        self.player.quality = kbps;
        self.reload_stream(self.current_picks(), cx);
    }

    fn reload_stream(&mut self, picks: Picks, cx: &mut Context<Self>) -> bool {
        let Some(srv) =
            self.player.server.clone().filter(|_| {
                self.playing() && !self.player.local && !self.player.media.part.is_empty()
            })
        else {
            return false;
        };
        let old = self.player.transcode.take();
        let (c, key, media) = (
            self.client.clone(),
            self.player.key.clone(),
            self.player.media.clone(),
        );
        let p = &mut self.player;
        let (t, d) = ((p.time * 1000.0) as u64, (p.duration * 1000.0) as u64);
        let quality = p.quality;
        p.buffering = true;
        p.cached = 0.0;
        p.pending_sub = None;
        p.reloads += 1;
        let reload = p.reloads;
        let released = old.map(|old| {
            let (srv, c, key) = (srv.clone(), c.clone(), key.clone());
            p.reports
                .queue(move || srv.release_transcode(&c, &key, t, d, &old))
        });
        if released.is_some() {
            p.video_ready = false;
            p.session_released = true;
            p.reported = None;
            self.mpv(|m| m.command(&["stop"]));
        }
        self.report_change(cx);
        Self::bg(
            cx,
            move || {
                if let Some(released) = released {
                    let _ = released.recv();
                }
                let (url, transcode) =
                    srv.stream_url(&c, &key, &media, quality, false, AUDIO_CODECS, picks);
                (srv, media, url, transcode)
            },
            move |this, (srv, media, url, transcode), cx| {
                if this.player.reloads != reload {
                    return this.drop_transcode(srv, transcode, cx);
                }
                let (subs, tracks) = remote_tracks(&srv, &media, transcode.as_ref(), picks);
                this.adopt_transcode(transcode);
                let p = &mut this.player;
                p.session_released = false;
                p.external_subs = subs;
                p.pending_sub = tracks.pending_sub;
                let at = p.time.to_string();
                this.mpv(|m| {
                    m.set("start", &at);
                    m.set("aid", &tracks.aid);
                    m.set("sid", &tracks.sid);
                    m.command(&["loadfile", &url, "replace"]);
                });
            },
        );
        cx.notify();
        true
    }

    pub fn set_scale(&mut self, scale: Scale, cx: &mut Context<Self>) {
        self.settings.scale = scale;
        self.save_settings_soon(cx);
        if let Some(m) = &self.player.mpv {
            for (k, v) in scale.mpv() {
                m.set(k, v);
            }
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        if self.watch_holds() {
            return self.watch_call(|wt| wt.set_rate(speed));
        }
        self.player.speed = speed;
        self.mpv(|m| m.set("speed", &speed.to_string()));
    }

    pub fn speed(&self) -> f64 {
        match &self.watch.state.room {
            Some(room) if self.watch_holds() => room.rate,
            _ => self.player.speed,
        }
    }

    pub fn start_boost(&mut self) {
        if self.view.boost.is_none() && !self.watch_holds() {
            self.view.boost = Some(self.player.speed);
            self.set_speed(2.0);
        }
    }

    pub fn end_boost(&mut self) -> bool {
        let Some(prev) = self.view.boost.take() else {
            return false;
        };
        self.set_speed(prev);
        true
    }

    pub fn nudge_delay(&mut self, audio: bool, step: Step) {
        let p = &mut self.player;
        let v = if audio {
            &mut p.audio_delay
        } else {
            &mut p.sub_delay
        };
        *v = match step {
            Step::Reset => 0.0,
            Step::Down => (*v - 50.0).max(-10_000.0),
            Step::Up => (*v + 50.0).min(10_000.0),
        };
        let secs = (*v / 1000.0).to_string();
        self.mpv(|m| m.set(if audio { "audio-delay" } else { "sub-delay" }, &secs));
    }

    fn audio_device(&self) -> &str {
        if self.settings.audio_device.is_empty() {
            "auto"
        } else {
            &self.settings.audio_device
        }
    }

    pub fn set_audio_device(&mut self, name: &str, cx: &mut Context<Self>) {
        self.settings.audio_device = if name == "auto" {
            String::new()
        } else {
            name.to_owned()
        };
        self.save_settings_soon(cx);
        if let Some(m) = &self.player.mpv {
            m.set("audio-device", name);
        }
    }

    fn active_skip_index(&self) -> Option<(usize, Option<f64>)> {
        let t = self.player.time;
        let skipping = self.can_auto_skip();
        let mut skips = self.player.skips.iter().enumerate();
        skips.find_map(|(i, s)| match s.auto {
            false => skip_button_shown(t, s.start, s.end).then_some((i, None)),
            true => (skipping && auto_skip_notice_shown(t, s.notice, s.at, s.end))
                .then_some((i, Some(s.at - t))),
        })
    }

    pub fn active_skip(&self) -> Option<(&Skip, Option<f64>)> {
        self.active_skip_index()
            .map(|(i, left)| (&self.player.skips[i], left))
    }

    pub fn skip_marker(&mut self) {
        let Some((i, _)) = self.active_skip_index() else {
            return;
        };
        let s = &mut self.player.skips[i];
        s.auto = false;
        let end = s.end;
        self.player.time = end;
        self.seek_to(end);
    }

    pub fn open_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        match panel {
            Panel::Info => self.player.info = self.file_info(),
            Panel::Queue => {
                if let Some(i) = self.queue_index() {
                    self.player
                        .queue_scroll
                        .scroll_to_item(i, ScrollStrategy::Top);
                }
            }
            Panel::Output => {
                #[derive(Deserialize)]
                struct Device {
                    name: String,
                    description: String,
                }
                let list: Vec<Device> = self
                    .player
                    .mpv
                    .as_ref()
                    .and_then(|m| m.get("audio-device-list"))
                    .and_then(|j| {
                        serde_json::from_str(&j)
                            .inspect_err(|e| log::warn!("mpv audio-device-list: {e}"))
                            .ok()
                    })
                    .unwrap_or_default();
                let current = self.audio_device();
                self.player.devices = list
                    .into_iter()
                    .map(|d| Choice {
                        selected: d.name == current,
                        id: d.name.into(),
                        label: d.description.into(),
                        sub: "".into(),
                    })
                    .collect();
            }
            Panel::Tracks
            | Panel::SubtitleSearch
            | Panel::Settings
            | Panel::Quality
            | Panel::Speed
            | Panel::Shader => {}
        }
        self.player.panel = Some(panel);
        self.wake_controls(cx);
        cx.notify();
    }

    fn refresh_info(&mut self) -> bool {
        let open = self.player.panel == Some(Panel::Info);
        if open {
            self.player.info = self.file_info();
        }
        open
    }

    fn file_info(&self) -> Vec<(SharedString, SharedString)> {
        let Some(m) = &self.player.mpv else {
            return Vec::new();
        };
        let get = |k: &str| m.get(k).unwrap_or_default();
        let media = &self.player.media;
        let file = media
            .part
            .first()
            .and_then(|p| p.file.rsplit(['/', '\\']).next())
            .unwrap_or_default()
            .to_owned();
        let mode = match (&self.player.transcode, Quality::find(self.player.quality)) {
            _ if self.player.local => "Downloaded".into(),
            (Some(_), Some(_)) => format!(
                "Transcode · {}",
                plex::quality_label(self.player.quality, None)
            ),
            _ => "Direct play".into(),
        };
        let fps = get("container-fps")
            .parse::<f64>()
            .map_or_default(|f| format!("{f:.3} fps").replace(".000", ""));
        let kbps = |k: &str| {
            get(k)
                .parse::<f64>()
                .ok()
                .filter(|b| *b > 0.0)
                .map_or_default(|b| plex::fmt_bitrate((b / 1000.0) as u64))
        };
        let size = match (get("video-params/w"), get("video-params/h")) {
            (w, h) if !w.is_empty() && !h.is_empty() => format!("{w}×{h}"),
            _ => String::new(),
        };
        let hw = get("hwdec-current");
        let audio_lang = get("current-tracks/audio/lang");
        let range = match (
            get("video-params/colormatrix").as_str(),
            get("video-params/gamma").as_str(),
        ) {
            (_, "") => "",
            ("dolbyvision", _) => "Dolby Vision",
            (_, "pq") => "HDR10",
            (_, "hlg") => "HLG",
            _ => "SDR",
        };
        let rate = get("audio-params/samplerate")
            .parse::<f64>()
            .map_or_default(|r| format!("{} kHz", r / 1000.0));
        let subtitles = if get("sid") == "no" {
            if media.subtitle_streams().next().is_some() {
                "Off".into()
            } else {
                String::new()
            }
        } else {
            let title = get("current-tracks/sub/title");
            let lang = get("current-tracks/sub/lang");
            let lang = language_label(&lang).map_or(lang, str::to_owned);
            join(&[
                if title == lang { String::new() } else { lang },
                title,
                codec_name(&get("current-tracks/sub/codec")),
                if get("current-tracks/sub/forced") == "yes" {
                    "Forced".into()
                } else {
                    String::new()
                },
            ])
        };
        let rows = [
            ("Playback", mode),
            ("File", file),
            (
                "Container",
                join(&[
                    get("file-format").to_uppercase(),
                    get("file-size")
                        .parse()
                        .map_or_default(crate::ui::downloads::fmt_size),
                    media.bitrate.map_or_default(plex::fmt_bitrate),
                ]),
            ),
            (
                "Video",
                join(&[
                    codec_name(&get("video-format")),
                    get("current-tracks/video/codec-profile"),
                    size,
                    fps,
                    kbps("video-bitrate"),
                ]),
            ),
            (
                "Color",
                join(&[
                    range.into(),
                    get("video-params/primaries"),
                    first(&[
                        &get("video-params/hw-pixelformat"),
                        &get("video-params/pixelformat"),
                    ])
                    .to_owned(),
                ]),
            ),
            (
                "Decoder",
                if hw.is_empty() || hw == "no" {
                    "Software".into()
                } else {
                    format!("Hardware ({hw})")
                },
            ),
            (
                "Audio",
                join(&[
                    language_label(&audio_lang).map_or(audio_lang, str::to_owned),
                    codec_name(&get("audio-codec-name")),
                    get("current-tracks/audio/codec-profile"),
                    get("audio-params/hr-channels"),
                    rate,
                    kbps("audio-bitrate"),
                ]),
            ),
            ("Output", get("current-ao")),
            ("Subtitles", subtitles),
        ];
        rows.into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (k.into(), v.into()))
            .collect()
    }

    pub fn play_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let tracks = StartTracks::auto();
        if let Err(e) = self.launch(url, "", url, "", 0.0, None, Vec::new(), &tracks, "", cx) {
            self.toast(e, cx);
        }
    }

    #[expect(clippy::too_many_arguments)]
    fn launch(
        &mut self,
        url: &str,
        key: &str,
        title: &str,
        subtitle: &str,
        duration: f64,
        start_at: Option<f64>,
        subs: ExternalSubs,
        tracks: &StartTracks,
        library: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        log::info!(
            "launch '{title}' key={key} start={start_at:?} subs={} aid={} sid={}",
            subs.len(),
            tracks.aid,
            tracks.sid
        );
        self.ensure_player(cx)?;
        let p = &mut self.player;
        p.active = true;
        p.opening = false;
        p.switching = false;
        key.clone_into(&mut p.key);
        p.duration = duration;
        p.time = start_at.unwrap_or(0.0);
        p.paused = false;
        p.cached = 0.0;
        p.audio_delay = 0.0;
        p.sub_delay = 0.0;
        p.tracks_picked = false;
        p.media = Media::default();
        p.skips.clear();
        p.credits = None;
        p.last_seek = None;
        p.up_next_cancelled = false;
        p.up_next_anchor = None;
        p.advancing = false;
        p.shader = self.settings.shader_for(library).to_owned();
        p.quality = self.settings.quality_for(library);
        library.clone_into(&mut p.library);
        p.local = false;
        p.transcode_audio = None;
        p.burned_sub = None;
        p.pending_sub = None;
        p.last_report = None;
        p.reported = None;
        p.session_released = false;
        p.stop_sent = false;
        p.reloads += 1;
        p.tracker = None;
        p.external_subs = subs;
        p.title = title.to_owned().into();
        p.title_link = None;
        p.crumbs = (!subtitle.is_empty())
            .then(|| (subtitle.to_owned().into(), None))
            .into_iter()
            .collect();
        p.buffering = true;
        p.video_ready = false;
        p.audio_tracks.clear();
        p.sub_tracks.clear();
        p.mini = false;
        p.panel = None;
        let mpv = p.mpv.as_ref().unwrap();
        mpv.set("audio-delay", "0");
        mpv.set("sub-delay", "0");
        mpv.set("start", &start_at.map_or("none".into(), |t| t.to_string()));
        mpv.set("force-media-title", title);
        mpv.set("alang", &prefs::language_codes(&p.languages.audio));
        mpv.set("slang", &prefs::language_codes(&p.languages.subtitles));
        mpv.set("aid", &tracks.aid);
        mpv.set("sid", &tracks.sid);
        mpv.set("pause", "no");
        mpv.command(&["loadfile", url, "replace"]);
        let host = p.host.as_ref().unwrap();
        host.set_region(None);
        host.set_visible(true);
        self.page = Page::Player;
        self.trim_images(true, cx);
        self.sync_shader(cx);
        self.wake_controls(cx);
        self.player.report_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(wait) = this.update(cx, |this, cx| {
                    let due = this
                        .player
                        .last_report
                        .map_or(Duration::ZERO, |r| REPORT_EVERY.saturating_sub(r.elapsed()));
                    if due.is_zero() {
                        this.report(this.play_state(), cx);
                        REPORT_EVERY
                    } else {
                        due
                    }
                }) else {
                    break;
                };
                cx.background_executor().timer(wait).await;
            }
        }));
        Ok(())
    }

    pub fn wake_controls(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.player;
        p.controls_until = Some(Instant::now() + CONTROLS_FOR);
        if p.controls && p.hide_task.is_some() {
            return;
        }
        p.controls = true;
        p.hide_task = Some(cx.spawn(async move |this, cx| {
            let mut wait = CONTROLS_FOR;
            loop {
                cx.background_executor().timer(wait).await;
                match this.update(cx, super::app::Plaivo::hide_controls) {
                    Ok(Some(left)) => wait = left,
                    _ => break,
                }
            }
        }));
        cx.notify();
    }

    fn hide_controls(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let p = &self.player;
        let left = p.controls_until.map_or(Duration::ZERO, |t| {
            t.saturating_duration_since(Instant::now())
        });
        if !left.is_zero() {
            return Some(left);
        }
        if p.paused
            || p.panel.is_some()
            || self.view.seek_drag.is_some()
            || self.view.volume_drag
            || self.notice_open()
        {
            return Some(CONTROLS_FOR);
        }
        self.player.controls = false;
        cx.notify();
        None
    }

    pub fn controls_shown(&self) -> bool {
        let p = &self.player;
        self.page == Page::Player && (p.controls || p.paused || p.panel.is_some())
    }

    fn show_cursor(&mut self) {
        if std::mem::take(&mut self.view.cursor_hidden)
            && let Some(host) = &self.player.host
        {
            host.set_cursor_hidden(false);
        }
    }

    fn shrink_player(&mut self, cx: &mut Context<Self>) {
        self.trim_images(false, cx);
        self.show_cursor();
        self.player.mini = true;
        self.player.panel = None;
        let (x, bottom, w, h) = theme::MINI_HOLE;
        if let Some(host) = &self.player.host {
            host.set_region(Some(Region { x, bottom, w, h }));
        }
        if self.home_stale() {
            self.player.home_refreshed = Some(Instant::now());
            self.load_home(cx);
        }
    }

    fn home_stale(&self) -> bool {
        self.player
            .home_refreshed
            .is_none_or(|t| t.elapsed() >= HOME_REFRESH)
    }

    pub fn minimize_player(&mut self, cx: &mut Context<Self>) {
        if !self.playing() {
            return self.abort_opening(cx);
        }
        self.shrink_player(cx);
        if let Some(nav) = self.nav.last().cloned() {
            self.navigate(nav, false, cx);
        }
    }

    pub fn open_from_player(&mut self, nav: Nav, cx: &mut Context<Self>) {
        if self.playing() && !self.player.mini {
            self.shrink_player(cx);
        }
        self.navigate(nav, true, cx);
    }

    pub fn expand_player(&mut self, cx: &mut Context<Self>) {
        if !self.playing() {
            return;
        }
        self.player.mini = false;
        self.page = Page::Player;
        self.trim_images(true, cx);
        if let Some(host) = &self.player.host {
            host.set_region(None);
        }
        self.wake_controls(cx);
        cx.notify();
    }

    pub fn playing(&self) -> bool {
        self.player.active
    }

    fn play_state(&self) -> PlayState {
        if self.player.paused {
            PlayState::Paused
        } else if self.player.buffering {
            PlayState::Buffering
        } else {
            PlayState::Playing
        }
    }

    fn report_change(&mut self, cx: &mut Context<Self>) {
        let state = self.play_state();
        if self.player.reported != Some(state) {
            self.report(state, cx);
        }
    }

    fn report(&mut self, state: PlayState, cx: &mut Context<Self>) -> bool {
        let refresh = state == PlayState::Stopped || (self.player.mini && self.home_stale());
        let Some(job) = self.report_job(state, true) else {
            return false;
        };
        let (tx, sent) = futures::channel::oneshot::channel();
        self.player.reports.queue(move || {
            let _ = tx.send(job());
        });
        if refresh {
            self.player.home_refreshed = Some(Instant::now());
        }
        let stopped = state == PlayState::Stopped;
        let play_gen = self.player.play_gen;
        cx.spawn(async move |this, cx| {
            let terminated = sent.await.ok().flatten();
            this.update(cx, |this, cx| {
                if let Some(msg) = terminated.filter(|_| this.player.play_gen == play_gen) {
                    this.stop_playback(cx);
                    this.notify("Playback stopped", msg, cx);
                } else if refresh {
                    this.load_home(cx);
                    if stopped {
                        this.reload_detail(cx);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        refresh
    }

    // Quit can't wait on a dead server: local files skip the network, streams get a short grace period.
    pub fn report_stopped_blocking(&mut self) {
        let Some(job) = self.report_job(PlayState::Stopped, !self.player.local) else {
            return;
        };
        let _ = self
            .player
            .reports
            .queue(job)
            .recv_timeout(QUIT_REPORT_WAIT);
    }

    fn report_job(
        &mut self,
        state: PlayState,
        network: bool,
    ) -> Option<impl FnOnce() -> Option<String> + Send + 'static> {
        let srv = self.player.server.clone()?;
        if !self.playing()
            || self.player.key.is_empty()
            || self.player.stop_sent
            || (self.player.session_released && state != PlayState::Stopped)
        {
            return None;
        }
        let c = self.client.clone();
        let p = &mut self.player;
        p.last_report = Some(Instant::now());
        p.reported = Some(state);
        p.stop_sent = state == PlayState::Stopped;
        let offline = self.downloads.clone().filter(|_| p.local);
        let (key, t, d, session) = (
            p.key.clone(),
            (p.time * 1000.0) as u64,
            (p.duration * 1000.0) as u64,
            p.transcode.clone(),
        );
        if let Some(m) = &p.tracker {
            self.services.trackers.on_progress(m, state, t, d);
        }
        Some(move || {
            let timeline = if network {
                srv.timeline(&c, &key, state, t, d, session.as_deref())
            } else {
                Timeline::Unsent
            };
            if let Some(downloads) = offline {
                downloads.record_progress(&srv.id, &key, state, t, d, timeline.is_sent());
            }
            timeline.into_termination()
        })
    }

    fn on_mpv(&mut self, e: mpv::Event, cx: &mut Context<Self>) {
        let notify = match e {
            mpv::Event::Time(t) => {
                let shown = |this: &mut Self| {
                    (
                        this.controls_shown().then_some(this.player.time as u64),
                        this.active_skip()
                            .map(|(_, left)| left.map(|l| l.ceil() as u64)),
                        this.up_next_left().map(|left| left.max(0.).ceil() as u64),
                    )
                };
                let before = shown(self);
                let second = self.player.time as u64;
                let played = played_on(self.player.time, t);
                self.player.time = t;
                if self.player.mini && t as u64 != second {
                    cx.emit(crate::ui::shell::MiniTick);
                }
                self.watch_feed(false);
                if (t - self.player.session_synced).abs() >= SESSION_SYNC_SECS {
                    self.sync_session();
                }
                if played {
                    self.auto_skip(cx);
                    if self.up_next_left().is_some_and(|left| left <= 0.0) {
                        self.play_neighbor(1, cx);
                    }
                }
                let ends = self.refresh_ends() && self.controls_shown();
                ends || shown(self) != before
            }
            mpv::Event::Duration(d) => {
                self.player.duration = d;
                self.refresh_ends();
                self.watch_feed(true);
                self.sync_session();
                true
            }
            mpv::Event::Cached(t) => {
                self.player.cached = t;
                // A refill after a seek sends dozens of these a second; coalesce them into one render.
                if self.controls_shown() && !std::mem::replace(&mut self.player.cache_render, true)
                {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(CACHE_RENDER).await;
                        this.update(cx, |this, cx| {
                            this.player.cache_render = false;
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                }
                false
            }
            mpv::Event::Pause(p) => {
                self.player.paused = p;
                self.report_change(cx);
                self.watch_feed(true);
                self.sync_session();
                if !p {
                    self.wake_controls(cx);
                }
                true
            }
            mpv::Event::Buffering(b) => {
                self.player.buffering = b;
                self.report_change(cx);
                self.watch_feed(true);
                true
            }
            mpv::Event::Volume(v) => {
                self.player.volume = v;
                self.remember_volume(cx);
                true
            }
            mpv::Event::Mute(m) => {
                self.player.muted = m;
                self.remember_volume(cx);
                true
            }
            mpv::Event::Loaded => {
                let p = &mut self.player;
                p.buffering = false;
                p.sub_batch += 1;
                p.subs_pending = p.external_subs.len();
                if let Some(mpv) = &p.mpv {
                    for (url, st) in &p.external_subs {
                        mpv.command_with_reply(
                            &["sub-add", url, "auto", &st.display_title, &st.language_code],
                            p.sub_batch,
                        );
                    }
                }
                if p.local && p.subs_pending > 0 {
                    self.auto_tracks();
                }
                if self.player.subs_pending == 0 {
                    self.subs_ready();
                }
                self.report_change(cx);
                true
            }
            mpv::Event::CommandDone(batch) => {
                let p = &mut self.player;
                if batch == p.sub_batch && p.subs_pending > 0 {
                    p.subs_pending -= 1;
                    if p.subs_pending == 0 {
                        self.subs_ready();
                    }
                }
                false
            }
            mpv::Event::Tracks => {
                self.refresh_tracks();
                true
            }
            mpv::Event::Info => self.refresh_info(),
            mpv::Event::Started => {
                self.refresh_info();
                self.player.video_ready = true;
                self.sync_shader(cx);
                self.watch_feed(true);
                self.sync_session();
                true
            }
            mpv::Event::Ended { eof, error } => {
                log::info!("playback ended eof={eof} error={error:?}");
                self.player.video_ready = false;
                if self.playing() && !self.player.advancing && (eof || error.is_some()) {
                    match self.neighbor(1).filter(|_| {
                        eof && self.settings.autoplay_next
                            && !self.player.up_next_cancelled
                            && !self.watch_following()
                    }) {
                        Some(next) => self.play_card(next, cx),
                        None => self.stop_playback(cx),
                    }
                    if let Some(e) = error {
                        self.notify("Playback stopped", format!("Playback error: {e}"), cx);
                    }
                }
                true
            }
        };
        if notify {
            cx.notify();
        }
    }

    fn mpv_tracks(&self) -> Vec<MpvTrack> {
        self.player
            .mpv
            .as_ref()
            .and_then(|m| m.get("track-list"))
            .and_then(|j| {
                serde_json::from_str(&j)
                    .inspect_err(|e| log::warn!("mpv track-list: {e}"))
                    .ok()
            })
            .unwrap_or_default()
    }

    fn refresh_tracks(&mut self) {
        if self.player.mpv.is_none() {
            return;
        }
        let tracks = self.mpv_tracks();
        let describe = |t: &MpvTrack| {
            let language = t.lang.as_deref().map(|l| language_label(l).unwrap_or(l));
            Choice {
                id: t.id.to_string().into(),
                label: language
                    .or(t.title.as_deref())
                    .map_or_else(|| format!("Track {}", t.id), str::to_owned)
                    .into(),
                sub: join(&[
                    t.title
                        .as_deref()
                        .filter(|t| language.is_some_and(|l| l != *t))
                        .unwrap_or_default()
                        .to_owned(),
                    codec_name(t.codec.as_deref().unwrap_or_default()),
                    t.channels
                        .and_then(|n| u32::try_from(n).ok())
                        .map_or_default(plex::channel_layout),
                    if t.forced {
                        "Forced".into()
                    } else {
                        String::new()
                    },
                    if t.external {
                        external_label(
                            loaded_stream(&self.player.external_subs, t).and_then(|st| st.score),
                        )
                    } else {
                        String::new()
                    },
                ])
                .into(),
                selected: t.selected,
            }
        };
        self.player.audio_tracks = match self.player.transcode_audio {
            Some(playing) => self
                .player
                .media
                .audio_streams()
                .enumerate()
                .map(|(i, s)| Choice {
                    id: i.to_string().into(),
                    label: s.track_label(i).into(),
                    sub: "".into(),
                    selected: i == playing,
                })
                .collect(),
            None => tracks
                .iter()
                .filter(|t| t.kind == MpvTrackType::Audio)
                .map(describe)
                .collect(),
        };
        let subs: Vec<Choice> = if self.player.transcode.is_some() {
            let current = self.source_sub_in(&tracks);
            self.player
                .media
                .subtitle_streams()
                .enumerate()
                .map(|(i, s)| Choice {
                    id: i.to_string().into(),
                    label: if s.score.is_some() {
                        s.display_title.clone()
                    } else {
                        s.track_label(i)
                    }
                    .into(),
                    sub: if s.subtitle_file(true).is_none() {
                        "Burned in".into()
                    } else if s.score.is_some() {
                        external_label(s.score).into()
                    } else {
                        "".into()
                    },
                    selected: current == Some(i),
                })
                .collect()
        } else {
            tracks
                .iter()
                .filter(|t| t.kind == MpvTrackType::Sub)
                .map(describe)
                .collect()
        };
        let off = Choice {
            id: "no".into(),
            label: "Off".into(),
            sub: "".into(),
            selected: !subs.iter().any(|s| s.selected),
        };
        self.player.sub_tracks = std::iter::once(off).chain(subs).collect();
    }

    fn subs_ready(&mut self) {
        if self.player.local {
            return self.auto_tracks();
        }
        let Some(url) = self.player.pending_sub.take() else {
            return;
        };
        let id = self
            .mpv_tracks()
            .iter()
            .find(|t| t.external_filename.as_deref() == Some(url.as_str()))
            .map(|t| t.id);
        if let Some(id) = id {
            self.mpv(|m| m.set("sid", &id.to_string()));
        }
    }

    pub fn stop_playback(&mut self, cx: &mut Context<Self>) {
        if !self.playing() {
            return self.abort_opening(cx);
        }
        log::info!(
            "stop playback at {:.1}s / {:.1}s",
            self.player.time,
            self.player.duration
        );
        self.trim_images(false, cx);
        self.show_cursor();
        let refreshing = self.report(PlayState::Stopped, cx);
        self.end_transcode(cx);
        let p = &mut self.player;
        p.active = false;
        p.play_gen += 1;
        p.reloads += 1;
        p.switching = false;
        p.advancing = false;
        p.key.clear();
        p.server = None;
        p.mini = false;
        p.panel = None;
        p.hide_task = None;
        p.report_task = None;
        p.queue.clear();
        p.queue_show = Default::default();
        if let Some(mpv) = &p.mpv {
            mpv.command(&["stop"]);
        }
        if let Some(s) = &mut p.session {
            s.clear();
        }
        if let Some(h) = &p.host {
            h.set_visible(false);
        }
        self.watch_feed(true);
        match self.nav.last().cloned() {
            Some(Nav::Home) => {
                self.navigate(Nav::Home, false, cx);
                if !refreshing {
                    self.load_home(cx);
                }
            }
            Some(nav) => self.navigate(nav, false, cx),
            None => {}
        }
    }

    pub fn mpv(&self, f: impl FnOnce(&mpv::Mpv)) {
        if self.playing()
            && let Some(m) = &self.player.mpv
        {
            f(m);
        }
    }

    pub fn seek_to(&self, t: f64) {
        if self.watch_holds() {
            return self.watch_call(|wt| wt.seek((t.max(0.0) * 1000.0) as i64));
        }
        self.mpv(|m| m.command(&["seek", &t.to_string(), "absolute"]));
    }

    pub fn preview_seek(&self, t: f64) {
        if !self.watch_holds() {
            self.mpv(|m| m.command(&["seek", &t.to_string(), "absolute+keyframes"]));
        }
    }

    pub fn jump_to(&mut self, t: f64) {
        self.user_seeked(t);
        self.seek_to(t);
    }

    fn user_seeked(&mut self, t: f64) {
        self.player.last_seek = Some(t);
        for s in &mut self.player.skips {
            if seek_cancels_auto_skip(t, s.start, s.end, s.at) {
                s.auto = false;
            }
        }
    }

    pub fn seek_by(&mut self, d: f64) {
        self.user_seeked(self.player.time + d);
        if self.watch_holds() {
            return self.seek_to(self.player.time + d);
        }
        self.mpv(|m| m.command(&["seek", &d.to_string(), "relative"]));
    }

    pub fn toggle_pause(&mut self) {
        if self.watch_holds() {
            if self.player.paused {
                return self.watch_resume();
            }
            return self.watch_call(plaivo_core::watch_together::WatchTogether::pause);
        }
        self.mpv(|m| m.command(&["cycle", "pause"]));
    }

    pub fn set_volume(&mut self, v: f64) {
        let v = v.clamp(0.0, 100.0).round();
        if v == self.player.volume.round() && !self.player.muted {
            return;
        }
        let unmute = self.player.muted;
        self.player.volume = v;
        self.player.muted = false;
        self.mpv(|m| {
            if unmute {
                m.set("mute", "no");
            }
            m.set("volume", &v.to_string());
        });
    }

    fn remember_volume(&mut self, cx: &mut Context<Self>) {
        let volume = self.player.volume.round() as u32;
        let muted = self.player.muted;
        if (self.settings.volume, self.settings.muted) != (volume, muted) {
            self.settings.volume = volume;
            self.settings.muted = muted;
            self.save_settings_soon(cx);
        }
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.mpv(|m| m.command(&["cycle", "mute"]));
        self.player.muted.toggle();
        self.hint_volume(cx);
    }

    pub fn hint(&mut self, icon: Icon, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.hint_for(icon, text, HINT_FOR, cx);
    }

    pub fn hint_for(
        &mut self,
        icon: Icon,
        text: impl Into<SharedString>,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        self.player.hint = Some((icon, text.into()));
        self.player.hint_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |this, cx| {
                this.player.hint = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub fn hint_volume(&mut self, cx: &mut Context<Self>) {
        let p = &self.player;
        let icon = if p.muted || p.volume == 0.0 {
            Icon::VolumeOff
        } else {
            Icon::Volume
        };
        let text = if p.muted {
            "Muted".to_owned()
        } else {
            format!("{}%", p.volume.round())
        };
        self.hint(icon, text, cx);
    }

    pub fn tick_clock(&mut self, cx: &mut Context<Self>) {
        if self.player.clock_task.is_some() {
            return;
        }
        let into_minute = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64 % 60_000);
        self.player.clock_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(60_000 - into_minute))
                .await;
            this.update(cx, |this, cx| {
                this.player.clock_task = None;
                this.refresh_ends();
                cx.notify();
            })
            .ok();
        }));
    }

    fn refresh_ends(&mut self) -> bool {
        let p = &self.player;
        if p.duration <= 0. {
            return self.player.ends.take().is_some();
        }
        let left = (p.duration - p.time).max(0.) / self.speed().max(0.1);
        let Some(at) = Duration::try_from_secs_f64(left)
            .ok()
            .and_then(|d| SystemTime::now().checked_add(d))
        else {
            return self.player.ends.take().is_some();
        };
        let held = p.ends.as_ref().is_some_and(|(e, _)| {
            e.duration_since(at).unwrap_or_else(|err| err.duration()) < ENDS_DRIFT
        });
        if held {
            return false;
        }
        let text = format!("Ends at {}", crate::clock::local_time_in(left));
        self.player.ends = Some((at, text.into()));
        true
    }

    pub fn ends_text(&self) -> Option<SharedString> {
        self.player.ends.as_ref().map(|(_, t)| t.clone())
    }

    pub fn add_external_subtitle(&mut self, url: String, st: plex::Stream) {
        self.mpv(|m| {
            m.command(&[
                "sub-add",
                &url,
                "select",
                &st.display_title,
                &st.language_code,
            ]);
        });
        self.player.tracks_picked = true;
        self.player.external_subs.push((url, st));
    }

    pub fn select_subtitle_stream(&mut self, subtitle: usize, cx: &mut Context<Self>) -> bool {
        let id = if self.player.transcode.is_some() {
            Some(subtitle.to_string())
        } else {
            self.sub_track_for(subtitle).map(|id| id.to_string())
        };
        let Some(id) = id else { return false };
        self.select_track(TrackKind::Subtitle, &id, cx);
        true
    }

    pub fn can_search_subtitles(&self) -> bool {
        !self.player.local
            && self
                .player
                .server
                .as_ref()
                .is_some_and(plaivo_core::plex::Server::can_search_subtitles)
    }

    pub fn preferred_subtitle_language(&self) -> &str {
        &self.player.languages.subtitles
    }

    fn track_info(&self, t: &MpvTrack) -> TrackInfo {
        let forced_file = loaded_stream(&self.player.external_subs, t).is_some_and(|st| st.forced);
        TrackInfo {
            language: t.lang.clone().unwrap_or_default(),
            title: t.title.clone().unwrap_or_default(),
            forced: t.forced || forced_file,
            is_default: t.default,
        }
    }

    fn listed_track(&self, kind: TrackKind, id: &str) -> Option<TrackInfo> {
        let p = &self.player;
        let stream = |i: usize| match kind {
            TrackKind::Audio => p.media.audio_streams().nth(i),
            TrackKind::Subtitle => p.media.subtitle_streams().nth(i),
        };
        let (from_server, mpv_kind) = match kind {
            TrackKind::Audio => (p.transcode_audio.is_some(), MpvTrackType::Audio),
            TrackKind::Subtitle => (p.transcode.is_some(), MpvTrackType::Sub),
        };
        if from_server {
            return stream(id.parse().ok()?).map(TrackInfo::from);
        }
        let id: i64 = id.parse().ok()?;
        self.mpv_tracks()
            .iter()
            .find(|t| t.kind == mpv_kind && t.id == id)
            .map(|t| self.track_info(t))
    }

    fn remember_track(&mut self, kind: TrackKind, id: &str, cx: &mut Context<Self>) {
        let (server, show) = self.player.queue_show.clone();
        if show.is_empty() {
            return;
        }
        let track = self.listed_track(kind, id);
        if track.is_none() && id != "no" {
            return;
        }
        let choices = self.show_tracks.choices_mut(&server, &show);
        match kind {
            TrackKind::Audio => choices.audio = track,
            TrackKind::Subtitle => {
                choices.subtitle = Some(track.map_or(SubtitleChoice::Off, SubtitleChoice::Track));
            }
        }
        self.save_show_tracks(cx);
    }

    pub fn select_track(&mut self, kind: TrackKind, id: &str, cx: &mut Context<Self>) {
        self.player.tracks_picked = true;
        self.remember_track(kind, id, cx);
        let mark = |list: &mut [Choice]| {
            for c in list {
                c.selected = c.id == id;
            }
        };
        match kind {
            TrackKind::Audio if self.player.transcode_audio.is_some() => {
                let Ok(i) = id.parse::<usize>() else { return };
                if Some(i) == self.player.transcode_audio {
                    return;
                }
                let picks = Picks {
                    audio: Some(i),
                    ..self.current_picks()
                };
                if self.reload_stream(picks, cx) {
                    mark(&mut self.player.audio_tracks);
                }
            }
            TrackKind::Subtitle if self.player.transcode.is_some() => {
                let want = id.parse::<usize>().ok();
                if want == self.source_sub() {
                    return;
                }
                let burns = want.is_some_and(|i| {
                    self.player
                        .media
                        .subtitle_streams()
                        .nth(i)
                        .is_some_and(|s| s.subtitle_file(true).is_none())
                });
                if burns || self.player.burned_sub.is_some() {
                    let picks = Picks {
                        subtitle: want,
                        ..self.current_picks()
                    };
                    if self.reload_stream(picks, cx) {
                        mark(&mut self.player.sub_tracks);
                    }
                    return;
                }
                let track = want.and_then(|i| self.sub_track_for(i));
                self.player.pending_sub = want
                    .filter(|_| track.is_none())
                    .and_then(|i| self.subtitle_url(i));
                let sid = track.map_or("no".into(), |t| t.to_string());
                self.mpv(|m| m.set("sid", &sid));
            }
            _ => {
                if kind == TrackKind::Subtitle {
                    self.player.pending_sub = None;
                }
                self.mpv(|m| m.set(kind.prop(), id));
            }
        }
    }

    fn auto_tracks(&self) {
        let Some(mpv) = self
            .player
            .mpv
            .as_ref()
            .filter(|_| !self.player.tracks_picked)
        else {
            return;
        };
        let tracks = self.mpv_tracks();
        let of = |kind| tracks.iter().filter(|t| t.kind == kind).collect::<Vec<_>>();
        let (audio, subs) = (of(MpvTrackType::Audio), of(MpvTrackType::Sub));
        let info = |list: &[&MpvTrack]| list.iter().map(|t| self.track_info(t)).collect::<Vec<_>>();
        let (a, s) = prefs::pick_with(
            &info(&audio),
            &info(&subs),
            &self.player.languages,
            self.player.rule.as_ref(),
            &self.player.choices,
        );
        log::debug!(
            "auto tracks for {:?}: audio {a:?}, subtitles {s:?}",
            self.player.languages
        );
        if let Some(t) = a.map(|i| audio[i]).filter(|t| !t.selected) {
            mpv.set("aid", &t.id.to_string());
        }
        match s.map(|i| subs[i]) {
            Some(t) if !t.selected => mpv.set("sid", &t.id.to_string()),
            None if subs.iter().any(|t| t.selected) => mpv.set("sid", "no"),
            _ => {}
        }
    }

    pub fn apply_sub_style(&self) {
        let Some(m) = &self.player.mpv else { return };
        let s = &self.settings;
        let back = s.subtitle_background.min(100) * 255 / 100;
        let style = [
            (
                "sub-scale",
                (f64::from(s.subtitle_size) / 100.0).to_string(),
            ),
            ("sub-color", format!("#{}", s.subtitle_color)),
            ("sub-border-size", s.subtitle_outline.to_string()),
            ("sub-border-color", "#000000".into()),
            ("sub-back-color", format!("#{back:02X}000000")),
            (
                "sub-border-style",
                if back > 0 {
                    "background-box"
                } else {
                    "outline-and-shadow"
                }
                .into(),
            ),
            ("sub-pos", s.subtitle_position.min(100).to_string()),
        ];
        for (k, v) in style {
            m.set(k, &v);
        }
    }
}

// A position queued before a seek arrives after it, so a jump can be stale and must not trigger anything.
fn played_on(last: f64, t: f64) -> bool {
    (0.0..MAX_TICK_GAP).contains(&(t - last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media() -> Media {
        let stream = |stream_type, key: &str, extract: &str| plex::Stream {
            stream_type,
            id: Some(1),
            index: Some(1),
            key: key.into(),
            extract_key: extract.into(),
            ..Default::default()
        };
        Media {
            part: vec![plex::Part {
                stream: vec![
                    stream(plex::StreamKind::Audio, "", ""),
                    stream(plex::StreamKind::Subtitle, "", "/x/1.srt"),
                    stream(plex::StreamKind::Subtitle, "/s/2.srt", ""),
                    stream(plex::StreamKind::Subtitle, "", ""),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn tracks(t: Option<&Transcode>, subtitle: Option<usize>) -> (String, String, Option<String>) {
        let srv = Server {
            uri: "http://h".into(),
            token: "t".into(),
            ..Default::default()
        };
        let picks = Picks {
            audio: Some(0),
            subtitle,
        };
        let (_, s) = remote_tracks(&srv, &media(), t, picks);
        (s.aid, s.sid, s.pending_sub)
    }

    #[test]
    fn only_steady_playback_can_trigger_a_skip_or_the_next_episode() {
        let acts = |ticks: &[f64]| -> Vec<bool> {
            ticks.windows(2).map(|w| played_on(w[0], w[1])).collect()
        };
        assert_eq!(acts(&[75.0, 75.25, 75.75]), [true, true]);
        let released_at = 1200.0;
        assert_eq!(
            acts(&[released_at, 75.0, 1200.25, 1200.5]),
            [false, false, true]
        );
        let released_at = 30.0;
        assert_eq!(
            acts(&[released_at, 75.0, 30.25, 30.5]),
            [false, false, true]
        );
    }

    #[test]
    fn mpv_track_types_parse_with_unknown_fallback() {
        let tracks: Vec<MpvTrack> = serde_json::from_str(
            r#"[{"id":1,"type":"video"},{"id":1,"type":"audio"},{"id":2,"type":"sub"}]"#,
        )
        .unwrap();
        let kinds: Vec<_> = tracks.iter().map(|t| t.kind).collect();
        assert!(kinds == [MpvTrackType::Other, MpvTrackType::Audio, MpvTrackType::Sub]);
    }

    #[test]
    fn direct_play_presets_embedded_tracks_and_waits_for_files() {
        assert_eq!(tracks(None, Some(0)), ("1".into(), "1".into(), None));
        assert_eq!(tracks(None, Some(2)), ("1".into(), "2".into(), None));
        assert_eq!(
            tracks(None, Some(1)),
            (
                "1".into(),
                "no".into(),
                Some("http://h/s/2.srt?X-Plex-Token=t".into())
            )
        );
        assert_eq!(tracks(None, None), ("1".into(), "no".into(), None));
    }

    #[test]
    fn transcodes_load_extracted_files_and_leave_burned_ones_to_the_server() {
        let t = |burn| Transcode {
            quality: &plex::QUALITIES[0],
            session: "s".into(),
            audio: Some(0),
            burn,
        };
        assert_eq!(
            tracks(Some(&t(None)), Some(0)),
            (
                "auto".into(),
                "no".into(),
                Some("http://h/x/1.srt?X-Plex-Token=t".into())
            )
        );
        assert_eq!(
            tracks(Some(&t(Some(2))), Some(2)),
            ("auto".into(), "no".into(), None)
        );
    }
}
