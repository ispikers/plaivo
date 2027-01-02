use plaivo_core::downloads::{Downloads, State};
use plaivo_core::menu::{self, Action, FileInfoLine};
use plaivo_core::plex::{
    self, Client, Ctx, DISCOVER_ID, Hub, Item, ItemKind, LibraryHub, MarkerKind, Picks, PlexUser,
    QUALITIES, SORTS, Server, Sort, Source, SubtitleResult, WATCHLIST_SORT, external_label,
    resolve_playable,
};
use plaivo_core::prefs::{self, LANGUAGES, LanguagePrefs, LanguageRule, SubtitleMode, TrackInfo};
use plaivo_core::settings::{
    BLUR_PARAM, COUNTDOWN_STEPS, CardPrefs, DENSITY_LABELS, EpisodePoster, GridSpacing, HomeClock,
    LibrarySection, PlaybackRule, SEEK_LARGE_STEPS, SEEK_SMALL_STEPS, SKIP_DELAY_MAX,
    SUBTITLE_BACKGROUND_STEPS, SUBTITLE_COLORS, SUBTITLE_LIFT_STEPS, SUBTITLE_SIZE_STEPS, Scale,
    Settings, SkipMode, Steps, Theme, ViewMode, auto_skip_notice_at, library_key,
};
use plaivo_core::show_tracks::{ShowTracks, SubtitleChoice, TrackChoices};
use plaivo_core::trackers::{
    self, Media, PlayState, Poll, Service, SignInFailure, Status, Trackers,
};
use plaivo_core::{Account, detail, first, jellyfin, join, store};
use qrcodegen::{QrCode, QrCodeEcc};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

uniffi::setup_scaffolding!();

mod watch;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum PlaivoError {
    PlexSignInExpired,
    Failed(String),
}

impl std::fmt::Display for PlaivoError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            PlaivoError::PlexSignInExpired => plex::DiscoveryError::SignInExpired.fmt(f),
            PlaivoError::Failed(msg) => f.write_str(msg),
        }
    }
}

impl From<plex::DiscoveryError> for PlaivoError {
    fn from(e: plex::DiscoveryError) -> Self {
        match e {
            plex::DiscoveryError::SignInExpired => PlaivoError::PlexSignInExpired,
            plex::DiscoveryError::Failed(msg) => PlaivoError::Failed(msg),
        }
    }
}

impl From<String> for PlaivoError {
    fn from(msg: String) -> Self {
        PlaivoError::Failed(msg)
    }
}

impl From<&str> for PlaivoError {
    fn from(msg: &str) -> Self {
        PlaivoError::Failed(msg.to_owned())
    }
}

type R<T> = Result<T, PlaivoError>;

type ItemKey = (String, String);

#[uniffi::remote(Enum)]
pub enum ItemKind {
    Movie,
    Show,
    Season,
    Episode,
    Clip,
    Mixed,
    Person,
    Collection,
    Other,
}

#[uniffi::remote(Enum)]
pub enum MarkerKind {
    Intro,
    Credits,
    Commercial,
    Other,
}

#[uniffi::remote(Enum)]
pub enum Scale {
    Fit,
    Fill,
    Stretch,
}

#[uniffi::remote(Record)]
pub struct Settings {
    pub sidebar_compact: bool,
    pub home_server: String,
    pub recent_searches: Vec<String>,
    pub quality: u32,
    pub scale: Scale,
    pub audio_device: String,
    pub volume: u32,
    pub muted: bool,
    pub autoplay_next: bool,
    pub autoplay_countdown: u32,
    pub stop_on_close: bool,
    pub skip_intro: SkipMode,
    pub skip_credits: SkipMode,
    pub skip_intro_delay: i32,
    pub skip_credits_delay: i32,
    pub seek_small: u32,
    pub seek_large: u32,
    pub shader: String,
    pub library_order: Vec<String>,
    pub hidden_libraries: Vec<String>,
    pub hidden_servers: Vec<String>,
    pub density: u32,
    pub theme: Theme,
    pub view_mode: ViewMode,
    pub grid_spacing: GridSpacing,
    pub episode_poster: EpisodePoster,
    pub episode_numbers: bool,
    pub season_posters: bool,
    pub hide_spoilers: bool,
    pub watched_indicators: bool,
    pub language_rules: Vec<LanguageRule>,
    pub playback_rules: Vec<PlaybackRule>,
    pub debug_logging: bool,
    pub audio_language: String,
    pub subtitle_language: String,
    pub subtitle_mode: SubtitleMode,
    pub subtitle_size: u32,
    pub subtitle_color: String,
    pub subtitle_outline: u32,
    pub subtitle_background: u32,
    pub subtitle_position: u32,
    pub download_dir: String,
    pub auto_remove_watched: bool,
    pub watch_relay: String,
    pub watch_rooms: Vec<String>,
    pub check_updates: bool,
    pub home_clock: HomeClock,
}

#[uniffi::remote(Enum)]
pub enum SubtitleMode {
    Off,
    ForeignAudio,
    Always,
}

#[uniffi::remote(Record)]
pub struct LanguagePrefs {
    pub audio: String,
    pub subtitles: String,
    pub mode: SubtitleMode,
}

#[uniffi::remote(Record)]
pub struct TrackInfo {
    pub language: String,
    pub title: String,
    pub forced: bool,
    pub is_default: bool,
}

#[uniffi::remote(Enum)]
pub enum SubtitleChoice {
    Off,
    Track(TrackInfo),
}

#[uniffi::remote(Record)]
pub struct TrackChoices {
    pub audio: Option<TrackInfo>,
    pub subtitle: Option<SubtitleChoice>,
}

#[derive(uniffi::Record)]
pub struct TrackPick {
    pub audio: Option<u32>,
    pub text: Option<u32>,
}

#[derive(uniffi::Record)]
pub struct Language {
    pub code: String,
    pub name: String,
}

#[uniffi::remote(Enum)]
pub enum SkipMode {
    Off,
    Button,
    Auto,
}

#[uniffi::remote(Record)]
pub struct Steps {
    pub min: u32,
    pub max: u32,
    pub by: u32,
}

#[derive(uniffi::Record)]
pub struct SettingSteps {
    pub countdown: Steps,
    pub seek_small: Steps,
    pub seek_large: Steps,
    pub skip_delay_max: i32,
    pub subtitle_size: Steps,
    pub subtitle_background: Steps,
    pub subtitle_lift: Steps,
}

#[uniffi::remote(Record)]
pub struct PlaybackRule {
    pub libraries: Vec<String>,
    pub shader: Option<String>,
    pub quality: Option<u32>,
}

#[uniffi::remote(Record)]
pub struct LanguageRule {
    pub libraries: Vec<String>,
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
    pub subtitle_mode: SubtitleMode,
}

#[uniffi::remote(Enum)]
pub enum Action {
    FromStart,
    MarkWatched,
    MarkUnwatched,
    ClearProgress,
    Trailer,
    Rate,
    Versions,
    FileInfo,
    Download,
    AddToWatchlist,
    RemoveFromWatchlist,
    Details,
    Season,
}

#[derive(uniffi::Record)]
pub struct InfoLine {
    pub label: String,
    pub value: String,
}

#[uniffi::remote(Record)]
pub struct FileInfoLine {
    pub label: String,
    pub value: String,
    pub header: bool,
}

#[derive(uniffi::Enum)]
pub enum RatingSource {
    Imdb,
    Critics,
    Audience,
    Tmdb,
    Stars,
}

impl From<plex::RatingSource> for RatingSource {
    fn from(s: plex::RatingSource) -> Self {
        match s {
            plex::RatingSource::Imdb => Self::Imdb,
            plex::RatingSource::Critics => Self::Critics,
            plex::RatingSource::Audience => Self::Audience,
            plex::RatingSource::Tmdb => Self::Tmdb,
            plex::RatingSource::Stars => Self::Stars,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Rating {
    pub source: RatingSource,
    pub value: String,
}

#[derive(uniffi::Record)]
pub struct CastMember {
    pub id: String,
    pub name: String,
    pub role: String,
    pub image: Option<String>,
}

#[derive(uniffi::Record)]
pub struct Related {
    pub rows: Vec<Row>,
    pub cast: Option<Vec<CastMember>>,
}

#[derive(uniffi::Record)]
pub struct Season {
    pub key: String,
    pub title: String,
    pub image: Option<String>,
}

#[derive(uniffi::Record)]
pub struct Detail {
    pub server: String,
    pub key: String,
    pub kind: ItemKind,
    pub title: String,
    pub eyebrow: String,
    pub logo: Option<String>,
    pub backdrop: Option<String>,
    pub chips: Vec<String>,
    pub ratings: Vec<Rating>,
    pub genres: Vec<String>,
    pub summary: String,
    pub play_key: Option<String>,
    pub play_label: String,
    pub progress: f32,
    pub media_line: String,
    pub info: Vec<InfoLine>,
    pub cast: Vec<CastMember>,
    pub extras: Vec<Card>,
    pub seasons: Vec<Season>,
    pub season: Option<String>,
    pub watched: bool,
    pub can_mark_watched: bool,
    pub trailer_key: Option<String>,
    pub photo: Option<String>,
    pub rows: Vec<Row>,
    pub show_key: Option<String>,
}

#[derive(uniffi::Record)]
pub struct EpisodeStep {
    pub key: String,
    pub previous: Option<String>,
    pub next: Option<String>,
}

#[derive(uniffi::Record)]
pub struct ItemMenu {
    pub actions: Vec<Action>,
    pub trailer_key: Option<String>,
    pub season_key: Option<String>,
    pub stars: u8,
    pub versions: Vec<InfoLine>,
    pub file_info: Vec<FileInfoLine>,
}

#[uniffi::export]
pub fn action_label(action: Action) -> String {
    action.label().into()
}

#[uniffi::remote(Enum)]
pub enum Theme {
    System,
    Light,
    Dark,
    Oled,
}

#[uniffi::remote(Enum)]
pub enum ViewMode {
    Grid,
    List,
}

#[uniffi::remote(Enum)]
pub enum GridSpacing {
    Tight,
    Normal,
    Spacious,
}

#[uniffi::remote(Enum)]
pub enum HomeClock {
    Never,
    Fullscreen,
    Always,
}

#[uniffi::remote(Enum)]
pub enum EpisodePoster {
    Series,
    Season,
    Thumbnail,
}

#[uniffi::remote(Record)]
pub struct PlexUser {
    pub id: String,
    pub name: String,
    pub thumb: Option<String>,
}

const SIGNED_IN_URL: &str = "https://plaivo.app/signed-in";

#[derive(uniffi::Record)]
pub struct LinkCode {
    pub id: u64,
    pub code: String,
}

#[derive(uniffi::Record)]
pub struct SignIn {
    pub id: u64,
    pub link: Option<LinkCode>,
    pub url: String,
    pub qr_size: u32,
    pub qr: Vec<bool>,
    pub expires_in_s: u64,
}

#[uniffi::remote(Enum)]
pub enum PlayState {
    Playing,
    Paused,
    Buffering,
    Stopped,
}

#[uniffi::remote(Enum)]
pub enum Service {
    Trakt,
    Mal,
}

#[uniffi::remote(Record)]
pub struct Status {
    pub configured: bool,
    pub signed_in: bool,
    pub scrobble: bool,
}

#[derive(uniffi::Record)]
pub struct TrackerSignIn {
    pub url: String,
    pub user_code: Option<String>,
    pub qr_size: u32,
    pub qr: Vec<bool>,
    pub interval_secs: u64,
    pub expires_in_secs: u64,
    pub session: Arc<TrackerSession>,
}

#[derive(uniffi::Object)]
pub struct TrackerSession {
    trackers: Trackers,
    sign_in: Mutex<trackers::SignIn>,
}

#[uniffi::export]
impl TrackerSession {
    pub fn poll(&self) -> TrackerPoll {
        let mut s = lock(&self.sign_in);
        match self.trackers.poll_sign_in(&mut s) {
            Poll::Pending => TrackerPoll::Pending {
                interval_secs: s.interval_secs,
            },
            Poll::Done => TrackerPoll::Done,
            Poll::Failed(failure) => TrackerPoll::Failed { failure },
        }
    }
}

#[derive(uniffi::Enum)]
pub enum TrackerPoll {
    Pending { interval_secs: u64 },
    Done,
    Failed { failure: SignInFailure },
}

#[uniffi::remote(Enum)]
pub enum SignInFailure {
    Expired,
    Denied,
    Other { reason: String },
}

#[derive(uniffi::Record, Clone)]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub owned: bool,
    pub jellyfin: bool,
    pub address: String,
}

#[derive(uniffi::Record)]
pub struct JellyfinProbe {
    pub uri: String,
    pub name: String,
    pub id: String,
    pub version: String,
}

#[derive(uniffi::Record)]
pub struct JellyfinServer {
    pub id: String,
    pub name: String,
    pub user: String,
    pub address: String,
}

#[derive(uniffi::Record)]
pub struct QuickConnectCode {
    pub code: String,
    pub secret: String,
}

impl From<JellyfinProbe> for jellyfin::ServerInfo {
    fn from(p: JellyfinProbe) -> Self {
        Self {
            uri: p.uri,
            name: p.name,
            id: p.id,
            version: p.version,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Card {
    pub server: String,
    pub key: String,
    pub kind: ItemKind,
    pub title: String,
    pub subtitle: String,
    pub image: Option<String>,
    pub backdrop: Option<String>,
    pub meta: String,
    pub summary: String,
    pub progress: f32,
    pub watched: bool,
    pub unwatched: u64,
    #[uniffi(default)]
    pub left: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct Section {
    pub id: String,
    pub server: String,
    pub server_name: String,
    pub key: String,
    pub title: String,
    pub movies: bool,
}

impl LibrarySection for Section {
    fn id(&self) -> &str {
        &self.id
    }

    fn server(&self) -> &str {
        &self.server
    }
}

#[derive(uniffi::Record)]
pub struct ServerSections {
    pub server: String,
    pub name: String,
    pub sections: Vec<Section>,
}

#[derive(uniffi::Record)]
pub struct LibraryLayout {
    pub home: Option<String>,
    pub shown: Vec<ServerSections>,
    pub all: Vec<ServerSections>,
}

#[derive(uniffi::Record)]
pub struct LibraryPage {
    pub cards: Vec<Card>,
    pub total: u64,
}

#[derive(uniffi::Record)]
pub struct Row {
    pub server: String,
    pub source: String,
    pub key: String,
    pub title: String,
    pub resume: bool,
    pub wide: bool,
    pub more: bool,
    pub cards: Vec<Card>,
}

#[derive(uniffi::Record)]
pub struct Home {
    pub rows: Vec<Row>,
    pub hero: Vec<Card>,
    pub suggestions: Vec<Card>,
}

#[derive(uniffi::Enum)]
pub enum Listing {
    Items { sort: Sort },
    Collections,
    CollectionItems,
    Watchlist { sort: Sort, shows: bool },
}

#[uniffi::remote(Enum)]
pub enum Sort {
    Title,
    Added,
    Released,
    Rating,
}

#[derive(uniffi::Record)]
pub struct LetterStart {
    pub letter: String,
    pub start: u64,
}

#[derive(uniffi::Record)]
pub struct SortOption {
    pub sort: Sort,
    pub label: String,
}

#[derive(uniffi::Record)]
pub struct HubSort {
    pub sort: Option<Sort>,
    pub label: String,
    pub order: Vec<u32>,
}

#[derive(uniffi::Record)]
pub struct HubList {
    pub cards: Vec<Card>,
    pub sorts: Vec<HubSort>,
    pub initial: Option<Sort>,
}

#[derive(uniffi::Record)]
pub struct Subtitle {
    pub url: String,
    pub codec: String,
    pub title: String,
    pub language: String,
    pub forced: bool,
    pub stream: u32,
    pub detail: String,
}

#[uniffi::remote(Record)]
pub struct SubtitleResult {
    pub key: String,
    pub source_key: String,
    pub codec: String,
    pub language_code: String,
    pub language: String,
    pub provider_title: String,
    pub display_title: String,
    pub title: String,
    pub hearing_impaired: bool,
    pub perfect_match: bool,
    pub forced: bool,
    pub score: Option<f64>,
}

#[derive(uniffi::Record)]
pub struct FoundSubtitle {
    pub result: SubtitleResult,
    pub label: String,
    pub detail: String,
}

#[derive(uniffi::Record)]
pub struct SourceAudio {
    pub label: String,
    pub track: TrackInfo,
}

#[derive(uniffi::Record)]
pub struct SourceSubtitle {
    pub label: String,
    pub detail: String,
    pub source_key: Option<String>,
    pub track: TrackInfo,
    pub embedded: bool,
    pub burns: bool,
}

#[derive(uniffi::Record)]
pub struct TrackRequest {
    pub audio: Option<u32>,
    pub subtitle: Option<u32>,
}

#[derive(uniffi::Record)]
pub struct SubtitleColor {
    pub hex: String,
    pub name: String,
}

#[derive(uniffi::Record)]
pub struct QualityOption {
    pub kbps: u32,
    pub label: String,
    pub bitrate: String,
}

#[derive(uniffi::Record)]
pub struct UpNext {
    pub left_s: f64,
    pub anchor_ms: u64,
}

#[derive(uniffi::Record)]
pub struct SkipMarker {
    pub kind: MarkerKind,
    pub mode: SkipMode,
    pub auto_at_ms: u64,
    pub notice_at_ms: u64,
    pub label: String,
    pub skipping_label: String,
    pub skipped_label: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(uniffi::Record)]
pub struct Playback {
    pub server: String,
    pub key: String,
    pub url: String,
    pub title: String,
    pub subtitle: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub subtitles: Vec<Subtitle>,
    pub markers: Vec<SkipMarker>,
    pub show_key: Option<String>,
    pub file: String,
    pub container: String,
    pub bitrate_kbps: u64,
    pub source: String,
    pub transcode_session: Option<String>,
    pub transcode_label: String,
    pub audio_streams: Vec<SourceAudio>,
    pub transcode_audio: Option<u32>,
    pub subtitle_streams: Vec<SourceSubtitle>,
    pub burned_subtitle: Option<u32>,
    pub subtitle_pick: Option<u32>,
    pub subtitle_search_language: Option<String>,
    pub languages: LanguagePrefs,
    pub language_rule: Option<LanguageRule>,
    pub track_choices: TrackChoices,
    pub library: String,
    pub quality_kbps: u32,
}

#[uniffi::export(callback_interface)]
pub trait DownloadListener: Send + Sync {
    fn changed(&self);
}

#[derive(uniffi::Enum)]
pub enum DownloadState {
    Queued,
    Downloading,
    Paused,
    Failed,
    Done,
}

#[derive(uniffi::Enum)]
pub enum DownloadScope {
    Item,
    Season,
    Show,
}

#[derive(uniffi::Record)]
pub struct Download {
    pub server: String,
    pub key: String,
    pub kind: ItemKind,
    pub title: String,
    pub subtitle: String,
    pub state: DownloadState,
    pub bytes: u64,
    pub total: u64,
    pub error: String,
    pub watched: bool,
    pub can_run: bool,
}

#[derive(uniffi::Object)]
pub struct Plaivo {
    client: Client,
    account: Mutex<Account>,
    plex_user: Mutex<Option<(String, PlexUser)>>,
    settings: Mutex<Settings>,
    show_tracks: Mutex<ShowTracks>,
    downloads: OnceLock<Downloads>,
    trackers: Trackers,
    tracked: Mutex<HashMap<ItemKey, (Media, Option<String>)>>,
    watch: Mutex<Option<watch::Session>>,
    watch_listener: OnceLock<Arc<dyn watch::WatchListener>>,
    continuing: Mutex<HashMap<String, Hub>>,
    sections: Mutex<HashMap<String, Vec<Section>>>,
    offline: Mutex<Vec<ServerInfo>>,
}

impl Plaivo {
    fn signed_in_as(&self, token: String, user: PlexUser) {
        if lock(&self.account).is_other_plex_user(&user.id) {
            self.sign_out();
        }
        let mut account = lock(&self.account);
        account.token = Some(token.clone());
        self.identify(account, &user.id);
        *lock(&self.plex_user) = Some((token, user));
    }

    fn identify(&self, mut account: MutexGuard<Account>, plex_id: &str) {
        let mut settings = lock(&self.settings);
        account.set_plex_id(plex_id, &mut settings);
        let (save_account, save_settings) = (account.save_later(), settings.save_later());
        drop((account, settings));
        save_account();
        save_settings();
    }

    fn active_servers(&self) -> Vec<Server> {
        let mut servers = lock(&self.account).all_servers();
        let settings = lock(&self.settings);
        servers.retain(|s| !settings.server_hidden(&s.id));
        servers
    }

    fn live_servers(&self) -> Vec<Server> {
        let home = lock(&self.settings).home_server.clone();
        let mut servers = self.active_servers();
        servers.retain(|s| !plex::is_down(&s.id));
        servers.sort_by_key(|s| s.id != home);
        servers
    }

    fn card_prefs(&self) -> CardPrefs {
        lock(&self.settings).card_prefs()
    }
}

fn file_url(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn merged_cast(srv: &Server, own: &[plex::Person], show: &[plex::Person]) -> Vec<CastMember> {
    cast_members(srv, &detail::merge_cast(own, show, |p| p.tag.as_str()))
}

fn cast_members(srv: &Server, people: &[plex::Person]) -> Vec<CastMember> {
    people
        .iter()
        .map(|p| CastMember {
            id: p.id.clone(),
            name: p.tag.clone(),
            role: p.role.clone(),
            image: (!p.thumb.is_empty()).then(|| srv.image_url(&p.thumb, 300, 300)),
        })
        .collect()
}

fn card(srv: &Server, it: &Item, wide: bool, prefs: &CardPrefs) -> Card {
    let blur = srv.id != DISCOVER_ID && prefs.should_blur(it, prefs.art(it, wide));
    card_with(&srv.id, it, wide, prefs, |path, w, h| {
        Some(srv.image_url(path, w, h) + if blur && w < 1920 { BLUR_PARAM } else { "" })
    })
}

fn offline_card(d: &Downloads, server: &str, it: &Item, wide: bool, prefs: &CardPrefs) -> Card {
    card_with(server, it, wide, prefs, |path, _, _| {
        d.image(server, path).map(|p| file_url(&p))
    })
}

fn card_with(
    server: &str,
    it: &Item,
    wide: bool,
    prefs: &CardPrefs,
    image: impl Fn(&str, u32, u32) -> Option<String>,
) -> Card {
    let (title, subtitle) = prefs.text(it);
    let art = prefs.art(it, wide);
    let (w, h) = if wide { (480, 270) } else { (300, 450) };
    let backdrop = first(&[&it.art, &it.grandparent_art]);
    Card {
        server: server.to_owned(),
        key: it.rating_key.clone(),
        kind: it.kind,
        title,
        subtitle,
        image: (!art.is_empty()).then(|| image(art, w, h)).flatten(),
        backdrop: (!backdrop.is_empty())
            .then(|| image(backdrop, 1920, 1080))
            .flatten(),
        meta: it.meta_line(),
        summary: if prefs.is_spoiler(it) {
            String::new()
        } else {
            it.summary.clone()
        },
        progress: it.progress(),
        watched: it.is_watched(),
        unwatched: it.unwatched_count(),
        left: it.time_left(),
    }
}

#[uniffi::export]
impl Plaivo {
    #[uniffi::constructor]
    pub fn new(config_dir: String, cache_dir: String) -> Arc<Self> {
        #[cfg(target_os = "android")]
        logcat::init();
        store::set_dirs(config_dir.into(), cache_dir.into());
        let account = Account::load();
        let settings = Settings::load();
        apply_log_level(&settings);
        std::thread::spawn(|| store::prune_cache(plaivo_core::DISK_CACHE_BYTES));
        Arc::new(Self {
            client: Client::new(account.client_id.clone()),
            account: Mutex::new(account),
            plex_user: Mutex::new(None),
            settings: Mutex::new(settings),
            show_tracks: Mutex::new(ShowTracks::load()),
            downloads: OnceLock::new(),
            trackers: Trackers::start(),
            tracked: Mutex::new(HashMap::new()),
            watch: Mutex::new(None),
            watch_listener: OnceLock::new(),
            continuing: Mutex::new(HashMap::new()),
            sections: Mutex::new(HashMap::new()),
            offline: Mutex::new(Vec::new()),
        })
    }

    pub fn signed_in(&self) -> bool {
        lock(&self.account).token.is_some()
    }

    pub fn start_sign_in(&self, with_code: bool) -> R<SignIn> {
        let pin = self.client.create_pin(true)?;
        let link = with_code
            .then(|| self.client.create_pin(false))
            .transpose()?;
        let url = self.client.auth_url(&pin.code, Some(SIGNED_IN_URL));
        let (qr_size, qr) = qr(&self.client.auth_url(&pin.code, None))?;
        let expires_in_s = [Some(&pin), link.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|p| p.expires_in)
            .min()
            .unwrap_or(900);
        Ok(SignIn {
            id: pin.id,
            link: link.map(|p| LinkCode {
                id: p.id,
                code: p.code,
            }),
            url,
            qr_size,
            qr,
            expires_in_s,
        })
    }

    pub fn finish_sign_in(&self, id: u64, link_id: Option<u64>) -> R<bool> {
        let mut signed_in = self.client.check_pin(id)?;
        if let (None, Some(link_id)) = (&signed_in, link_id) {
            signed_in = self.client.check_pin(link_id)?;
        }
        let Some((token, user)) = signed_in else {
            return Ok(false);
        };
        self.signed_in_as(token, user);
        Ok(true)
    }

    pub fn plex_user(&self) -> Option<PlexUser> {
        let token = lock(&self.account).token.clone()?;
        if let Some((cached, user)) = &*lock(&self.plex_user)
            && *cached == token
        {
            return Some(user.clone());
        }
        let user = self
            .client
            .user(&token)
            .inspect_err(|e| log::warn!("plex user: {e}"))
            .ok()?;
        *lock(&self.plex_user) = Some((token, user.clone()));
        Some(user)
    }

    pub fn sign_out(&self) {
        let (save_account, save_settings, save_tracks) = {
            let mut account = lock(&self.account);
            let mut settings = lock(&self.settings);
            let mut tracks = lock(&self.show_tracks);
            plaivo_core::sign_out(&mut account, &mut settings, &mut tracks);
            (
                account.save_later(),
                settings.save_later(),
                tracks.save_later(),
            )
        };
        save_account();
        save_settings();
        save_tracks();
        lock(&self.sections).clear();
        lock(&self.tracked).clear();
        self.watch_leave();
        self.sync_download_servers();
    }

    pub fn jellyfin_servers(&self) -> Vec<JellyfinServer> {
        let account = lock(&self.account);
        account
            .jellyfin
            .iter()
            .map(|s| JellyfinServer {
                id: s.id.clone(),
                name: s.name.clone(),
                user: s.user.clone(),
                address: s.uri.clone(),
            })
            .collect()
    }

    pub fn remove_jellyfin(&self, id: String) {
        let save = {
            let mut account = lock(&self.account);
            account.jellyfin.retain(|s| s.id != id);
            account.save_later()
        };
        save();
        self.sync_download_servers();
    }

    pub fn jellyfin_probe(&self, address: String) -> R<JellyfinProbe> {
        let i = jellyfin::probe(&self.client, &address)
            .map_err(|e| format!("Could not connect: {e}"))?;
        Ok(JellyfinProbe {
            uri: i.uri,
            name: i.name,
            id: i.id,
            version: i.version,
        })
    }

    pub fn jellyfin_sign_in(
        &self,
        server: JellyfinProbe,
        username: String,
        password: String,
    ) -> R<()> {
        let srv = jellyfin::sign_in(&self.client, &server.into(), username.trim(), &password)?;
        self.add_jellyfin(srv);
        Ok(())
    }

    pub fn jellyfin_quick_connect(&self, server: JellyfinProbe) -> R<QuickConnectCode> {
        let qc = jellyfin::quick_connect_start(&self.client, &server.into())?;
        Ok(QuickConnectCode {
            code: qc.code,
            secret: qc.secret,
        })
    }

    pub fn jellyfin_quick_connect_poll(&self, server: JellyfinProbe, secret: String) -> R<bool> {
        let info = server.into();
        if !jellyfin::quick_connect_ready(&self.client, &info, &secret)? {
            return Ok(false);
        }
        self.add_jellyfin(jellyfin::quick_connect_finish(
            &self.client,
            &info,
            &secret,
        )?);
        Ok(true)
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn set_settings(&self, mut settings: Settings) {
        for (server, sections) in lock(&self.sections).iter() {
            settings.sync_server_hidden(server, sections.iter().map(|s| s.id.as_str()));
        }
        apply_log_level(&settings);
        let auto_remove = settings.auto_remove_watched;
        let (save, previous) = {
            let mut current = lock(&self.settings);
            (
                settings.save_later(),
                std::mem::replace(&mut *current, settings),
            )
        };
        save();
        if previous.auto_remove_watched != auto_remove {
            self.with_downloads(|d| d.set_auto_remove_watched(auto_remove));
        }
    }

    pub fn library_layout(&self, settings: Settings, sections: Vec<Section>) -> LibraryLayout {
        let (servers, signed_in) = {
            let account = lock(&self.account);
            (account.all_servers(), account.token.is_some())
        };
        let offline = lock(&self.offline);
        let unlisted = offline.iter().map(|s| Server {
            id: s.id.clone(),
            name: s.name.clone(),
            ..Default::default()
        });
        let every: Vec<Server> = servers.iter().cloned().chain(unlisted).collect();
        let groups = |servers: &[Server], all| {
            settings
                .sections_in_order(servers, &sections, all)
                .into_iter()
                .map(|(srv, rows)| ServerSections {
                    server: srv.id.clone(),
                    name: srv.name.clone(),
                    sections: rows.into_iter().cloned().collect(),
                })
                .collect()
        };
        LibraryLayout {
            home: settings.home_id(&servers, signed_in).map(str::to_owned),
            shown: groups(&servers, false),
            all: groups(&every, true),
        }
    }

    pub fn up_next_in(
        &self,
        time_ms: u64,
        duration_ms: u64,
        credits_ms: Option<u64>,
        last_seek_ms: Option<u64>,
        anchor_ms: Option<u64>,
    ) -> Option<UpNext> {
        let mut anchor = anchor_ms.map(secs);
        let left_s = lock(&self.settings).up_next_in(
            secs(time_ms),
            secs(duration_ms),
            credits_ms.map(secs),
            last_seek_ms.map(secs),
            &mut anchor,
        )?;
        Some(UpNext {
            left_s,
            anchor_ms: anchor.map_or(time_ms, |a| (a * 1000.0).round() as u64),
        })
    }

    pub fn clear_cache(&self) {
        store::clear_cache();
    }

    pub fn has_servers(&self) -> bool {
        lock(&self.account).has_servers()
    }

    pub fn servers(&self) -> Vec<ServerInfo> {
        let account = lock(&self.account);
        account
            .servers
            .iter()
            .chain(&account.jellyfin)
            .map(|s| ServerInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                owned: s.owned,
                jellyfin: s.is_jellyfin(),
                address: s.uri.clone(),
            })
            .collect()
    }

    pub fn offline_servers(&self) -> Vec<ServerInfo> {
        lock(&self.offline).clone()
    }

    pub fn refresh_servers(&self) -> R<Vec<ServerInfo>> {
        let Some(token) = lock(&self.account).token.clone() else {
            return Ok(self.servers());
        };
        let unidentified = lock(&self.account).plex_id.is_empty();
        if unidentified && let Some(user) = self.plex_user() {
            let account = lock(&self.account);
            if account.token.as_ref() == Some(&token) {
                self.identify(account, &user.id);
            }
        }
        let resources = self.client.servers(&token)?;
        let previous = lock(&self.account).servers.clone();
        let settings = lock(&self.settings).clone();
        let (skipped, resources): (Vec<_>, Vec<_>) = resources
            .into_iter()
            .partition(|r| settings.server_hidden(&r.client_identifier));
        let kept = previous
            .iter()
            .filter(|p| skipped.iter().any(|r| r.client_identifier == p.id))
            .cloned();
        let known = |r: &&plex::Resource| previous.iter().any(|p| p.id == r.client_identifier);
        let info = |r: &plex::Resource| ServerInfo {
            id: r.client_identifier.clone(),
            name: r.name.clone(),
            owned: r.owned,
            jellyfin: false,
            address: String::new(),
        };
        let mut offline: Vec<ServerInfo> = skipped.iter().filter(|r| !known(r)).map(info).collect();
        let mut connected: Vec<Server> = std::thread::scope(|s| {
            let probes: Vec<_> = resources
                .iter()
                .map(|r| {
                    let last = previous
                        .iter()
                        .find(|p| p.id == r.client_identifier)
                        .map(|p| p.uri.as_str());
                    let token = token.as_str();
                    (r, s.spawn(move || self.client.connect(r, token, last)))
                })
                .collect();
            probes
                .into_iter()
                .filter_map(|(r, p)| {
                    let probed = p.join().unwrap_or_else(|_| Err("probe panicked".into()));
                    match &probed {
                        Ok(srv) => log::info!("discovery: {} reachable at {}", srv.name, srv.uri),
                        Err(e) => log::warn!("discovery: {e}, keeping the last known address"),
                    }
                    if probed.is_err() && !known(&r) {
                        offline.push(info(r));
                    }
                    probed.ok().or_else(|| {
                        previous
                            .iter()
                            .find(|s| s.id == r.client_identifier)
                            .cloned()
                    })
                })
                .chain(kept)
                .collect()
        });
        plex::sort_discovered(&mut connected);
        *lock(&self.offline) = offline;
        let save = {
            let mut account = lock(&self.account);
            account.servers = connected;
            account.save_later()
        };
        save();
        self.sync_download_servers();
        Ok(self.servers())
    }

    pub fn home(&self, server_id: String, cached: bool) -> R<Home> {
        let ctx = self.ctx(cached);
        let settings = lock(&self.settings).clone();
        let mut servers = self.active_servers();
        servers.sort_by_key(|s| s.id != server_id);
        let results: Vec<Result<Vec<LibraryHub>, String>> = std::thread::scope(|s| {
            let jobs: Vec<_> = servers
                .iter()
                .map(|srv| s.spawn(|| srv.home_hubs(&ctx, &settings)))
                .collect();
            jobs.into_iter()
                .map(|j| j.join().unwrap_or_else(|_| Err("panicked".into())))
                .collect()
        });
        let mut all = Vec::new();
        let mut home_error = None;
        for (srv, r) in servers.iter().zip(results) {
            match r {
                Ok(hubs) => all.extend(hubs),
                Err(e) if srv.id == server_id => home_error = Some(e),
                Err(e) => log::warn!("home rows for {}: {e}", srv.name),
            }
        }
        if let Some(e) = home_error.filter(|_| all.is_empty()) {
            return Err(e.into());
        }
        let order: Vec<&str> = servers.iter().map(|s| s.id.as_str()).collect();
        let arranged = plex::arrange_home(&all, &order, &settings);
        let prefs = self.card_prefs();
        let find = |id: &str| servers.iter().find(|s| s.id == id);
        let cards = |picked: Vec<(&str, &Item)>| {
            picked
                .into_iter()
                .filter_map(|(id, it)| Some(card(find(id)?, it, false, &prefs)))
                .collect()
        };
        let mut titles = HashSet::new();
        Ok(Home {
            hero: cards(plex::pick_hero(&arranged)),
            suggestions: cards(plex::pick_suggestions(&arranged)),
            rows: arranged
                .iter()
                .filter(|(h, source)| titles.insert((h.hub.title.as_str(), *source)))
                .filter_map(|(h, source)| {
                    let mut row = rows(find(&h.server)?, std::slice::from_ref(&h.hub), &prefs);
                    for r in &mut row {
                        r.source = source.to_string();
                    }
                    Some(row)
                })
                .flatten()
                .collect(),
        })
    }

    pub fn refresh_continue(&self, server_id: String, cached: bool) {
        if lock(&self.settings).server_hidden(&server_id) {
            lock(&self.continuing).remove(&server_id);
            return;
        }
        let Ok(srv) = self.server(&server_id) else {
            return;
        };
        match srv.continue_watching(&self.ctx(cached)) {
            Ok(mut hub) => {
                let settings = lock(&self.settings);
                hub.metadata
                    .retain(|it| !settings.item_hidden(&server_id, it));
                drop(settings);
                lock(&self.continuing).insert(server_id, hub);
            }
            Err(_) if !cached && plex::is_down(&server_id) => {
                lock(&self.continuing).remove(&server_id);
            }
            Err(_) => {}
        }
    }

    pub fn continue_row(&self, home_id: String) -> Option<Row> {
        let servers = lock(&self.account).all_servers();
        let continuing = lock(&self.continuing);
        let none = Hub::default();
        let prefs = self.card_prefs();
        let row = plex::continue_row(
            &home_id,
            continuing.get(&home_id).unwrap_or(&none),
            servers
                .iter()
                .filter_map(|s| Some((s.id.as_str(), &continuing.get(&s.id)?.metadata[..]))),
            &prefs,
        )?;
        Some(Row {
            server: home_id.clone(),
            source: String::new(),
            key: row.key.to_owned(),
            title: row.title.to_owned(),
            resume: true,
            wide: row.wide,
            more: row.more,
            cards: row
                .items
                .iter()
                .filter_map(|&(id, it)| {
                    let srv = servers.iter().find(|s| s.id == id)?;
                    Some(card(srv, it, row.wide, &prefs))
                })
                .collect(),
        })
    }

    pub fn library_hubs(
        &self,
        server_id: String,
        key: String,
        movies: bool,
        cached: bool,
    ) -> R<Vec<Row>> {
        let srv = self.server(&server_id)?;
        let ctx = self.ctx(cached);
        Ok(rows(
            &srv,
            &srv.section_hubs(
                &ctx,
                &key,
                if movies {
                    ItemKind::Movie
                } else {
                    ItemKind::Show
                },
            )?,
            &self.card_prefs(),
        ))
    }

    pub fn hub_list(&self, server_id: String, key: String) -> R<HubList> {
        let srv = self.server(&server_id)?;
        let items = srv.hub_items(&Ctx::new(self.client.clone(), Source::Live), &key)?;
        let prefs = self.card_prefs();
        Ok(HubList {
            cards: items
                .iter()
                .map(|it| card(&srv, it, false, &prefs))
                .collect(),
            sorts: hub_sorts(&items, &key),
            initial: plex::initial_sort(&key),
        })
    }

    pub fn libraries(&self, cached: bool) -> Vec<Section> {
        let servers = self.active_servers();
        let ctx = self.ctx(cached);
        let fetched: Vec<(String, Vec<Section>)> = std::thread::scope(|s| {
            let jobs: Vec<_> = servers
                .iter()
                .map(|srv| (srv, s.spawn(|| srv.sections(&ctx))))
                .collect();
            jobs.into_iter()
                .filter_map(|(srv, job)| {
                    let dirs = job
                        .join()
                        .ok()?
                        .inspect_err(|e| log::warn!("sections for {}: {e}", srv.name))
                        .ok()?;
                    let sections = dirs.into_iter().map(|d| Section {
                        id: library_key(&srv.id, &d.key),
                        server: srv.id.clone(),
                        server_name: srv.name.clone(),
                        movies: d.kind == ItemKind::Movie,
                        key: d.key,
                        title: d.title,
                    });
                    Some((srv.id.clone(), sections.collect()))
                })
                .collect()
        });
        let sections: Vec<Section> = {
            let mut known = lock(&self.sections);
            known.retain(|id, _| servers.iter().any(|s| s.id == *id));
            known.extend(fetched);
            servers
                .iter()
                .filter_map(|s| known.get(&s.id))
                .flatten()
                .cloned()
                .collect()
        };
        let save = {
            let mut settings = lock(&self.settings);
            let mut changed = false;
            for srv in &servers {
                let ids = sections.iter().filter(|x| x.server == srv.id);
                changed |= settings.sync_server_hidden(&srv.id, ids.map(|x| x.id.as_str()));
            }
            changed.then(|| settings.save_later())
        };
        if let Some(save) = save {
            save();
        }
        sections
    }

    pub fn library_page(
        &self,
        server_id: String,
        key: String,
        listing: Listing,
        start: u64,
        size: u64,
    ) -> R<LibraryPage> {
        let srv = self.server(&server_id)?;
        let (prefs, list) = {
            let s = lock(&self.settings);
            (s.card_prefs(), s.view_mode == ViewMode::List)
        };
        let ctx = Ctx::new(self.client.clone(), Source::Live);
        let (start, size) = (start as usize, size as usize);
        let (items, total) = match listing {
            Listing::Items { sort } => srv.section_items(&ctx, &key, start, size, sort, list)?,
            Listing::Collections => srv.collections(&ctx, &key, start, size)?,
            Listing::CollectionItems => srv.collection_items(&ctx, &key, start, size, list)?,
            Listing::Watchlist { sort, shows } => srv.watchlist(&ctx, shows, start, size, sort)?,
        };
        Ok(LibraryPage {
            cards: items
                .iter()
                .map(|it| card(&srv, it, false, &prefs))
                .collect(),
            total: total as u64,
        })
    }

    pub fn title_letters(&self, server_id: String, key: String) -> R<Vec<LetterStart>> {
        let srv = self.server(&server_id)?;
        let ctx = Ctx::new(self.client.clone(), Source::Live);
        Ok(srv
            .title_letters(&ctx, &key)?
            .into_iter()
            .map(|(letter, start)| LetterStart {
                letter: letter.into(),
                start: start as u64,
            })
            .collect())
    }

    pub fn detail(&self, server_id: String, key: String, cached: bool) -> R<Detail> {
        let srv = self.server(&server_id)?;
        let ctx = self.ctx(cached);
        let mut it = srv.detail(&ctx, &key)?;
        let mut wanted = None;
        if it.kind == ItemKind::Season && !it.parent_rating_key.is_empty() {
            let show = srv.detail(&ctx, &it.parent_rating_key)?;
            wanted = Some(std::mem::replace(&mut it, show).rating_key);
        }
        let seasons = if it.kind == ItemKind::Show {
            srv.seasons(&ctx, &mut it, self.server(DISCOVER_ID).ok().as_ref())?
        } else {
            Vec::new()
        };
        let summary = detail::summary(&it, server_id != DISCOVER_ID);
        let can_mark_watched = menu::actions(
            &it,
            &menu::Context {
                local: server_id != DISCOVER_ID,
                details: false,
                season: false,
                can_rate: false,
                can_download: false,
                signed_in: lock(&self.account).token.is_some(),
                watchlisted: None,
                continue_watching: false,
            },
        )
        .iter()
        .any(|a| matches!(a, Action::MarkWatched | Action::MarkUnwatched));
        let prefs = self.card_prefs();
        let image =
            |path: &str, w: u32, h: u32| (!path.is_empty()).then(|| srv.image_url(path, w, h));
        Ok(Detail {
            server: server_id,
            key: it.rating_key.clone(),
            kind: it.kind,
            title: it.title.clone(),
            eyebrow: summary.eyebrow,
            logo: image(it.logo(), 880, 300),
            backdrop: image(first(&[&it.art, &it.grandparent_art]), 1920, 1080),
            chips: summary.chips,
            ratings: it
                .rating_labels()
                .into_iter()
                .map(|(source, value)| Rating {
                    source: source.into(),
                    value,
                })
                .collect(),
            genres: it.top_genres().map(str::to_owned).collect(),
            summary: it.summary.clone(),
            play_key: Some(summary.play_key).filter(|k| !k.is_empty()),
            play_label: summary.play_label,
            progress: summary.progress,
            media_line: if it.kind == ItemKind::Show {
                String::new()
            } else {
                it.media_line(0)
            },
            info: summary
                .info
                .into_iter()
                .map(|(label, value)| InfoLine {
                    label: label.into(),
                    value,
                })
                .collect(),
            cast: self.full_cast(&srv, &it),
            extras: it
                .extras()
                .iter()
                .map(|x| Card {
                    subtitle: x.duration.map_or_default(plex::fmt_duration),
                    ..card(&srv, x, true, &prefs)
                })
                .collect(),
            season: detail::pick_season(&it, &seasons, wanted.as_deref()),
            seasons: seasons
                .iter()
                .map(|x| Season {
                    key: x.rating_key.clone(),
                    title: x.title.clone(),
                    image: image(&x.thumb, 300, 450),
                })
                .collect(),
            watched: it.is_watched(),
            can_mark_watched,
            trailer_key: it.trailer().map(str::to_owned),
            photo: None,
            rows: Vec::new(),
            show_key: Some(it.grandparent_rating_key.clone()).filter(|k| !k.is_empty()),
        })
    }

    pub fn person(&self, server_id: String, id: String, name: String, cached: bool) -> R<Detail> {
        let srv = self.server(&server_id)?;
        let ctx = self.ctx(cached);
        let discover = self.server(DISCOVER_ID).ok();
        let servers = self.live_servers();
        let matched: &[Server] = if server_id == DISCOVER_ID {
            &servers
        } else {
            &[]
        };
        let (info, items) = plex::person_page(&srv, &ctx, &id, &name, discover.as_ref(), matched)?;
        let prefs = self.card_prefs();
        let mut keys = HashSet::new();
        let library: Vec<Card> = items
            .iter()
            .filter(|(s, it)| keys.insert((s.as_str(), it.rating_key.as_str())))
            .filter_map(|(s, it)| {
                let owner = servers.iter().chain([&srv]).find(|x| x.id == *s)?;
                Some(card(owner, it, false, &prefs))
            })
            .collect();
        let mut keys = HashSet::new();
        let known_for: Vec<Card> = match &discover {
            Some(d) => info
                .known_for
                .iter()
                .filter(|it| keys.insert(it.rating_key.as_str()))
                .map(|it| card(d, it, false, &prefs))
                .collect(),
            None => Vec::new(),
        };
        let backdrop = library
            .iter()
            .chain(&known_for)
            .find_map(|c| c.backdrop.clone());
        let owner = server_id.clone();
        let row = |title: &str, cards: Vec<Card>| Row {
            server: owner.clone(),
            source: String::new(),
            key: String::new(),
            title: title.into(),
            resume: false,
            wide: false,
            more: false,
            cards,
        };
        Ok(Detail {
            server: server_id,
            key: id,
            kind: ItemKind::Person,
            title: name,
            eyebrow: String::new(),
            logo: None,
            backdrop,
            chips: Vec::new(),
            ratings: Vec::new(),
            genres: Vec::new(),
            summary: info.summary.clone(),
            play_key: None,
            play_label: String::new(),
            progress: 0.,
            media_line: String::new(),
            info: info
                .facts()
                .into_iter()
                .map(|(label, value)| InfoLine {
                    label: label.into(),
                    value,
                })
                .collect(),
            cast: Vec::new(),
            extras: Vec::new(),
            seasons: Vec::new(),
            season: None,
            watched: false,
            can_mark_watched: false,
            trailer_key: None,
            photo: (!info.thumb.is_empty()).then(|| srv.image_url(&info.thumb, 400, 600)),
            rows: [
                row("Media in Library", library),
                row("Known For", known_for),
            ]
            .into_iter()
            .filter(|r| !r.cards.is_empty())
            .collect(),
            show_key: None,
        })
    }

    pub fn episodes(&self, server_id: String, season_key: String, cached: bool) -> R<Vec<Card>> {
        let srv = self.server(&server_id)?;
        let ctx = self.ctx(cached);
        let prefs = self.card_prefs();
        Ok(srv
            .episodes(&ctx, &season_key)?
            .iter()
            .map(|e| Card {
                title: e.episode_title(),
                meta: e.episode_meta(),
                ..card(&srv, e, true, &prefs)
            })
            .collect())
    }

    pub fn episode_steps(
        &self,
        server_id: String,
        show_key: String,
        cached: bool,
    ) -> R<Vec<EpisodeStep>> {
        let srv = self.server(&server_id)?;
        let ctx = self.ctx(cached);
        Ok(detail::all_neighbours(&srv.all_episodes(&ctx, &show_key)?)
            .into_iter()
            .map(|(key, [previous, next])| EpisodeStep {
                key,
                previous,
                next,
            })
            .collect())
    }

    pub fn related(&self, server_id: String, key: String) -> R<Related> {
        let srv = self.server(&server_id)?;
        let it = srv.detail(&self.ctx(true), &key)?;
        let (hubs, show_cast) = srv.detail_rows(&self.ctx(false), &it)?;
        Ok(Related {
            rows: rows(&srv, &hubs, &self.card_prefs()),
            cast: (!show_cast.is_empty()).then(|| merged_cast(&srv, it.cast(), &show_cast)),
        })
    }

    pub fn item_menu(
        &self,
        server_id: String,
        key: String,
        cached: bool,
        watchlisted: bool,
        here: bool,
    ) -> R<ItemMenu> {
        let srv = self.server(&server_id)?;
        let it = srv.metadata(&self.ctx(cached), &key)?;
        let ctx = menu::Context {
            local: server_id != DISCOVER_ID,
            details: !here && it.kind == ItemKind::Episode,
            season: here,
            can_rate: srv.can_rate(),
            can_download: self.downloads.get().is_some(),
            signed_in: lock(&self.account).token.is_some(),
            watchlisted: it.known_watchlisted(&server_id).or(Some(watchlisted)),
            continue_watching: srv.can_remove_next_up()
                && lock(&self.continuing)
                    .get(&server_id)
                    .is_some_and(|h| h.metadata.iter().any(|m| m.rating_key == key)),
        };
        Ok(ItemMenu {
            actions: menu::actions(&it, &ctx),
            trailer_key: it.trailer().map(str::to_owned),
            season_key: (it.kind == ItemKind::Episode).then(|| it.parent_rating_key.clone()),
            stars: menu::stars(&it),
            versions: it
                .media
                .iter()
                .enumerate()
                .map(|(i, m)| InfoLine {
                    label: menu::version_title(i),
                    value: menu::version_label(m),
                })
                .collect(),
            file_info: menu::file_info(&it),
        })
    }

    pub fn on_watchlist(&self, server_id: String, key: String) -> bool {
        let token = lock(&self.account).token.clone();
        let item = self
            .server(&server_id)
            .ok()
            .and_then(|srv| srv.metadata(&self.ctx(true), &key).ok())
            .filter(|it| matches!(it.kind, ItemKind::Movie | ItemKind::Show));
        let (Some(token), Some(it)) = (token, item) else {
            return false;
        };
        it.known_watchlisted(&server_id).unwrap_or_else(|| {
            it.plex_guid()
                .is_some_and(|guid| self.client.watchlisted(&token, guid).unwrap_or(false))
        })
    }

    pub fn menu_action(&self, server_id: String, key: String, action: Action) -> R<String> {
        let srv = self.server(&server_id)?;
        match action {
            Action::MarkWatched | Action::MarkUnwatched => {
                srv.set_watched(&self.client, &key, action == Action::MarkWatched)?;
            }
            Action::ClearProgress => srv.remove_from_continue_watching(&self.client, &key)?,
            Action::AddToWatchlist | Action::RemoveFromWatchlist => {
                let on = action == Action::AddToWatchlist;
                let token = lock(&self.account)
                    .token
                    .clone()
                    .ok_or("Sign in to Plex to use the watchlist")?;
                let it = srv.metadata(&Ctx::new(self.client.clone(), Source::Network), &key)?;
                self.client.set_watchlisted(
                    &token,
                    it.plex_guid().ok_or("This title has no Plex ID")?,
                    on,
                )?;
            }
            Action::FromStart
            | Action::Trailer
            | Action::Rate
            | Action::Versions
            | Action::FileInfo
            | Action::Download
            | Action::Details
            | Action::Season => {
                return Err(PlaivoError::Failed(
                    "This action opens on the device".into(),
                ));
            }
        }
        Ok(action.done().unwrap_or_default().into())
    }

    pub fn rate(&self, server_id: String, key: String, stars: Option<u8>) -> R<()> {
        Ok(self.server(&server_id)?.rate(&self.client, &key, stars)?)
    }

    pub fn server_offline(&self, server_id: String) -> bool {
        plaivo_core::plex::is_down(&server_id)
    }

    pub fn search(&self, query: String) -> Vec<Card> {
        let Some(query) = plaivo_core::search::query(&query) else {
            return Vec::new();
        };
        let mut servers = self.active_servers();
        servers.retain(|s| !plaivo_core::plex::is_down(&s.id));
        let ctx = Ctx::new(self.client.clone(), Source::Live);
        let discover = self.server(DISCOVER_ID).ok();
        let (local, discovered) = std::thread::scope(|s| {
            let discovering = discover
                .as_ref()
                .map(|d| s.spawn(|| self.client.discover_search(query, &d.token)));
            let jobs: Vec<_> = servers
                .iter()
                .map(|srv| (srv, s.spawn(|| srv.search(&ctx, query))))
                .collect();
            let local: Vec<(String, Vec<(Item, f64)>)> = jobs
                .into_iter()
                .filter_map(|(srv, job)| {
                    Some((
                        srv.id.clone(),
                        job.join()
                            .ok()?
                            .inspect_err(|e| log::warn!("search on {}: {e}", srv.name))
                            .ok()?,
                    ))
                })
                .collect();
            let discovered = discovering.and_then(|job| {
                job.join()
                    .ok()?
                    .inspect_err(|e| log::warn!("search on Discover: {e}"))
                    .ok()
            });
            (local, discovered.unwrap_or_default())
        });
        let home = lock(&self.settings).home_server.clone();
        let prefs = self.card_prefs();
        plaivo_core::search::rank(query, &home, local, discovered)
            .into_iter()
            .filter_map(|(id, it)| {
                let srv = servers.iter().chain(&discover).find(|s| s.id == id)?;
                let mut c = card(srv, &it, false, &prefs);
                c.subtitle = plaivo_core::search::result_subtitle(&c.subtitle, &srv.id, &srv.name);
                Some(c)
            })
            .collect()
    }

    pub fn qualities(&self) -> Vec<QualityOption> {
        QUALITIES
            .iter()
            .map(|q| QualityOption {
                kbps: q.kbps,
                label: q.label.into(),
                bitrate: fmt_bitrate(u64::from(q.kbps)),
            })
            .collect()
    }

    pub fn playback(
        &self,
        server_id: String,
        key: String,
        force_transcode: bool,
        version: u32,
        audio_codecs: String,
        tracks: Option<TrackRequest>,
    ) -> R<Playback> {
        if !force_transcode
            && version == 0
            && let Some(p) = self.local_playback(&server_id, &key)
        {
            return Ok(p);
        }
        let srv = self.server(&server_id)?;
        let mut it = resolve_playable(&srv, &Ctx::new(self.client.clone(), Source::Live), &key)?;
        if (version as usize) < it.media.len() {
            it.media.swap(0, version as usize);
        }
        let part = it
            .media
            .first()
            .and_then(|m| m.part.first())
            .ok_or("This item has no playable media")?;
        let media = &it.media[0];
        let quality_kbps =
            lock(&self.settings).quality_for(&library_key(&srv.id, &it.library_section_id));
        let local = lock(&self.settings).languages();
        let token = lock(&self.account).token.clone();
        let languages = prefs::for_server(&self.client, &srv, token.as_deref(), &local);
        let rules = lock(&self.settings).language_rules.clone();
        let rule = prefs::language_rule(&srv.id, &it, &rules);
        let choices = lock(&self.show_tracks).choices(&srv.id, &it);
        let picks = match tracks {
            Some(t) => Picks {
                audio: t.audio.map(|i| i as usize),
                subtitle: t.subtitle.map(|i| i as usize),
            },
            None => prefs::pick_source(media, &languages, rule.as_ref(), &choices),
        };
        let (url, transcode) = srv.stream_url(
            &self.client,
            &it.rating_key,
            media,
            quality_kbps,
            force_transcode,
            &audio_codecs,
            picks,
        );
        let transcoding = transcode.is_some();
        let subtitles = media
            .subtitle_streams()
            .enumerate()
            .filter_map(|(i, st)| {
                let (key, codec) = st.subtitle_file(transcoding)?;
                Some(Subtitle {
                    url: srv.media_url(key),
                    codec: codec.to_owned(),
                    title: st.display_title.clone(),
                    language: st.language_code.clone(),
                    forced: st.forced,
                    stream: i as u32,
                    detail: if st.is_external_subtitle() {
                        external_label(st.score)
                    } else {
                        String::new()
                    },
                })
            })
            .collect();
        let subtitle_streams = media
            .subtitle_streams()
            .enumerate()
            .map(|(i, st)| SourceSubtitle {
                label: st.subtitle_label(i),
                detail: st.transcode_subtitle_detail(),
                source_key: (!st.source_key.is_empty()).then(|| st.source_key.clone()),
                track: st.into(),
                embedded: st.key.is_empty(),
                burns: st.subtitle_file(true).is_none(),
            })
            .collect();
        let transcode_label = transcode.as_ref().map_or_default(|t| {
            format!(
                "{} · {}",
                t.quality.label,
                fmt_bitrate(u64::from(t.quality.kbps))
            )
        });
        let file = part
            .file
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned();
        let as_u32 = |i: Option<usize>| i.map(|i| i as u32);
        Ok(Playback {
            transcode_audio: as_u32(transcode.as_ref().and_then(|t| t.audio)),
            burned_subtitle: as_u32(transcode.as_ref().and_then(|t| t.burn)),
            subtitle_pick: as_u32(picks.subtitle),
            subtitle_streams,
            subtitle_search_language: srv
                .can_search_subtitles()
                .then(|| prefs::subtitle_search_language(&languages.subtitles).to_owned()),
            ..self.playback_for(
                &srv.id,
                &it,
                url,
                file,
                subtitles,
                transcode.map(|t| t.session),
                transcode_label,
                languages,
                rule,
                choices,
                quality_kbps,
            )
        })
    }

    pub fn search_subtitles(
        &self,
        server_id: String,
        key: String,
        language: String,
    ) -> R<Vec<FoundSubtitle>> {
        let found = self
            .server(&server_id)?
            .search_subtitles(&self.client, &key, &language)?;
        Ok(found
            .into_iter()
            .map(|result| FoundSubtitle {
                label: result.label().to_owned(),
                detail: result.detail(),
                result,
            })
            .collect())
    }

    pub fn download_subtitle(
        &self,
        server_id: String,
        key: String,
        version: u32,
        result: SubtitleResult,
        language: String,
    ) -> R<Option<u32>> {
        let srv = self.server(&server_id)?;
        let it = srv.metadata(&Ctx::new(self.client.clone(), Source::Live), &key)?;
        let media = it
            .media
            .get(version as usize)
            .or(it.media.first())
            .ok_or("This item has no playable media")?;
        let added = srv.download_subtitle(&self.client, &key, media, &result, &language)?;
        Ok(added.map(|(i, _)| i as u32))
    }

    pub fn remember_audio(&self, server_id: String, show_key: String, track: TrackInfo) {
        self.edit_choices(&server_id, &show_key, |c| c.audio = Some(track));
    }

    pub fn remember_subtitle(&self, server_id: String, show_key: String, track: Option<TrackInfo>) {
        let choice = track.map_or(SubtitleChoice::Off, SubtitleChoice::Track);
        self.edit_choices(&server_id, &show_key, |c| c.subtitle = Some(choice));
    }

    pub fn account_languages(&self) -> R<Option<LanguagePrefs>> {
        let account = lock(&self.account);
        let (token, jellyfin) = (account.token.clone(), account.jellyfin.clone());
        drop(account);
        Ok(prefs::account(&self.client, token.as_deref(), &jellyfin)?)
    }

    pub fn set_account_languages(&self, languages: LanguagePrefs) -> R<()> {
        let account = lock(&self.account);
        let (token, jellyfin) = (account.token.clone(), account.jellyfin.clone());
        drop(account);
        Ok(prefs::save(
            &self.client,
            token.as_deref(),
            &jellyfin,
            &languages,
            prefs::next_generation(),
        )?)
    }

    pub fn queue(&self, server_id: String, show_key: String) -> R<Vec<Card>> {
        let prefs = self.card_prefs();
        let online = self.server(&server_id).and_then(|srv| {
            Ok(srv
                .all_episodes(&Ctx::new(self.client.clone(), Source::Live), &show_key)?
                .iter()
                .map(|it| card(&srv, it, true, &prefs))
                .collect())
        });
        let Some(d) = self.downloads.get().filter(|_| online.is_err()) else {
            return online;
        };
        let mut episodes: Vec<Item> = d
            .library()
            .into_iter()
            .filter(|(s, it)| *s == server_id && it.grandparent_rating_key == show_key)
            .map(|(_, it)| it)
            .collect();
        episodes.sort_by_key(|it| (it.parent_index, it.index));
        Ok(episodes
            .iter()
            .map(|it| offline_card(d, &server_id, it, true, &prefs))
            .collect())
    }

    pub fn stop_transcode(&self, server_id: String, session: String) {
        if let Ok(srv) = self.server(&server_id) {
            srv.stop_transcode(&self.client, &session);
        }
    }

    pub fn release_transcode(
        &self,
        server_id: String,
        key: String,
        time_ms: u64,
        duration_ms: u64,
        session: String,
    ) {
        if let Ok(srv) = self.server(&server_id) {
            srv.release_transcode(&self.client, &key, time_ms, duration_ms, &session);
        }
    }

    pub fn report(
        &self,
        server_id: String,
        key: String,
        state: PlayState,
        time_ms: u64,
        duration_ms: u64,
        transcode_session: Option<String>,
    ) -> Option<String> {
        self.scrobble(&server_id, &key, state, time_ms, duration_ms);
        let timeline = self
            .server(&server_id)
            .map_or(plex::Timeline::Unsent, |srv| {
                srv.timeline(
                    &self.client,
                    &key,
                    state,
                    time_ms,
                    duration_ms,
                    transcode_session.as_deref(),
                )
            });
        if let Some(d) = self.downloads.get()
            && d.local(&server_id, &key).is_some()
        {
            d.record_progress(
                &server_id,
                &key,
                state,
                time_ms,
                duration_ms,
                timeline.is_sent(),
            );
        }
        timeline.into_termination()
    }

    pub fn tracker_status(&self, service: Service) -> Status {
        self.trackers.status(service)
    }

    pub fn set_tracker_scrobble(&self, service: Service, on: bool) {
        self.trackers.set_scrobble(service, on);
    }

    pub fn trakt_progress(&self) -> bool {
        self.trackers.trakt_progress()
    }

    pub fn set_trakt_progress(&self, on: bool) {
        self.trackers.set_trakt_progress(on);
    }

    pub fn tracker_sign_out(&self, service: Service) {
        self.trackers.sign_out(service);
    }

    pub fn begin_tracker_sign_in(&self, service: Service) -> R<TrackerSignIn> {
        let s = self.trackers.begin_sign_in(service)?;
        let (qr_size, qr) = qr(&s.url)?;
        Ok(TrackerSignIn {
            url: s.url.clone(),
            user_code: s.user_code.clone(),
            qr_size,
            qr,
            interval_secs: s.interval_secs,
            expires_in_secs: s.expires_in_secs,
            session: Arc::new(TrackerSession {
                trackers: self.trackers.clone(),
                sign_in: Mutex::new(s),
            }),
        })
    }

    pub fn start_downloads(&self, root: String, listener: Box<dyn DownloadListener>) {
        if self.downloads.get().is_some() {
            return;
        }
        if self
            .downloads
            .set(Downloads::new(
                root.into(),
                self.client.clone(),
                move || listener.changed(),
            ))
            .is_err()
        {
            return;
        }
        self.sync_download_servers();
        let auto_remove = lock(&self.settings).auto_remove_watched;
        self.with_downloads(|d| d.set_auto_remove_watched(auto_remove));
    }

    pub fn downloads(&self) -> Vec<Download> {
        let Some(d) = self.downloads.get() else {
            return Vec::new();
        };
        d.snapshot()
            .into_iter()
            .map(
                |plaivo_core::downloads::Listed { entry: e, can_run }| Download {
                    state: match e.state {
                        State::Queued => DownloadState::Queued,
                        State::Downloading => DownloadState::Downloading,
                        State::Paused => DownloadState::Paused,
                        State::Failed => DownloadState::Failed,
                        State::Done => DownloadState::Done,
                    },
                    server: e.server,
                    key: e.key,
                    kind: e.kind,
                    title: e.title,
                    subtitle: e.subtitle,
                    bytes: e.bytes,
                    total: e.total,
                    error: e.error,
                    watched: e.watched,
                    can_run,
                },
            )
            .collect()
    }

    pub fn download(&self, server_id: String, key: String, scope: DownloadScope) -> R<()> {
        let d = self.downloads.get().ok_or("Downloads are not ready yet")?;
        let srv = self.server(&server_id)?;
        let cx = Ctx::new(self.client.clone(), Source::Live);
        let it = srv.metadata(&cx, &key)?;
        let it = match download_parent(&scope, &it) {
            None => it,
            Some(k) if k.is_empty() => {
                return Err("This item has no season or show to download".into());
            }
            Some(k) => srv.metadata(&cx, k)?,
        };
        d.enqueue(&srv, &it);
        Ok(())
    }

    pub fn pause_download(&self, server_id: String, key: String) {
        self.with_downloads(|d| d.pause(&server_id, &key));
    }

    pub fn resume_download(&self, server_id: String, key: String) {
        self.with_downloads(|d| d.resume(&server_id, &key));
    }

    pub fn remove_download(&self, server_id: String, key: String) {
        self.with_downloads(|d| d.remove(&server_id, &key));
    }

    pub fn pause_all_downloads(&self) {
        self.with_downloads(Downloads::pause_all);
    }

    pub fn resume_all_downloads(&self) {
        self.with_downloads(Downloads::resume_all);
    }

    pub fn find_owned(&self, server_id: String, key: String) -> R<Option<Card>> {
        if server_id != DISCOVER_ID {
            return Ok(None);
        }
        let discover = self.server(DISCOVER_ID)?;
        let it = discover
            .metadata(&Ctx::new(self.client.clone(), Source::Cache), &key)
            .or_else(|_| {
                discover.metadata(&Ctx::new(self.client.clone(), Source::Network), &key)
            })?;
        let servers = self.live_servers();
        let prefs = self.card_prefs();
        Ok(
            plaivo_core::watch_together::find_owned(&it, &servers, &self.client).and_then(
                |(id, local)| {
                    let srv = servers.iter().find(|s| s.id == id)?;
                    Some(card(srv, &local, false, &prefs))
                },
            ),
        )
    }

    pub fn offline_library(&self) -> Vec<Card> {
        let Some(d) = self.downloads.get() else {
            return Vec::new();
        };
        let mut items = d.library();
        items.sort_by_cached_key(|(_, it)| {
            (it.card_text().0.to_lowercase(), it.parent_index, it.index)
        });
        let prefs = self.card_prefs();
        items
            .iter()
            .map(|(server, it)| offline_card(d, server, it, false, &prefs))
            .collect()
    }
}

#[uniffi::export]
pub fn library_sorts() -> Vec<SortOption> {
    SORTS
        .into_iter()
        .map(|sort| SortOption {
            sort,
            label: sort.label().into(),
        })
        .collect()
}

#[uniffi::export]
pub fn watchlist_sort() -> Sort {
    WATCHLIST_SORT
}

#[uniffi::export]
pub fn grid_columns(width: f32, card: f32, gap: f32) -> i32 {
    plaivo_core::grid_columns(width, card, gap)
}

fn secs(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

#[uniffi::export]
pub fn seek_cancels_auto_skip(marker: SkipMarker, position_ms: u64) -> bool {
    plaivo_core::settings::seek_cancels_auto_skip(
        secs(position_ms),
        secs(marker.start_ms),
        secs(marker.end_ms),
        secs(marker.auto_at_ms),
    )
}

#[uniffi::export]
pub fn skip_button_shown(position_ms: u64, start_ms: u64, end_ms: u64) -> bool {
    plaivo_core::settings::skip_button_shown(secs(position_ms), secs(start_ms), secs(end_ms))
}

#[uniffi::export]
pub fn auto_skip_notice_shown(
    position_ms: u64,
    notice_at_ms: u64,
    auto_at_ms: u64,
    end_ms: u64,
) -> bool {
    plaivo_core::settings::auto_skip_notice_shown(
        secs(position_ms),
        secs(notice_at_ms),
        secs(auto_at_ms),
        secs(end_ms),
    )
}

#[uniffi::export]
pub fn auto_skip_due(position_ms: u64, auto_at_ms: u64, end_ms: u64) -> bool {
    plaivo_core::settings::auto_skip_due(secs(position_ms), secs(auto_at_ms), secs(end_ms))
}

#[uniffi::export]
pub fn fmt_bitrate(kbps: u64) -> String {
    plex::fmt_bitrate(kbps)
}

#[uniffi::export]
pub fn quality_label(kbps: u32, original: Option<String>) -> String {
    plex::quality_label(kbps, original.as_deref())
}

#[uniffi::export]
pub fn playback_speeds() -> Vec<f64> {
    plex::SPEEDS.to_vec()
}

#[uniffi::export]
pub fn speed_label(speed: f64) -> String {
    plex::speed_label(speed)
}

#[uniffi::export]
pub fn channel_layout(channels: u32) -> String {
    plex::channel_layout(channels)
}

#[uniffi::export]
pub fn service_label(service: Service) -> String {
    service.name().into()
}

#[uniffi::export]
pub fn tracker_status_label(status: Status) -> String {
    status.label().into()
}

#[uniffi::export]
pub fn sign_in_failure_label(failure: SignInFailure) -> String {
    failure.message()
}

#[uniffi::export]
pub fn discover_id() -> String {
    DISCOVER_ID.into()
}

#[uniffi::export]
pub fn remember_search(mut settings: Settings, query: String) -> Settings {
    settings.remember_search(&query);
    settings
}

#[uniffi::export]
pub fn set_playback_quality(mut settings: Settings, library: String, kbps: u32) -> Settings {
    settings.set_quality_for(&library, kbps);
    settings
}

#[uniffi::export]
pub fn hide_library(
    mut settings: Settings,
    server: String,
    libraries: Vec<String>,
    id: String,
    hidden: bool,
) -> Settings {
    settings.set_library_hidden(&id, hidden);
    settings.sync_server_hidden(&server, libraries.iter().map(String::as_str));
    settings
}

#[uniffi::export]
pub fn server_summary(
    settings: Settings,
    server: String,
    libraries: Vec<String>,
    loading: bool,
) -> String {
    let libraries: Vec<&str> = libraries.iter().map(String::as_str).collect();
    settings.server_summary(&server, &libraries, loading)
}

#[uniffi::export]
pub fn hide_server(mut settings: Settings, server: String, hidden: bool) -> Settings {
    settings.set_server_hidden(&server, hidden);
    settings
}

#[uniffi::export]
pub fn move_library(
    mut settings: Settings,
    arranged: Vec<String>,
    id: String,
    step: i32,
) -> Settings {
    settings.move_library(&arranged, &id, step as isize);
    settings
}

#[uniffi::export]
pub fn pick_tracks(
    audio: Vec<TrackInfo>,
    text: Vec<TrackInfo>,
    languages: LanguagePrefs,
    rule: Option<LanguageRule>,
    choices: TrackChoices,
) -> TrackPick {
    let (a, t) = prefs::pick_with(&audio, &text, &languages, rule.as_ref(), &choices);
    TrackPick {
        audio: a.map(|i| i as u32),
        text: t.map(|i| i as u32),
    }
}

#[uniffi::export]
pub fn languages() -> Vec<Language> {
    LANGUAGES
        .iter()
        .map(|(name, codes)| Language {
            code: codes[0].into(),
            name: (*name).into(),
        })
        .collect()
}

#[uniffi::export]
pub fn subtitle_search_languages() -> Vec<Language> {
    prefs::subtitle_search_languages()
        .map(|(name, code)| Language {
            code: code.into(),
            name: name.into(),
        })
        .collect()
}

#[uniffi::export]
pub fn language_name(code: String) -> String {
    prefs::language_name(&code)
}

#[uniffi::export]
pub fn subtitle_mode_label(mode: SubtitleMode) -> String {
    mode.label().into()
}

#[uniffi::export]
pub fn skip_mode_label(mode: SkipMode) -> String {
    mode.label().into()
}

#[uniffi::export]
pub fn theme_label(theme: Theme) -> String {
    theme.label().into()
}

#[uniffi::export]
pub fn view_mode_label(mode: ViewMode) -> String {
    mode.label().into()
}

#[uniffi::export]
pub fn grid_spacing_label(spacing: GridSpacing) -> String {
    spacing.label().into()
}

#[uniffi::export]
pub fn episode_poster_label(poster: EpisodePoster) -> String {
    poster.label().into()
}

#[uniffi::export]
pub fn scale_label(scale: Scale) -> String {
    scale.label().into()
}

#[uniffi::export]
pub fn next_scale(scale: Scale) -> Scale {
    scale.next()
}

#[uniffi::export]
pub fn density_labels() -> Vec<String> {
    DENSITY_LABELS.iter().map(|&l| l.into()).collect()
}

#[uniffi::export]
pub fn default_settings() -> Settings {
    Settings::default()
}

#[uniffi::export]
pub fn setting_steps() -> SettingSteps {
    SettingSteps {
        countdown: COUNTDOWN_STEPS,
        seek_small: SEEK_SMALL_STEPS,
        seek_large: SEEK_LARGE_STEPS,
        skip_delay_max: SKIP_DELAY_MAX,
        subtitle_size: SUBTITLE_SIZE_STEPS,
        subtitle_background: SUBTITLE_BACKGROUND_STEPS,
        subtitle_lift: SUBTITLE_LIFT_STEPS,
    }
}

#[uniffi::export]
pub fn subtitle_colors() -> Vec<SubtitleColor> {
    SUBTITLE_COLORS
        .iter()
        .map(|(hex, name)| SubtitleColor {
            hex: (*hex).into(),
            name: (*name).into(),
        })
        .collect()
}

#[uniffi::export]
pub fn card_scale(density: u32) -> f32 {
    Settings {
        density,
        ..Default::default()
    }
    .card_scale()
}

#[uniffi::export]
pub fn list_poster_width(density: u32) -> f32 {
    Settings {
        density,
        ..Default::default()
    }
    .list_poster_width()
}

#[uniffi::export]
pub fn list_summary_lines(density: u32) -> u32 {
    Settings {
        density,
        ..Default::default()
    }
    .list_summary_lines()
}

fn hub_sorts(items: &[Item], key: &str) -> Vec<HubSort> {
    plex::hub_sorts(items, key)
        .into_iter()
        .map(|(sort, label)| {
            let mut sorted: Vec<&Item> = items.iter().collect();
            if let Some(sort) = sort {
                plex::sort_items(&mut sorted, sort);
            }
            let order = sorted
                .iter()
                .map(|it| {
                    items
                        .iter()
                        .position(|x| std::ptr::eq(x, *it))
                        .unwrap_or_default() as u32
                })
                .collect();
            HubSort {
                sort,
                label: label.into(),
                order,
            }
        })
        .collect()
}

// Kotlin's lazy lists key rows by title and cards by key, and crash on duplicates.
fn rows(srv: &Server, hubs: &[Hub], prefs: &CardPrefs) -> Vec<Row> {
    let mut titles = HashSet::new();
    hubs.iter()
        .filter(|h| titles.insert(h.title.as_str()))
        .map(|h| {
            let wide = prefs.wide_hub(h);
            let mut keys = HashSet::new();
            Row {
                server: srv.id.clone(),
                source: String::new(),
                key: h.key.clone(),
                title: h.title.clone(),
                resume: h.is_continue(),
                wide,
                more: h.more,
                cards: h
                    .metadata
                    .iter()
                    .filter(|it| keys.insert(it.rating_key.as_str()))
                    .map(|it| card(srv, it, wide, prefs))
                    .collect(),
            }
        })
        .collect()
}

fn download_parent<'a>(scope: &DownloadScope, it: &'a Item) -> Option<&'a String> {
    match (scope, it.kind) {
        (DownloadScope::Item, _)
        | (DownloadScope::Season, ItemKind::Season)
        | (DownloadScope::Show, ItemKind::Show) => None,
        (DownloadScope::Season, _) | (DownloadScope::Show, ItemKind::Season) => {
            Some(&it.parent_rating_key)
        }
        (DownloadScope::Show, _) => Some(&it.grandparent_rating_key),
    }
}

fn qr(text: &str) -> R<(u32, Vec<bool>)> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).map_err(|e| format!("QR code: {e}"))?;
    let size = qr.size();
    Ok((
        size as u32,
        (0..size)
            .flat_map(|y| (0..size).map(move |x| (x, y)))
            .map(|(x, y)| qr.get_module(x, y))
            .collect(),
    ))
}

fn apply_log_level(settings: &Settings) {
    log::set_max_level(if settings.debug_logging {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    });
}

impl Plaivo {
    fn add_jellyfin(&self, srv: Server) {
        log::info!("jellyfin: signed in to {} as {}", srv.name, srv.user);
        let mut account = lock(&self.account);
        let (c, token, jellyfin, added) = (
            self.client.clone(),
            account.token.clone(),
            account.jellyfin.clone(),
            srv.clone(),
        );
        account.add_jellyfin(srv);
        let save = account.save_later();
        drop(account);
        save();
        self.sync_download_servers();
        std::thread::spawn(move || {
            if let Err(e) = prefs::share_with_new_server(&c, token.as_deref(), &jellyfin, &added) {
                log::warn!("language preferences to {}: {e}", added.name);
            }
        });
    }

    fn scrobble(&self, server: &str, key: &str, state: PlayState, time_ms: u64, duration_ms: u64) {
        let id = (server.to_owned(), key.to_owned());
        let active = Service::ALL
            .into_iter()
            .map(|s| self.trackers.status(s))
            .any(|s| s.signed_in && s.scrobble);
        let media = if active {
            self.tracked_media(&id)
        } else {
            None
        };
        if state == PlayState::Stopped {
            lock(&self.tracked).remove(&id);
        }
        if let Some(media) = media {
            self.trackers
                .on_progress(&media, state, time_ms, duration_ms);
        }
    }

    fn full_cast(&self, srv: &Server, it: &Item) -> Vec<CastMember> {
        let show_key = &it.grandparent_rating_key;
        let show = (it.kind == ItemKind::Episode && !show_key.is_empty())
            .then(|| srv.detail(&self.ctx(true), show_key).ok())
            .flatten();
        match show {
            Some(show) => merged_cast(srv, it.cast(), show.cast()),
            None => cast_members(srv, it.cast()),
        }
    }

    fn tracked_media(&self, id: &ItemKey) -> Option<Media> {
        let (mut media, show) = lock(&self.tracked).get(id)?.clone();
        if let Some(show) = show {
            media.show_ids = self
                .server(&id.0)
                .ok()
                .and_then(|srv| {
                    self.trackers
                        .show_ids(&self.client, &srv, self.downloads.get(), &show)
                })
                .unwrap_or_default();
            if let Some(entry) = lock(&self.tracked).get_mut(id) {
                *entry = (media.clone(), None);
            }
        }
        Some(media)
    }

    fn edit_choices(&self, server: &str, show: &str, edit: impl FnOnce(&mut TrackChoices)) {
        let save = {
            let mut tracks = lock(&self.show_tracks);
            edit(tracks.choices_mut(server, show));
            tracks.save_later()
        };
        save();
    }

    fn sync_download_servers(&self) {
        let servers = lock(&self.account).all_servers();
        self.with_downloads(|d| d.set_servers(&servers));
    }

    fn with_downloads(&self, f: impl FnOnce(&Downloads)) {
        if let Some(d) = self.downloads.get() {
            f(d);
        }
    }

    fn local_playback(&self, server: &str, key: &str) -> Option<Playback> {
        let d = self.downloads.get()?;
        let local = d.local(server, key)?;
        let it = d.item(server, key)?;
        let subtitles = local
            .subtitles
            .iter()
            .enumerate()
            .map(|(i, (path, st))| Subtitle {
                url: file_url(path),
                codec: st.codec.clone(),
                title: st.display_title.clone(),
                language: st.language_code.clone(),
                forced: st.forced,
                stream: i as u32,
                detail: external_label(st.score),
            })
            .collect();
        let languages = lock(&self.settings).languages();
        let file = local
            .file
            .file_name()
            .map_or_default(|f| f.to_string_lossy().into_owned());
        log::info!("playing {key} from the downloaded file");
        let (rules, quality_kbps) = {
            let s = lock(&self.settings);
            let library = library_key(server, &it.library_section_id);
            (s.language_rules.clone(), s.quality_for(&library))
        };
        let rule = prefs::language_rule(server, &it, &rules);
        Some(self.playback_for(
            server,
            &it,
            file_url(&local.file),
            file,
            subtitles,
            None,
            String::new(),
            languages,
            rule,
            lock(&self.show_tracks).choices(server, &it),
            quality_kbps,
        ))
    }

    #[expect(clippy::too_many_arguments)]
    fn playback_for(
        &self,
        server: &str,
        it: &Item,
        url: String,
        file: String,
        subtitles: Vec<Subtitle>,
        transcode_session: Option<String>,
        transcode_label: String,
        languages: LanguagePrefs,
        language_rule: Option<LanguageRule>,
        track_choices: TrackChoices,
        quality_kbps: u32,
    ) -> Playback {
        let (title, subtitle) = it.card_text();
        let start_ms = it.resume_ms().unwrap_or(0);
        let settings = lock(&self.settings);
        let markers = it
            .marker
            .iter()
            .filter_map(|m| {
                let labels = m.kind.labels()?;
                let start = m.start_time_offset as f64 / 1000.0;
                let at = settings.auto_skip_at(m.kind, start);
                Some(SkipMarker {
                    kind: m.kind,
                    mode: settings.skip_mode(m.kind),
                    auto_at_ms: (at * 1000.0) as u64,
                    notice_at_ms: (auto_skip_notice_at(start, at) * 1000.0) as u64,
                    label: labels.skip.into(),
                    skipping_label: labels.skipping.into(),
                    skipped_label: labels.skipped.into(),
                    start_ms: m.start_time_offset,
                    end_ms: m.end_time_offset,
                })
            })
            .collect();
        drop(settings);
        if let Some(m) = Media::for_item(it) {
            let show = (!m.movie && !it.grandparent_rating_key.is_empty())
                .then(|| it.grandparent_rating_key.clone());
            lock(&self.tracked).insert((server.to_owned(), it.rating_key.clone()), (m, show));
        }
        let media = it.media.first();
        Playback {
            url,
            server: server.to_owned(),
            key: it.rating_key.clone(),
            title,
            subtitle,
            start_ms,
            duration_ms: it.duration.unwrap_or(0),
            subtitles,
            markers,
            show_key: (it.kind == ItemKind::Episode && !it.grandparent_rating_key.is_empty())
                .then(|| it.grandparent_rating_key.clone()),
            file,
            container: media.map_or_default(|m| m.container.clone()),
            bitrate_kbps: media.and_then(|m| m.bitrate).unwrap_or(0),
            source: join(&[
                media.and_then(|m| m.bitrate).map_or_default(fmt_bitrate),
                media.map_or_default(|m| plex::fmt_resolution(&m.video_resolution)),
            ]),
            transcode_session,
            transcode_label,
            audio_streams: media.map_or_default(|m| {
                m.audio_streams()
                    .enumerate()
                    .map(|(i, s)| SourceAudio {
                        label: s.track_label(i),
                        track: s.into(),
                    })
                    .collect()
            }),
            transcode_audio: None,
            subtitle_streams: Vec::new(),
            burned_subtitle: None,
            subtitle_pick: None,
            subtitle_search_language: None,
            languages,
            language_rule,
            track_choices,
            library: library_key(server, &it.library_section_id),
            quality_kbps,
        }
    }

    fn ctx(&self, cached: bool) -> Ctx {
        let source = if cached {
            Source::Cache
        } else {
            Source::Network
        };
        Ctx::new(self.client.clone(), source)
    }

    fn server(&self, id: &str) -> R<Server> {
        let account = lock(&self.account);
        if id == DISCOVER_ID {
            return Ok(self.client.discover(
                account
                    .token
                    .as_deref()
                    .ok_or("Sign in to Plex to use the watchlist")?,
            ));
        }
        account
            .server(id)
            .cloned()
            .ok_or_else(|| "Unknown server".into())
    }
}

#[cfg(target_os = "android")]
mod logcat {
    use log::{Level, LevelFilter, Log, Metadata, Record};
    use std::ffi::{CString, c_char, c_int};

    #[link(name = "log")]
    // SAFETY: matches __android_log_write in android/log.h.
    unsafe extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    struct Logcat;

    impl Log for Logcat {
        fn enabled(&self, m: &Metadata) -> bool {
            m.level() <= log::max_level()
        }

        fn log(&self, r: &Record) {
            let prio = match r.level() {
                Level::Error => 6,
                Level::Warn => 5,
                Level::Info => 4,
                Level::Debug => 3,
                Level::Trace => 2,
            };
            if let Ok(text) = CString::new(plaivo_core::redact(&r.args().to_string())) {
                // SAFETY: both strings are NUL-terminated and outlive the call.
                unsafe { __android_log_write(prio, c"Plaivo".as_ptr(), text.as_ptr()) };
            }
        }

        fn flush(&self) {}
    }

    pub fn init() {
        if log::set_logger(&Logcat).is_ok() {
            log::set_max_level(LevelFilter::Info);
        }
    }
}

mod licenses {
    include!(concat!(env!("OUT_DIR"), "/licenses.rs"));
}

#[derive(uniffi::Record)]
pub struct RustLicense {
    pub name: String,
    pub version: String,
    pub license: String,
}

#[uniffi::export]
pub fn rust_licenses() -> Vec<RustLicense> {
    licenses::LICENSES
        .iter()
        .map(|l| RustLicense {
            name: l.name.into(),
            version: l.version.into(),
            license: l.license.into(),
        })
        .collect()
}

#[uniffi::export]
pub fn rust_license_text(index: u32) -> String {
    licenses::LICENSES
        .get(index as usize)
        .map_or_default(|l| l.parts().collect::<Vec<_>>().join("\n\n"))
}

#[cfg(test)]
mod tests {
    // `store::set_dirs` only takes effect once per process, so every core here shares a folder and may load another test's files.
    fn signed_out_core() -> std::sync::Arc<super::Plaivo> {
        let dir = std::env::temp_dir().join("plaivo-ffi-tests");
        let core = super::Plaivo::new(
            dir.join("config").display().to_string(),
            dir.join("cache").display().to_string(),
        );
        *super::lock(&core.account) = super::Account::default();
        *super::lock(&core.settings) = super::Settings::default();
        *super::lock(&core.show_tracks) = super::ShowTracks::default();
        core
    }

    #[test]
    fn rows_drop_duplicate_titles_and_cards() {
        use super::{Hub, Item, Server, Settings, rows};
        let item = |key: &str| Item {
            rating_key: key.into(),
            ..Default::default()
        };
        let hub = |title: &str, keys: &[&str]| Hub {
            title: title.into(),
            metadata: keys.iter().map(|k| item(k)).collect(),
            ..Default::default()
        };
        let hubs = [
            hub("A", &["1", "2", "1"]),
            hub("B", &["1"]),
            hub("A", &["3"]),
        ];
        let out = rows(&Server::default(), &hubs, &Settings::default().card_prefs());
        let shape: Vec<_> = out
            .iter()
            .map(|r| {
                (
                    r.title.as_str(),
                    r.cards.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(shape, [("A", vec!["1", "2"]), ("B", vec!["1"])]);
    }

    #[test]
    fn download_scope_picks_the_season_or_show() {
        use super::{DownloadScope as S, Item, ItemKind, download_parent};
        let episode = Item {
            kind: ItemKind::Episode,
            parent_rating_key: "s".into(),
            grandparent_rating_key: "g".into(),
            ..Default::default()
        };
        let season = Item {
            kind: ItemKind::Season,
            parent_rating_key: "g".into(),
            ..Default::default()
        };
        assert_eq!(download_parent(&S::Item, &episode), None);
        assert_eq!(
            download_parent(&S::Season, &episode).map(String::as_str),
            Some("s")
        );
        assert_eq!(
            download_parent(&S::Show, &episode).map(String::as_str),
            Some("g")
        );
        assert_eq!(download_parent(&S::Season, &season), None);
        assert_eq!(
            download_parent(&S::Show, &season).map(String::as_str),
            Some("g")
        );
    }

    #[test]
    fn show_ids_fall_back_once_then_track_until_stopped_and_sign_out_forgets() {
        use super::{Media, PlayState, lock};
        let core = signed_out_core();
        let id = ("nowhere".to_owned(), "1".to_owned());
        let episode = Media {
            season: Some(1),
            episode: Some(2),
            ..Default::default()
        };
        lock(&core.tracked).insert(id.clone(), (episode.clone(), Some("show".into())));
        assert_eq!(core.tracked_media(&id), Some(episode.clone()));
        assert_eq!(lock(&core.tracked).get(&id).unwrap().1, None);
        core.scrobble("nowhere", "1", PlayState::Stopped, 0, 1000);
        assert!(lock(&core.tracked).is_empty());
        lock(&core.tracked).insert(id, (episode, None));
        lock(&core.account).token = Some("t".into());
        lock(&core.settings).home_server = "p1".into();
        let sam = super::PlexUser {
            id: "a1b2".into(),
            name: "Sam".into(),
            thumb: None,
        };
        *lock(&core.plex_user) = Some(("t".into(), sam.clone()));
        assert_eq!(core.plex_user(), Some(sam));
        core.sign_out();
        assert!(core.plex_user().is_none());
        assert!(
            !core.signed_in()
                && core.settings().home_server.is_empty()
                && lock(&core.tracked).is_empty()
        );
        lock(&core.account)
            .jellyfin
            .push(plaivo_core::plex::Server {
                id: "j1".into(),
                backend: plaivo_core::plex::Backend::Jellyfin,
                ..Default::default()
            });
        lock(&core.settings).home_server = "j1".into();
        core.sign_out();
        assert_eq!(core.settings().home_server, "j1");
    }

    #[test]
    fn signing_in_again_keeps_the_account_unless_the_user_changed() {
        use super::lock;
        let core = signed_out_core();
        let user = |id: &str| super::PlexUser {
            id: id.into(),
            name: id.into(),
            thumb: None,
        };
        core.signed_in_as("expired".into(), user("sam"));
        lock(&core.account).servers = vec![super::Server {
            id: "p1".into(),
            ..Default::default()
        }];
        lock(&core.settings).home_server = "p1".into();

        core.signed_in_as("new".into(), user("sam"));
        assert_eq!(lock(&core.account).token.as_deref(), Some("new"));
        assert_eq!(core.servers().len(), 1);
        assert_eq!(core.settings().home_server, "p1");

        core.signed_in_as("other".into(), user("alex"));
        assert_eq!(lock(&core.account).token.as_deref(), Some("other"));
        assert!(core.servers().is_empty() && core.settings().home_server.is_empty());
        assert_eq!(core.plex_user(), Some(user("alex")));
    }

    #[test]
    fn discover_needs_a_plex_sign_in() {
        use super::{DISCOVER_ID, lock};
        let core = signed_out_core();
        assert!(core.server(DISCOVER_ID).is_err());
        lock(&core.account).token = Some("t".into());
        let discover = core.server(DISCOVER_ID).unwrap();
        assert_eq!(
            (discover.id.as_str(), discover.token.as_str()),
            (DISCOVER_ID, "t")
        );
        assert!(core.find_owned("p1".into(), "1".into()).unwrap().is_none());
    }

    #[test]
    fn set_settings_hides_and_unhides_an_unlisted_server() {
        use super::{Section, hide_server, lock};
        let core = signed_out_core();
        lock(&core.sections).insert(
            "listed".into(),
            vec![Section {
                id: "listed/1".into(),
                server: "listed".into(),
                server_name: String::new(),
                key: "1".into(),
                title: String::new(),
                movies: true,
            }],
        );
        core.set_settings(hide_server(core.settings(), "off".into(), true));
        assert!(core.settings().server_hidden("off"));
        core.set_settings(hide_server(core.settings(), "listed".into(), true));
        assert!(core.settings().library_hidden("listed/1"));
        core.set_settings(hide_server(core.settings(), "off".into(), false));
        assert!(!core.settings().server_hidden("off") && core.settings().server_hidden("listed"));
    }

    #[test]
    fn libraries_keep_an_unreachable_servers_last_sections() {
        use super::{Section, lock};
        let core = signed_out_core();
        lock(&core.account).servers.push(plaivo_core::plex::Server {
            id: "p1".into(),
            uri: "http://127.0.0.1:9".into(),
            ..Default::default()
        });
        let section = |server: &str| Section {
            id: format!("{server}/1"),
            server: server.into(),
            server_name: String::new(),
            key: "1".into(),
            title: String::new(),
            movies: true,
        };
        lock(&core.sections).insert("p1".into(), vec![section("p1")]);
        lock(&core.sections).insert("gone".into(), vec![section("gone")]);
        let listed = core.libraries(false);
        assert_eq!(
            listed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["p1/1"]
        );
        assert!(!lock(&core.sections).contains_key("gone"));
    }

    #[test]
    fn hub_sorts_give_card_orders() {
        use super::{Item, Sort, hub_sorts};
        let items = [
            Item {
                title: "b".into(),
                ..Default::default()
            },
            Item {
                title: "a".into(),
                added_at: Some(1),
                ..Default::default()
            },
        ];
        let sorts = hub_sorts(&items, "/hubs/x");
        let order = |sort: Option<Sort>| {
            sorts
                .iter()
                .find(|s| s.sort == sort)
                .map(|s| s.order.clone())
        };
        assert_eq!(order(None), Some(vec![0, 1]));
        assert_eq!(order(Some(Sort::Title)), Some(vec![1, 0]));
        assert_eq!(order(Some(Sort::Added)), Some(vec![1, 0]));
        assert!(
            hub_sorts(&items[..1], "/hubs/x")
                .iter()
                .all(|s| s.sort != Some(Sort::Added))
        );
    }

    #[test]
    fn license_list_matches_cargo_tree() {
        super::licenses::assert_matches_cargo_tree("plaivo-ffi");
    }
}
