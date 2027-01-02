use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::settings::{CardPrefs, Settings, library_key};
use crate::trackers::PlayState;
use crate::{first, jellyfin, join, store, watch_together};

pub type R<T> = Result<T, String>;

pub(crate) const PRODUCT: &str = "Plaivo";
const PLEX_TV: &str = "https://plex.tv/api/v2";
pub const DISCOVER_ID: &str = "discover";
const LIST_TRIM: &str = "&excludeElements=Media,Role,Director,Writer,Producer,Genre,Country";
const DISCOVER_URI: &str = "https://discover.provider.plex.tv";
const SUBTITLE_POLL: Duration = Duration::from_millis(1500);
const SUBTITLE_POLL_TRIES: usize = 10;

#[derive(Clone)]
pub struct Client {
    pub(crate) agent: ureq::Agent,
    pub client_id: Arc<str>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Plex,
    Jellyfin,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Server {
    pub name: String,
    pub id: String,
    pub uri: String,
    pub token: String,
    #[serde(default)]
    pub owned: bool,
    #[serde(default)]
    pub backend: Backend,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub user: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Cache,
    Network,
    Live,
}

pub struct Ctx {
    pub client: Client,
    source: Source,
    changed: AtomicBool,
}

impl Ctx {
    pub fn new(client: Client, source: Source) -> Self {
        Self {
            client,
            source,
            changed: AtomicBool::new(false),
        }
    }

    pub fn has_changed(&self) -> bool {
        self.changed.load(Ordering::Relaxed)
    }
}

#[derive(Deserialize)]
pub struct Pin {
    pub id: u64,
    pub code: String,
    #[serde(rename = "authToken")]
    pub auth_token: Option<String>,
    #[serde(rename = "expiresIn")]
    pub expires_in: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Resource {
    pub name: String,
    pub client_identifier: String,
    pub provides: String,
    pub access_token: Option<String>,
    pub owned: bool,
    pub connections: Vec<Connection>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Connection {
    pub uri: String,
    pub local: bool,
    pub relay: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Envelope<T: Default> {
    media_container: T,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Timeline {
    Unsent,
    Sent,
    Terminated(String),
}

impl Timeline {
    pub fn is_sent(&self) -> bool {
        match self {
            Self::Sent | Self::Terminated(_) => true,
            Self::Unsent => false,
        }
    }

    pub fn into_termination(self) -> Option<String> {
        match self {
            Self::Terminated(text) => Some(text),
            Self::Unsent | Self::Sent => None,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Termination {
    termination_code: Option<serde_json::Value>,
    termination_text: String,
}

fn termination(body: &[u8]) -> Option<String> {
    let t = serde_json::from_slice::<Envelope<Termination>>(body)
        .ok()?
        .media_container;
    if !t.termination_text.is_empty() {
        return Some(t.termination_text);
    }
    t.termination_code
        .map(|_| "The server owner stopped this playback.".into())
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Container {
    #[serde(rename = "Metadata")]
    pub metadata: Vec<Item>,
    #[serde(rename = "Directory")]
    pub directory: Vec<Directory>,
    #[serde(rename = "Hub")]
    pub hub: Vec<Hub>,
    #[serde(rename = "SearchResult")]
    pub search_result: Vec<SearchHit>,
    #[serde(rename = "SearchResults")]
    pub search_results: Vec<SearchGroup>,
    #[serde(rename = "totalSize")]
    pub total_size: Option<usize>,
    pub size: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SearchHit {
    pub score: Option<f64>,
    #[serde(rename = "Metadata")]
    pub metadata: Option<Item>,
    #[serde(rename = "Directory")]
    pub directory: Option<Directory>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SearchGroup {
    #[serde(rename = "SearchResult")]
    pub search_result: Vec<SearchHit>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Directory {
    #[serde(deserialize_with = "flex_string")]
    pub id: String,
    pub key: String,
    pub title: String,
    pub tag: String,
    #[serde(rename = "tagKey")]
    pub tag_key: String,
    pub thumb: String,
    #[serde(rename = "type")]
    pub kind: ItemKind,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct PersonInfo {
    pub thumb: String,
    pub summary: String,
    #[serde(rename = "bornAt")]
    pub born: String,
    #[serde(rename = "diedAt")]
    pub died: String,
    #[serde(rename = "birthPlace")]
    pub birthplace: String,
    #[serde(skip)]
    pub known_for: Vec<Item>,
}

impl PersonInfo {
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        [
            ("Born", &self.born),
            ("Died", &self.died),
            ("Birthplace", &self.birthplace),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k, v.clone()))
        .collect()
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct People {
    #[serde(rename = "Metadata")]
    metadata: Vec<PersonInfo>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Hub {
    pub title: String,
    pub key: String,
    #[serde(rename = "hubIdentifier")]
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ItemKind,
    #[serde(rename = "Metadata")]
    pub metadata: Vec<Item>,
    #[serde(deserialize_with = "flex_bool")]
    pub more: bool,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub rating_key: String,
    pub guid: String,
    #[serde(rename = "type")]
    pub kind: ItemKind,
    pub title: String,
    pub parent_title: String,
    pub grandparent_title: String,
    pub parent_rating_key: String,
    pub grandparent_rating_key: String,
    pub parent_guid: String,
    pub grandparent_guid: String,
    pub parent_index: Option<i64>,
    pub index: Option<i64>,
    pub year: Option<i64>,
    pub summary: String,
    pub tagline: String,
    pub content_rating: String,
    pub audience_rating: Option<f64>,
    pub thumb: String,
    pub art: String,
    pub parent_thumb: String,
    pub grandparent_thumb: String,
    pub grandparent_art: String,
    pub duration: Option<u64>,
    pub view_offset: Option<u64>,
    pub view_count: Option<u64>,
    pub leaf_count: Option<u64>,
    pub viewed_leaf_count: Option<u64>,
    pub child_count: Option<u64>,
    pub studio: String,
    pub originally_available_at: String,
    pub is_continuing_series: Option<bool>,
    pub next_episode_originally_available_at: String,
    pub added_at: Option<i64>,
    pub last_viewed_at: Option<i64>,
    pub user_rating: Option<f64>,
    #[serde(rename = "watchlistedAt", deserialize_with = "present")]
    pub watchlisted: bool,
    #[serde(rename = "librarySectionID", deserialize_with = "flex_string")]
    pub library_section_id: String,
    pub primary_extra_key: String,
    pub subtype: String,
    #[serde(rename = "Role")]
    pub role: Vec<Person>,
    #[serde(rename = "Director")]
    pub director: Vec<Tag>,
    #[serde(rename = "Writer")]
    pub writer: Vec<Tag>,
    #[serde(rename = "Rating")]
    pub ratings: Vec<Rating>,
    #[serde(rename = "Image")]
    pub images: Vec<Image>,
    #[serde(rename = "Extras")]
    pub extras: Option<MetadataList>,
    #[serde(rename = "Children", skip_serializing)]
    pub children: MetadataList,
    #[serde(rename = "OnDeck")]
    pub on_deck: Option<Box<OnDeck>>,
    #[serde(rename = "Related", skip_serializing)]
    pub related: RelatedHubs,
    #[serde(rename = "Genre")]
    pub genre: Vec<Tag>,
    #[serde(rename = "Guid")]
    pub guids: Vec<Guid>,
    #[serde(rename = "Media")]
    pub media: Vec<Media>,
    #[serde(rename = "Marker")]
    pub marker: Vec<Marker>,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Movie,
    Show,
    Season,
    Episode,
    Clip,
    Mixed,
    Person,
    Collection,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum MarkerKind {
    Intro,
    Credits,
    Commercial,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkipLabels {
    pub skip: &'static str,
    pub skipping: &'static str,
    pub skipped: &'static str,
}

impl MarkerKind {
    pub fn labels(self) -> Option<SkipLabels> {
        let (skip, skipping, skipped) = match self {
            MarkerKind::Intro => ("Skip Intro", "Skipping Intro", "Skipped Intro"),
            MarkerKind::Credits => ("Skip Credits", "Skipping Credits", "Skipped Credits"),
            MarkerKind::Commercial => ("Skip Ad", "Skipping Ad", "Skipped Ad"),
            MarkerKind::Other => return None,
        };
        Some(SkipLabels {
            skip,
            skipping,
            skipped,
        })
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Marker {
    #[serde(rename = "type")]
    pub kind: MarkerKind,
    pub start_time_offset: u64,
    pub end_time_offset: u64,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct RelatedHubs {
    #[serde(rename = "Hub")]
    pub hub: Vec<Hub>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct OnDeck {
    #[serde(rename = "Metadata")]
    pub metadata: Option<Item>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Tag {
    pub tag: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Person {
    #[serde(deserialize_with = "flex_string")]
    pub id: String,
    pub tag: String,
    pub role: String,
    pub thumb: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Rating {
    pub image: String,
    pub value: f64,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleResult {
    pub key: String,
    pub source_key: String,
    pub codec: String,
    pub language_code: String,
    pub language: String,
    pub provider_title: String,
    pub display_title: String,
    pub title: String,
    #[serde(deserialize_with = "flex_bool")]
    pub hearing_impaired: bool,
    #[serde(deserialize_with = "flex_bool")]
    pub perfect_match: bool,
    #[serde(deserialize_with = "flex_bool")]
    pub forced: bool,
    #[serde(deserialize_with = "flex_f64")]
    pub score: Option<f64>,
}

impl SubtitleResult {
    pub fn label(&self) -> &str {
        first(&[&self.title, &self.display_title])
    }

    pub fn detail(&self) -> String {
        let tag = |on: bool, label: &str| if on { label.to_owned() } else { String::new() };
        join(&[
            self.provider_title.clone(),
            self.score.map_or_default(score_label),
            tag(self.perfect_match, "Perfect match"),
            tag(self.hearing_impaired, "SDH"),
            tag(self.forced, "Forced"),
        ])
    }
}

fn score_label(score: f64) -> String {
    format!("Score {score:.0}")
}

pub fn external_label(score: Option<f64>) -> String {
    score.map_or_else(
        || "External".into(),
        |s| format!("External ({})", score_label(s)),
    )
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SubtitleResults {
    #[serde(rename = "Stream")]
    stream: Vec<SubtitleResult>,
}

fn flex_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Bool(b) => b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.),
        serde_json::Value::String(s) => matches!(s.as_str(), "1" | "true"),
        _ => false,
    })
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| true)
}

fn flex_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    })
}

fn flex_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.parse().ok(),
        _ => None,
    })
}

fn flex_f64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.parse().ok(),
        _ => None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RatingSource {
    Imdb,
    Critics,
    Audience,
    Tmdb,
    Stars,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Image {
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct MetadataList {
    #[serde(rename = "Metadata")]
    pub metadata: Vec<Item>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Guid {
    pub id: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Media {
    pub bitrate: Option<u64>,
    pub height: Option<u64>,
    pub container: String,
    pub video_codec: String,
    pub video_resolution: String,
    pub video_dynamic_range: String,
    pub audio_codec: String,
    pub audio_channels: Option<u32>,
    #[serde(skip)]
    pub source_id: String,
    #[serde(rename = "Part")]
    pub part: Vec<Part>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Part {
    #[serde(deserialize_with = "flex_u64")]
    pub id: Option<u64>,
    pub key: String,
    pub file: String,
    #[serde(rename = "Stream")]
    pub stream: Vec<Stream>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Stream {
    #[serde(deserialize_with = "flex_u64")]
    pub id: Option<u64>,
    pub stream_type: StreamKind,
    pub index: Option<u32>,
    pub key: String,
    pub codec: String,
    pub language_code: String,
    pub title: String,
    pub display_title: String,
    pub extended_display_title: String,
    pub forced: bool,
    pub selected: bool,
    pub extract_key: String,
    pub source_key: String,
    #[serde(deserialize_with = "flex_f64")]
    pub score: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(from = "u8", into = "u8")]
pub enum StreamKind {
    #[default]
    Other,
    Video,
    Audio,
    Subtitle,
}

impl From<u8> for StreamKind {
    fn from(n: u8) -> Self {
        match n {
            1 => Self::Video,
            2 => Self::Audio,
            3 => Self::Subtitle,
            _ => Self::Other,
        }
    }
}

impl From<StreamKind> for u8 {
    fn from(k: StreamKind) -> Self {
        match k {
            StreamKind::Other => 0,
            StreamKind::Video => 1,
            StreamKind::Audio => 2,
            StreamKind::Subtitle => 3,
        }
    }
}

impl Stream {
    pub fn is_external_subtitle(&self) -> bool {
        self.stream_type == StreamKind::Subtitle && !self.key.is_empty()
    }

    pub fn track_label(&self, position: usize) -> String {
        match crate::first(&[
            &self.extended_display_title,
            &self.display_title,
            &self.language_code,
        ]) {
            "" => format!("Track {}", position + 1),
            l => l.to_owned(),
        }
    }

    pub fn subtitle_label(&self, position: usize) -> String {
        if self.score.is_some() {
            self.display_title.clone()
        } else {
            self.track_label(position)
        }
    }

    pub fn transcode_subtitle_detail(&self) -> String {
        if self.subtitle_file(true).is_none() {
            "Burned in".into()
        } else if self.score.is_some() {
            external_label(self.score)
        } else {
            String::new()
        }
    }

    pub fn subtitle_file(&self, transcoding: bool) -> Option<(&str, &str)> {
        match self.stream_type {
            StreamKind::Subtitle if !self.key.is_empty() => Some((&self.key, &self.codec)),
            StreamKind::Subtitle if transcoding && !self.extract_key.is_empty() => {
                let format = self.extract_key.rsplit_once('.').map_or("", |(_, ext)| ext);
                Some((&self.extract_key, format))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Picks {
    pub audio: Option<usize>,
    pub subtitle: Option<usize>,
}

pub struct Transcode {
    pub quality: &'static Quality,
    pub session: String,
    pub audio: Option<usize>,
    pub burn: Option<usize>,
}

impl Part {
    fn subtitle_missing_from(&self, known: &[&str]) -> Option<(usize, &Stream)> {
        self.stream
            .iter()
            .filter(|s| s.stream_type == StreamKind::Subtitle)
            .enumerate()
            .find(|(_, s)| s.is_external_subtitle() && !known.contains(&s.key.as_str()))
    }
}

impl Media {
    fn streams_of(&self, stream_type: StreamKind) -> impl Iterator<Item = &Stream> {
        self.part
            .first()
            .into_iter()
            .flat_map(|p| &p.stream)
            .filter(move |s| s.stream_type == stream_type)
    }

    pub fn audio_streams(&self) -> impl Iterator<Item = &Stream> {
        self.streams_of(StreamKind::Audio)
    }

    pub fn subtitle_streams(&self) -> impl Iterator<Item = &Stream> {
        self.streams_of(StreamKind::Subtitle)
    }

    pub fn downloaded_subtitle(&self, result: &SubtitleResult) -> Option<usize> {
        self.subtitle_streams()
            .position(|s| !s.source_key.is_empty() && s.source_key == result.source_key)
    }
}

impl Hub {
    pub fn is_continue(&self) -> bool {
        let id = self.id.to_ascii_lowercase();
        id.contains("continue") || id.contains("ondeck") || id.contains("inprogress")
    }

    pub fn is_wide(&self) -> bool {
        matches!(
            self.kind,
            ItemKind::Episode | ItemKind::Clip | ItemKind::Mixed
        ) || self.is_continue()
    }
}

impl Item {
    pub fn into_show(self) -> Item {
        let (key, guid, title, thumb, art) = match self.kind {
            ItemKind::Episode => (
                self.grandparent_rating_key,
                self.grandparent_guid,
                self.grandparent_title,
                self.grandparent_thumb,
                self.grandparent_art,
            ),
            ItemKind::Season => (
                self.parent_rating_key,
                self.parent_guid,
                self.parent_title,
                self.parent_thumb,
                self.art,
            ),
            _ => return self,
        };
        Item {
            rating_key: key,
            guid,
            kind: ItemKind::Show,
            title,
            thumb,
            art,
            ..Default::default()
        }
    }

    pub fn is_watched(&self) -> bool {
        match self.leaf_count {
            Some(n) => n > 0 && self.viewed_leaf_count == Some(n),
            None => self.view_count.unwrap_or(0) > 0,
        }
    }

    pub fn progress(&self) -> f32 {
        match (self.view_offset, self.duration) {
            (Some(o), Some(d)) if d > 0 => (o as f32 / d as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    pub fn resume_ms(&self) -> Option<u64> {
        self.view_offset
            .filter(|&o| o > 5_000 && self.progress() < 0.95)
    }

    pub fn time_left(&self) -> Option<String> {
        let (offset, duration) = (self.view_offset?, self.duration?);
        let left = duration.saturating_sub(offset);
        (self.progress() > 0. && left >= 60_000).then(|| format!("{} left", fmt_duration(left)))
    }

    pub fn unwatched_count(&self) -> u64 {
        self.leaf_count
            .unwrap_or(0)
            .saturating_sub(self.viewed_leaf_count.unwrap_or(0))
    }

    pub fn card_text(&self) -> (String, String) {
        match self.kind {
            ItemKind::Episode => (
                self.grandparent_title.clone(),
                join(&[self.episode_label(), self.title.clone()]),
            ),
            ItemKind::Season => (self.title.clone(), self.parent_title.clone()),
            _ => (
                self.title.clone(),
                self.year.map_or_default(|y| y.to_string()),
            ),
        }
    }

    pub fn card_art(&self, wide: bool) -> &str {
        match (wide, self.kind) {
            (true, ItemKind::Episode) => first(&[&self.thumb, &self.art]),
            (true, _) => first(&[&self.art, &self.grandparent_art, &self.thumb]),
            (false, ItemKind::Episode) => {
                first(&[&self.grandparent_thumb, &self.parent_thumb, &self.thumb])
            }
            (false, _) => first(&[&self.thumb, &self.parent_thumb]),
        }
    }

    pub fn logo(&self) -> &str {
        self.images
            .iter()
            .find(|i| i.kind == "clearLogo")
            .map_or("", |i| i.url.as_str())
    }

    pub fn extras(&self) -> &[Item] {
        self.extras.as_ref().map_or(&[], |e| &e.metadata)
    }

    pub fn trailer(&self) -> Option<&str> {
        self.primary_extra_key
            .rsplit('/')
            .next()
            .filter(|k| !k.is_empty())
            .or_else(|| {
                self.extras()
                    .iter()
                    .find(|x| x.subtype == "trailer")
                    .map(|x| x.rating_key.as_str())
            })
    }

    pub fn rating_labels(&self) -> Vec<(RatingSource, String)> {
        let labels: Vec<(RatingSource, String)> = self
            .ratings
            .iter()
            .filter_map(|r| {
                let (source, kind) = r.image.split_once("://")?;
                Some(match (source, kind) {
                    ("imdb", _) => (RatingSource::Imdb, format!("{:.1}", r.value)),
                    ("rottentomatoes", "image.rating.ripe" | "image.rating.rotten") => {
                        (RatingSource::Critics, format!("{:.0}%", r.value * 10.))
                    }
                    ("rottentomatoes", _) => {
                        (RatingSource::Audience, format!("{:.0}%", r.value * 10.))
                    }
                    ("themoviedb", _) => (RatingSource::Tmdb, format!("{:.0}%", r.value * 10.)),
                    _ => return None,
                })
            })
            .collect();
        if labels.is_empty() {
            self.audience_rating
                .map(|r| (RatingSource::Stars, format!("{r:.1}")))
                .into_iter()
                .collect()
        } else {
            labels
        }
    }

    pub fn audio_label(&self) -> String {
        let Some(m) = self.media.first() else {
            return String::new();
        };
        let channels = match m.audio_channels {
            Some(1) => "1.0",
            Some(2) => "2.0",
            Some(6) => "5.1",
            Some(8) => "7.1",
            _ => "",
        };
        [m.audio_codec.to_ascii_uppercase().as_str(), channels]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn media_line(&self, version: usize) -> String {
        let Some(m) = self.media.get(version).or(self.media.first()) else {
            return String::new();
        };
        let pick = |t| {
            m.streams_of(t)
                .min_by_key(|s| !s.selected)
                .map_or_default(|s| s.display_title.clone())
        };
        join(&[
            fmt_resolution(&m.video_resolution),
            m.video_codec.to_ascii_uppercase(),
            m.video_dynamic_range.clone(),
            pick(StreamKind::Audio),
            pick(StreamKind::Subtitle),
        ])
    }

    pub fn known_watchlisted(&self, server: &str) -> Option<bool> {
        (server == DISCOVER_ID).then_some(self.watchlisted)
    }

    pub fn plex_guid(&self) -> Option<&str> {
        self.guid
            .strip_prefix("plex://")
            .and_then(|g| g.rsplit('/').next())
            .filter(|id| !id.is_empty())
    }

    fn rating_label(&self) -> String {
        self.audience_rating.map_or_default(|r| format!("★ {r:.1}"))
    }

    fn year_label(&self) -> String {
        self.year.map_or_default(|y| y.to_string())
    }

    pub fn meta_line(&self) -> String {
        let kind = match self.kind {
            ItemKind::Movie => "Movie",
            ItemKind::Show => "TV Show",
            _ => "",
        };
        join(&[
            kind.into(),
            self.rating_label(),
            self.content_rating.clone(),
            self.year_label(),
        ])
    }

    pub fn list_meta(&self) -> String {
        join(&[
            self.content_rating.clone(),
            self.year_label(),
            self.duration.map_or_default(fmt_duration),
            self.rating_label(),
        ])
    }

    pub fn episode_title(&self) -> String {
        format!("{}. {}", self.index.unwrap_or(0), self.title)
    }

    pub fn episode_meta(&self) -> String {
        join(&[
            self.duration.map_or_default(fmt_duration),
            self.originally_available_at.clone(),
        ])
    }

    pub fn cast(&self) -> &[Person] {
        &self.role[..self.role.len().min(40)]
    }

    pub fn top_genres(&self) -> impl Iterator<Item = &str> {
        self.genre.iter().take(4).map(|t| t.tag.as_str())
    }

    pub fn episode_label(&self) -> String {
        match (self.parent_index, self.index) {
            (Some(s), Some(e)) => format!("S{s} · E{e}"),
            (None, Some(e)) => format!("E{e}"),
            _ => String::new(),
        }
    }
}

fn next_child(children: &[Item]) -> Option<&Item> {
    let regular = || {
        children
            .iter()
            .filter(|i| i.kind != ItemKind::Season || i.index != Some(0))
    };
    regular()
        .find(|i| !i.is_watched())
        .or_else(|| regular().next())
        .or(children.first())
}

pub fn resolve_playable(srv: &Server, cx: &Ctx, key: &str) -> R<Item> {
    let mut key = key.to_owned();
    for _ in 0..4 {
        let it = srv.metadata(cx, &key)?;
        if srv.id == DISCOVER_ID && it.kind != ItemKind::Clip {
            return Err("This title isn't in any of your libraries.".into());
        }
        match it.kind {
            ItemKind::Show
                if it
                    .on_deck
                    .as_ref()
                    .and_then(|d| d.metadata.as_ref())
                    .is_some() =>
            {
                key = it.on_deck.unwrap().metadata.unwrap().rating_key;
            }
            ItemKind::Show | ItemKind::Season => {
                let children = if it.kind == ItemKind::Show {
                    srv.show_seasons(cx, &key)?
                } else {
                    srv.episodes(cx, &key)?
                };
                key.clone_from(&next_child(&children).ok_or("Nothing to play")?.rating_key);
            }
            _ if srv.id == DISCOVER_ID => return Ok(srv.single_variant(cx, it)),
            _ => return Ok(it),
        }
    }
    Err("Nothing to play".into())
}

fn best_variant(master: &str) -> Option<&str> {
    let mut lines = master.lines();
    let mut best: Option<(u64, &str)> = None;
    while let Some(line) = lines.next() {
        let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") else {
            continue;
        };
        let Some(uri) = lines.next().map(str::trim) else {
            break;
        };
        if !attrs.contains("RESOLUTION=") || !uri.starts_with("https://") {
            continue;
        }
        let bandwidth = attrs
            .split(',')
            .find_map(|a| a.strip_prefix("BANDWIDTH=")?.parse().ok())
            .unwrap_or(0);
        if best.is_none_or(|(b, _)| bandwidth > b) {
            best = Some((bandwidth, uri));
        }
    }
    best.map(|(_, uri)| uri)
}

static DOWN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

pub const HUB_MAX: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sort {
    Title,
    Added,
    Released,
    Rating,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Sort::Title => "Title",
            Sort::Added => "Recently added",
            Sort::Released => "Release date",
            Sort::Rating => "Rating",
        }
    }

    fn plex_param(self) -> &'static str {
        match self {
            Sort::Title => "titleSort",
            Sort::Added => "addedAt:desc",
            Sort::Released => "originallyAvailableAt:desc",
            Sort::Rating => "audienceRating:desc",
        }
    }
}

pub const SORTS: [Sort; 4] = [Sort::Title, Sort::Added, Sort::Released, Sort::Rating];

pub(crate) const JUMP_LETTERS: &str = "#ABCDEFGHIJKLMNOPQRSTUVWXYZ";

#[derive(Deserialize, Default)]
#[serde(default)]
struct FirstCharacters {
    #[serde(rename = "Directory")]
    groups: Vec<FirstCharacter>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct FirstCharacter {
    title: String,
    size: usize,
}

fn titles_before(groups: &[FirstCharacter], letter: char) -> usize {
    if !letter.is_ascii_alphabetic() {
        return 0;
    }
    groups
        .iter()
        .filter(|g| {
            let first = g.title.chars().next();
            first == Some('#')
                || first.is_some_and(|c| c.is_ascii_alphabetic() && c.to_ascii_uppercase() < letter)
        })
        .map(|g| g.size)
        .sum()
}

pub const WATCHLIST_SORT: Sort = Sort::Added;

fn watchlist_path(shows: bool, sort: Sort) -> String {
    let kind = if shows { 2 } else { 1 };
    let sort = match sort {
        Sort::Added => "watchlistedAt:desc",
        s => s.plex_param(),
    };
    format!("/library/sections/watchlist/all?type={kind}&sort={sort}&includeGuids=1")
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct User {
    uuid: String,
    friendly_name: String,
    title: String,
    username: String,
    thumb: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlexUser {
    pub id: String,
    pub name: String,
    pub thumb: Option<String>,
}

impl From<User> for PlexUser {
    fn from(u: User) -> Self {
        Self {
            name: first(&[&u.friendly_name, &u.title, &u.username]).to_owned(),
            id: u.uuid,
            thumb: (!u.thumb.is_empty()).then_some(u.thumb),
        }
    }
}

const HERO_MAX: usize = 6;
const SUGGESTIONS: usize = 40;

fn pick_titles<'a>(
    hubs: &[(&'a LibraryHub, &str)],
    max: usize,
    keep: impl Fn(&Item) -> bool,
) -> Vec<(&'a str, &'a Item)> {
    let mut seen = HashSet::new();
    hubs.iter()
        .flat_map(|&(h, _)| h.hub.metadata.iter().map(|it| (h.server.as_str(), it)))
        .filter(|(_, it)| matches!(it.kind, ItemKind::Movie | ItemKind::Show) && keep(it))
        .filter(|&(server, it)| seen.insert((server, it.rating_key.as_str())))
        .take(max)
        .collect()
}

pub fn pick_hero<'a>(hubs: &[(&'a LibraryHub, &str)]) -> Vec<(&'a str, &'a Item)> {
    pick_titles(hubs, HERO_MAX, |it| {
        !first(&[&it.art, &it.grandparent_art]).is_empty()
    })
}

pub fn pick_suggestions<'a>(hubs: &[(&'a LibraryHub, &str)]) -> Vec<(&'a str, &'a Item)> {
    pick_titles(hubs, SUGGESTIONS, |_| true)
}

#[derive(Clone, Default)]
pub struct LibraryHub {
    pub server: String,
    pub server_name: String,
    pub library: String,
    pub hub: Hub,
}

pub fn arrange_home<'a>(
    hubs: &'a [LibraryHub],
    servers: &[&str],
    settings: &Settings,
) -> Vec<(&'a LibraryHub, &'a str)> {
    let mut rows: Vec<&LibraryHub> = hubs
        .iter()
        .filter(|h| servers.contains(&h.server.as_str()) && !settings.library_hidden(&h.library))
        .collect();
    rows.sort_by_key(|h| {
        (
            servers.iter().position(|s| *s == h.server),
            settings.library_rank(&h.library),
        )
    });
    let mixed = rows.iter().any(|h| h.server != rows[0].server);
    rows.into_iter()
        .map(|h| (h, if mixed { h.server_name.as_str() } else { "" }))
        .collect()
}

struct Resume<'a> {
    at: i64,
    server: &'a str,
    it: &'a Item,
    ids: BTreeMap<String, String>,
    title: String,
}

type Rank = (Option<(Option<i64>, Option<i64>)>, bool, Reverse<usize>);

impl<'a> Resume<'a> {
    fn new(at: i64, server: &'a str, it: &'a Item) -> Self {
        let episode = it.kind == ItemKind::Episode;
        Resume {
            at,
            server,
            it,
            ids: watch_together::item_ids(it),
            title: watch_together::title_key(if episode {
                &it.grandparent_title
            } else {
                &it.title
            }),
        }
    }

    fn same(&self, o: &Self) -> bool {
        if self.it.kind != o.it.kind {
            return false;
        }
        let mut common = false;
        for (ns, v) in &self.ids {
            if let Some(w) = o.ids.get(ns) {
                if v.eq_ignore_ascii_case(w) {
                    return true;
                }
                common = true;
            }
        }
        let fallback = if self.it.kind == ItemKind::Episode {
            self.server != o.server
        } else {
            !common && self.it.year.is_some() && self.it.year == o.it.year
        };
        fallback && !self.title.is_empty() && self.title == o.title
    }

    // Furthest episode beats recency: Jellyfin's next-up entries carry no watch date to compare.
    fn rank(&self, pos: usize) -> Rank {
        let it = self.it;
        (
            (it.kind == ItemKind::Episode).then_some((it.parent_index, it.index)),
            it.view_offset.is_some_and(|o| o > 0),
            Reverse(pos),
        )
    }
}

// Keys are clamped to a running minimum so untimed next-up episodes keep their server's order.
pub fn merge_continue<'a>(lists: &[(&'a str, &'a [Item])]) -> Vec<(&'a str, &'a Item)> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for &(server, items) in lists {
        let mut at = items.iter().find_map(|i| i.last_viewed_at).unwrap_or(0);
        for it in items {
            at = it.last_viewed_at.map_or(at, |t| t.min(at));
            if seen.insert((server, it.rating_key.as_str())) {
                all.push(Resume::new(at, server, it));
            }
        }
    }
    all.sort_by_key(|r| Reverse(r.at));
    let all = &all[..];
    let matches = |i: usize| (0..all.len()).filter(move |&j| j != i && all[i].same(&all[j]));
    let mut kept: Vec<(i64, usize)> = (0..all.len())
        .filter(|&i| matches(i).all(|j| all[j].rank(j) < all[i].rank(i)))
        .map(|i| (matches(i).map(|j| all[j].at).fold(all[i].at, i64::max), i))
        .collect();
    kept.sort_by_key(|&(at, i)| (Reverse(at), i));
    kept.into_iter()
        .map(|(_, i)| (all[i].server, all[i].it))
        .collect()
}

pub struct ContinueRow<'a> {
    pub title: &'a str,
    pub key: &'a str,
    pub more: bool,
    pub wide: bool,
    pub items: Vec<(&'a str, &'a Item)>,
}

// The home hub's key only lists its own server, so it is dropped once another server contributes.
pub fn continue_row<'a>(
    home_id: &'a str,
    home: &'a Hub,
    others: impl IntoIterator<Item = (&'a str, &'a [Item])>,
    prefs: &CardPrefs,
) -> Option<ContinueRow<'a>> {
    let lists: Vec<_> = std::iter::once((home_id, &home.metadata[..]))
        .chain(others.into_iter().filter(|&(id, _)| id != home_id))
        .collect();
    let items = merge_continue(&lists);
    if items.is_empty() {
        return None;
    }
    let hub = Some(home).filter(|h| !h.id.is_empty());
    let local = hub.filter(|_| items.iter().all(|&(id, _)| id == home_id));
    Some(ContinueRow {
        title: hub.map_or("Continue Watching", |h| h.title.as_str()),
        key: local.map_or("", |h| h.key.as_str()),
        more: local.is_some_and(|h| h.more),
        wide: hub.is_none_or(|h| prefs.wide_hub(h)),
        items,
    })
}

const TMDB_WIDTHS: [u32; 7] = [92, 154, 185, 342, 500, 780, 1280];

pub fn direct_image_url(path: &str, w: u32) -> String {
    let size = TMDB_WIDTHS
        .into_iter()
        .find(|&s| s >= w)
        .unwrap_or(TMDB_WIDTHS[TMDB_WIDTHS.len() - 1]);
    path.replace("/t/p/original/", &format!("/t/p/w{size}/"))
}

pub fn initial_sort(key: &str) -> Option<Sort> {
    let param = key.split(['?', '&']).find_map(|p| p.strip_prefix("sort="));
    if let Some(sort) = SORTS.into_iter().find(|s| Some(s.plex_param()) == param) {
        return Some(sort);
    }
    (key.starts_with("latest:") || key.to_ascii_lowercase().contains("recentlyadded"))
        .then_some(Sort::Added)
}

pub fn sort_items(items: &mut [&Item], sort: Sort) {
    use std::cmp::Reverse;
    match sort {
        Sort::Title => {
            items
                .sort_by_cached_key(|it| first(&[&it.grandparent_title, &it.title]).to_lowercase());
        }
        Sort::Added => items.sort_by_key(|it| Reverse(it.added_at)),
        Sort::Released => items.sort_by_cached_key(|it| {
            Reverse(if it.originally_available_at.is_empty() {
                it.year.map_or_default(|y| y.to_string())
            } else {
                it.originally_available_at.clone()
            })
        }),
        Sort::Rating => items.sort_by(|a, b| {
            b.audience_rating
                .partial_cmp(&a.audience_rating)
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
    }
}

pub fn hub_sorts(items: &[Item], key: &str) -> Vec<(Option<Sort>, &'static str)> {
    let added =
        items.iter().any(|it| it.added_at.is_some()) || initial_sort(key) == Some(Sort::Added);
    std::iter::once((None, "Default"))
        .chain(
            SORTS
                .into_iter()
                .filter(|&s| s != Sort::Added || added)
                .map(|s| (Some(s), s.label())),
        )
        .collect()
}

pub fn person_everywhere(
    servers: &[Server],
    c: &Ctx,
    name: &str,
    tag_key: &str,
) -> Vec<(String, Item)> {
    let found: Vec<Vec<(String, Item)>> = std::thread::scope(|s| {
        let jobs: Vec<_> = servers
            .iter()
            .map(|srv| {
                s.spawn(move || {
                    let id = srv.find_person(c, name, tag_key).ok().flatten()?;
                    let items = srv.person_items(c, &id, 0, 200, false).ok()?.0;
                    Some(items.into_iter().map(|it| (srv.id.clone(), it)).collect())
                })
            })
            .collect();
        jobs.into_iter()
            .filter_map(|j| j.join().ok().flatten())
            .collect()
    });
    let mut seen = HashSet::new();
    found
        .into_iter()
        .flatten()
        .filter(|(_, it)| seen.insert((it.kind, it.title.to_lowercase(), it.year)))
        .collect()
}

pub fn person_page(
    srv: &Server,
    c: &Ctx,
    id: &str,
    name: &str,
    discover: Option<&Server>,
    servers: &[Server],
) -> R<(PersonInfo, Vec<(String, Item)>)> {
    if srv.id == DISCOVER_ID {
        return Ok(std::thread::scope(|s| {
            let info = s.spawn(|| srv.discover_person(c, id));
            let items = person_everywhere(servers, c, name, id);
            (info.join().unwrap_or_default(), items)
        }));
    }
    let (info, items) = std::thread::scope(|s| {
        let info = s.spawn(|| srv.person(c, id, discover));
        (info.join(), srv.person_items(c, id, 0, 200, false))
    });
    let info = match info {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => {
            log::debug!("person {id}: {e}");
            Default::default()
        }
        Err(_) => Default::default(),
    };
    let items = items?.0.into_iter().map(|it| (srv.id.clone(), it));
    Ok((info, items.collect()))
}

pub fn is_down(server_id: &str) -> bool {
    DOWN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(server_id)
}

pub fn set_down(server_id: &str, down: bool) {
    let mut set = DOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let changed = if down {
        set.insert(server_id.to_owned())
    } else {
        set.remove(server_id)
    };
    if changed {
        log::info!(
            "server {server_id} is {}",
            if down { "offline" } else { "back online" }
        );
    }
}

fn unreachable(e: &ureq::Error) -> bool {
    matches!(
        e,
        ureq::Error::Timeout(_)
            | ureq::Error::ConnectionFailed
            | ureq::Error::HostNotFound
            | ureq::Error::Io(_)
    )
}

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveryError {
    SignInExpired,
    Failed(String),
}

impl std::fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Self::SignInExpired => {
                "Your Plex sign-in has expired. Plaivo can't find your Plex servers until you sign in again."
            }
            Self::Failed(msg) => msg,
        })
    }
}

impl From<ureq::Error> for DiscoveryError {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(401) => Self::SignInExpired,
            e => Self::Failed(err(e)),
        }
    }
}

// ureq returns a connection to the pool only once its body is read to the end.
pub(crate) fn drain(mut r: ureq::http::Response<ureq::Body>) {
    let _ = r.body_mut().read_to_vec();
}

fn percent_encode(s: &str, keep: impl Fn(u8) -> bool) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if keep(b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub(crate) fn encode(s: &str) -> String {
    percent_encode(s, |b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}

fn escape_uri(path: &str) -> String {
    percent_encode(path, |b| {
        b.is_ascii_graphic() && !b"<>\"{}|\\^`".contains(&b)
    })
}

fn watchlisted_in(v: &serde_json::Value) -> bool {
    let state = &v["MediaContainer"]["UserState"];
    let state = state.as_array().and_then(|a| a.first()).unwrap_or(state);
    !state["watchlistedAt"].is_null()
}

pub fn fmt_resolution(r: &str) -> String {
    match r.to_ascii_lowercase().as_str() {
        "" => String::new(),
        "4k" => "4K".into(),
        r if r.chars().all(|c| c.is_ascii_digit()) => format!("{r}p"),
        r if r.ends_with('p') => r.into(),
        r => r.to_uppercase(),
    }
}

pub fn fmt_duration(ms: u64) -> String {
    let m = ms / 60_000;
    match m / 60 {
        0 => format!("{m}m"),
        h => format!("{h}h {}m", m % 60),
    }
}

impl Client {
    pub fn new(client_id: String) -> Self {
        let agent = crate::http()
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(true)
            .max_idle_connections_per_host(12)
            .max_idle_connections(32)
            .build()
            .into();
        Self {
            agent,
            client_id: client_id.into(),
        }
    }

    fn get(
        &self,
        url: &str,
        token: Option<&str>,
    ) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        self.headers(self.agent.get(url), token)
    }

    pub(crate) fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        token: Option<&str>,
    ) -> R<T> {
        self.get(url, token)
            .call()
            .map_err(err)?
            .body_mut()
            .read_json()
            .map_err(err)
    }

    pub(crate) fn put(&self, url: &str, token: Option<&str>) -> R<()> {
        self.headers(self.agent.put(url), token)
            .send_empty()
            .map(drain)
            .map_err(err)
    }

    pub(crate) fn headers<B>(
        &self,
        r: ureq::RequestBuilder<B>,
        token: Option<&str>,
    ) -> ureq::RequestBuilder<B> {
        let mut r = r
            .header("Accept", "application/json")
            .header("X-Plex-Product", PRODUCT)
            .header("X-Plex-Version", env!("CARGO_PKG_VERSION"))
            .header("X-Plex-Client-Identifier", &*self.client_id)
            .header("X-Plex-Platform", std::env::consts::OS)
            .header("X-Plex-Device-Name", PRODUCT);
        if let Some(t) = token {
            r = r.header("X-Plex-Token", t);
        }
        r
    }

    pub fn create_pin(&self, strong: bool) -> R<Pin> {
        self.headers(
            self.agent.post(format!("{PLEX_TV}/pins?strong={strong}")),
            None,
        )
        .send_empty()
        .map_err(err)?
        .body_mut()
        .read_json()
        .map_err(err)
    }

    pub fn fetch(&self, url: &str) -> R<Vec<u8>> {
        self.agent
            .get(url)
            .call()
            .map_err(err)?
            .body_mut()
            .with_config()
            .limit(32 << 20)
            .read_to_vec()
            .map_err(err)
    }

    pub fn discover(&self, account_token: &str) -> Server {
        Server {
            name: "Plex".into(),
            id: DISCOVER_ID.into(),
            uri: DISCOVER_URI.into(),
            token: account_token.into(),
            ..Default::default()
        }
    }

    pub fn discover_search(&self, q: &str, account_token: &str) -> R<Vec<Item>> {
        let url = format!(
            "{DISCOVER_URI}/library/search?query={}&limit=30&searchTypes=movies,tv&searchProviders=discover&includeMetadata=1",
            encode(q)
        );
        let env: Envelope<Container> = self
            .get(&url, Some(account_token))
            .call()
            .map_err(err)?
            .body_mut()
            .with_config()
            .limit(16 << 20)
            .read_json()
            .map_err(err)?;
        Ok(env
            .media_container
            .search_results
            .into_iter()
            .flat_map(|g| g.search_result)
            .filter_map(|h| h.metadata)
            .collect())
    }

    pub fn watchlisted(&self, account_token: &str, guid: &str) -> R<bool> {
        let url = format!("{DISCOVER_URI}/library/metadata/{}/userState", encode(guid));
        let v: serde_json::Value = self.get_json(&url, Some(account_token))?;
        log::debug!(
            "watchlist userState {guid}: {}",
            v["MediaContainer"]["UserState"]
        );
        Ok(watchlisted_in(&v))
    }

    pub fn set_watchlisted(&self, account_token: &str, guid: &str, on: bool) -> R<()> {
        let url = format!(
            "{DISCOVER_URI}/actions/{}?ratingKey={}",
            if on {
                "addToWatchlist"
            } else {
                "removeFromWatchlist"
            },
            encode(guid)
        );
        self.put(&url, Some(account_token))
    }

    pub fn auth_url(&self, code: &str, forward: Option<&str>) -> String {
        let mut url = format!(
            "https://app.plex.tv/auth#?clientID={}&code={code}&context%5Bdevice%5D%5Bproduct%5D={PRODUCT}",
            self.client_id
        );
        if let Some(forward) = forward {
            url.push_str("&forwardUrl=");
            url.push_str(&encode(forward));
        }
        url
    }

    pub fn check_pin(&self, id: u64) -> R<Option<(String, PlexUser)>> {
        let pin: Pin = self.get_json(&format!("{PLEX_TV}/pins/{id}"), None)?;
        let Some(token) = pin.auth_token.filter(|t| !t.is_empty()) else {
            return Ok(None);
        };
        let user = self.user(&token)?;
        Ok(Some((token, user)))
    }

    pub fn user(&self, token: &str) -> R<PlexUser> {
        let u: User = self.get_json(&format!("{PLEX_TV}/user"), Some(token))?;
        Ok(u.into())
    }

    pub fn servers(&self, token: &str) -> Result<Vec<Resource>, DiscoveryError> {
        let url = format!("{PLEX_TV}/resources?includeHttps=1&includeRelay=1");
        let all: Vec<Resource> = self.get(&url, Some(token)).call()?.body_mut().read_json()?;
        Ok(all
            .into_iter()
            .filter(|r| r.provides.split(',').any(|p| p == "server"))
            .collect())
    }

    pub fn connect(&self, res: &Resource, account_token: &str, last: Option<&str>) -> R<Server> {
        let token = res
            .access_token
            .clone()
            .unwrap_or_else(|| account_token.to_owned());
        let mut conns = res.connections.clone();
        // Rotating-IP hosts advertise dead addresses; a plex.direct cert is bound to this server, so retrying the last one can't leak the token.
        if let Some(uri) =
            last.filter(|u| is_plex_direct_https(u) && !conns.iter().any(|c| c.uri == *u))
        {
            conns.push(Connection {
                uri: uri.to_owned(),
                local: false,
                relay: false,
            });
        }
        conns.sort_by_key(|c| (c.relay, !c.local));
        let tiers: Vec<_> = conns.iter().map(|c| (c.relay, !c.local)).collect();
        let (tx, rx) = mpsc::channel();
        for (rank, c) in conns.iter().enumerate() {
            let (tx, client, uri, token) = (tx.clone(), self.clone(), c.uri.clone(), token.clone());
            std::thread::spawn(move || {
                let ok = client
                    .agent
                    .get(format!("{uri}/identity"))
                    .config()
                    .timeout_global(Some(Duration::from_secs(4)))
                    .build()
                    .header("X-Plex-Token", &token)
                    .call()
                    .map(drain)
                    .is_ok();
                log::debug!("probe {uri}: {}", if ok { "ok" } else { "unreachable" });
                let _ = tx.send((rank, ok.then_some(uri)));
            });
        }
        drop(tx);
        let mut results: Vec<Option<String>> = vec![None; conns.len()];
        let mut done = vec![false; conns.len()];
        let mut grace_ends: Option<Instant> = None;
        loop {
            let next = match grace_ends {
                Some(end) => rx.recv_timeout(end.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let best = match next {
                Ok((rank, uri)) => {
                    results[rank] = uri;
                    done[rank] = true;
                    if grace_ends.is_none() && results[rank].is_some() {
                        grace_ends = Some(Instant::now() + BETTER_TIER_GRACE);
                    }
                    best_connection(&tiers, &done, &results)
                }
                Err(RecvTimeoutError::Timeout) => results.iter().position(Option::is_some),
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if let Some(uri) = best.and_then(|i| results[i].take()) {
                set_down(&res.client_identifier, false);
                return Ok(Server {
                    name: res.name.clone(),
                    id: res.client_identifier.clone(),
                    uri,
                    token,
                    owned: res.owned,
                    ..Default::default()
                });
            }
        }
        set_down(&res.client_identifier, true);
        Err(format!("Could not reach {}", res.name))
    }
}

fn is_plex_direct_https(uri: &str) -> bool {
    uri.strip_prefix("https://")
        .and_then(|rest| rest.split([':', '/']).next())
        .is_some_and(|host| host.ends_with(".plex.direct"))
}

const BETTER_TIER_GRACE: Duration = Duration::from_secs(1);

fn best_connection<T: Ord>(
    tiers: &[T],
    done: &[bool],
    results: &[Option<String>],
) -> Option<usize> {
    (0..tiers.len()).find(|&i| {
        results[i].is_some() && (0..tiers.len()).all(|j| done[j] || tiers[j] >= tiers[i])
    })
}

pub fn sort_discovered(servers: &mut [Server]) {
    servers.sort_by(|a, b| b.owned.cmp(&a.owned).then_with(|| a.cmp_name(b)));
}

impl Server {
    pub fn cmp_name(&self, other: &Self) -> std::cmp::Ordering {
        self.name
            .to_lowercase()
            .cmp(&other.name.to_lowercase())
            .then_with(|| self.id.cmp(&other.id))
    }

    pub fn is_jellyfin(&self) -> bool {
        self.backend == Backend::Jellyfin
    }

    fn get<T: DeserializeOwned + Default>(&self, cx: &Ctx, path: &str) -> R<T> {
        Ok(
            serde_json::from_slice::<Envelope<T>>(&self.fetch_cached(cx, path)?)
                .map_err(err)?
                .media_container,
        )
    }

    pub(crate) fn fetch_cached(&self, cx: &Ctx, path: &str) -> R<Vec<u8>> {
        self.try_fetch_cached(cx, path).inspect_err(|e| {
            if cx.source != Source::Cache {
                log::warn!("{} GET {path} failed: {e}", self.name);
            }
        })
    }

    pub(crate) fn try_fetch_cached(&self, cx: &Ctx, path: &str) -> R<Vec<u8>> {
        let file = store::cache_path(store::CacheKind::Meta, &format!("{}{path}", self.id));
        if cx.source == Source::Cache {
            if is_down(&self.id) {
                return Err(format!("{} is offline", self.name));
            }
            let bytes = std::fs::read(&file).map_err(err)?;
            store::touch(&file);
            Ok(bytes)
        } else {
            let started = std::time::Instant::now();
            let url = format!("{}{path}", self.uri);
            let request = match self.backend {
                Backend::Plex => cx.client.get(&url, Some(&self.token)),
                Backend::Jellyfin => {
                    jellyfin::authed(cx.client.agent.get(&url), &cx.client, Some(&self.token))
                }
            };
            let mut response = request.call().map_err(|e| {
                set_down(&self.id, unreachable(&e));
                err(e)
            })?;
            set_down(&self.id, false);
            let fresh = response
                .body_mut()
                .with_config()
                .limit(64 << 20)
                .read_to_vec()
                .map_err(err)?;
            let changed = cx.source == Source::Live
                || std::fs::read(&file).ok().as_deref() != Some(&fresh[..]);
            log::debug!(
                "{} GET {path} {}KB in {}ms{}",
                self.name,
                fresh.len() / 1024,
                started.elapsed().as_millis(),
                if changed { "" } else { " (unchanged)" }
            );
            if changed {
                cx.changed.store(true, Ordering::Relaxed);
                if cx.source == Source::Network
                    && let Err(e) = store::write_atomic(&file, &fresh)
                {
                    log::warn!("{} cache write {path}: {e}", self.name);
                }
            }
            Ok(fresh)
        }
    }

    fn continue_hub(&self, c: &Ctx) -> R<Option<Hub>> {
        Ok(self
            .get::<Container>(c, "/hubs/continueWatching?count=20&includeGuids=1")?
            .hub
            .into_iter()
            .find(|h| !h.metadata.is_empty()))
    }

    pub fn continue_watching(&self, c: &Ctx) -> R<Hub> {
        if self.is_jellyfin() {
            return jellyfin::continue_watching(self, c);
        }
        Ok(self.continue_hub(c)?.unwrap_or_default())
    }

    pub fn sections(&self, c: &Ctx) -> R<Vec<Directory>> {
        if self.is_jellyfin() {
            return jellyfin::sections(self, c);
        }
        let mut d = self.get::<Container>(c, "/library/sections")?.directory;
        d.retain(|d| matches!(d.kind, ItemKind::Movie | ItemKind::Show));
        Ok(d)
    }

    pub fn section_items(
        &self,
        c: &Ctx,
        key: &str,
        start: usize,
        size: usize,
        sort: Sort,
        summaries: bool,
    ) -> R<(Vec<Item>, usize)> {
        if self.is_jellyfin() {
            return jellyfin::section_items(self, c, key, start, size, sort, summaries);
        }
        let exclude = if summaries {
            ""
        } else {
            "&excludeFields=summary"
        };
        self.paged(
            c,
            &format!(
                "/library/sections/{key}/all?sort={}{exclude}",
                sort.plex_param()
            ),
            start,
            size,
        )
    }

    pub fn title_letters(&self, c: &Ctx, key: &str) -> R<Vec<(char, usize)>> {
        if self.is_jellyfin() {
            return jellyfin::title_letters(self, c, key);
        }
        let first: FirstCharacters =
            self.get(c, &format!("/library/sections/{key}/firstCharacter"))?;
        Ok(JUMP_LETTERS
            .chars()
            .map(|letter| (letter, titles_before(&first.groups, letter)))
            .collect())
    }

    pub fn recently_added(&self, c: &Ctx, section: &Directory) -> R<Hub> {
        if self.is_jellyfin() {
            return jellyfin::recently_added(self, c, section);
        }
        let movies = section.kind == ItemKind::Movie;
        let key = format!(
            "/hubs/home/recentlyAdded?type={}&sectionID={}",
            if movies { 1 } else { 2 },
            section.key
        );
        let (metadata, total) = self.paged(c, &key, 0, 20)?;
        Ok(Hub {
            title: format!("Recently Added in {}", section.title),
            id: format!("recentlyAdded.{}", section.key),
            kind: if movies {
                ItemKind::Movie
            } else {
                ItemKind::Mixed
            },
            more: total > metadata.len(),
            metadata,
            key,
        })
    }

    pub fn home_hubs(&self, c: &Ctx, settings: &Settings) -> R<Vec<LibraryHub>> {
        let mut sections = self.sections(c)?;
        sections.retain(|d| !settings.library_hidden(&library_key(&self.id, &d.key)));
        let hubs = std::thread::scope(|s| {
            let jobs: Vec<_> = sections
                .iter()
                .map(|d| (d, s.spawn(|| self.recently_added(c, d))))
                .collect();
            jobs.into_iter()
                .filter_map(|(d, job)| {
                    let hub = job
                        .join()
                        .unwrap_or_else(|_| Err("panicked".into()))
                        .inspect_err(|e| log::warn!("recently added in {}: {e}", d.title))
                        .ok()?;
                    Some(LibraryHub {
                        server: self.id.clone(),
                        server_name: self.name.clone(),
                        library: library_key(&self.id, &d.key),
                        hub,
                    })
                })
                .filter(|h| !h.hub.metadata.is_empty())
                .collect()
        });
        Ok(hubs)
    }

    pub fn section_hubs(&self, c: &Ctx, key: &str, kind: ItemKind) -> R<Vec<Hub>> {
        if self.is_jellyfin() {
            return jellyfin::section_hubs(self, c, key, kind);
        }
        let mut hubs = self
            .get::<Container>(
                c,
                &format!("/hubs/sections/{key}?count=20&includeLibraryPlaylists=0{LIST_TRIM}"),
            )?
            .hub;
        hubs.retain(|h| {
            !h.metadata.is_empty()
                && matches!(
                    h.kind,
                    ItemKind::Movie
                        | ItemKind::Show
                        | ItemKind::Season
                        | ItemKind::Episode
                        | ItemKind::Mixed
                        | ItemKind::Clip
                )
        });
        if let Some(i) = hubs.iter().position(Hub::is_continue) {
            let h = hubs.remove(i);
            hubs.insert(0, h);
        }
        Ok(hubs)
    }

    pub fn collections(
        &self,
        c: &Ctx,
        section: &str,
        start: usize,
        size: usize,
    ) -> R<(Vec<Item>, usize)> {
        if self.is_jellyfin() {
            return jellyfin::collections(self, c, start, size);
        }
        self.paged(
            c,
            &format!("/library/sections/{section}/collections"),
            start,
            size,
        )
    }

    pub fn collection_items(
        &self,
        c: &Ctx,
        key: &str,
        start: usize,
        size: usize,
        summaries: bool,
    ) -> R<(Vec<Item>, usize)> {
        if self.is_jellyfin() {
            return jellyfin::collection_items(self, c, key, start, size, summaries);
        }
        self.paged(
            c,
            &format!("/library/collections/{key}/children"),
            start,
            size,
        )
    }

    pub fn person_items(
        &self,
        c: &Ctx,
        id: &str,
        start: usize,
        size: usize,
        summaries: bool,
    ) -> R<(Vec<Item>, usize)> {
        if self.is_jellyfin() {
            return jellyfin::person_items(self, c, id, start, size, summaries);
        }
        self.paged(c, &format!("/library/people/{id}/media"), start, size)
    }

    pub fn person(&self, c: &Ctx, id: &str, discover: Option<&Server>) -> R<PersonInfo> {
        if self.is_jellyfin() {
            return jellyfin::person(self, c, id);
        }
        let dir = self
            .get::<Container>(c, &format!("/library/people/{id}"))?
            .directory
            .into_iter()
            .next()
            .unwrap_or_default();
        // PMS keeps only name and photo; the biography lives on Plex's metadata provider.
        let mut info = discover
            .filter(|_| !dir.tag_key.is_empty())
            .map_or_default(|d| d.discover_person(c, &dir.tag_key));
        if !dir.thumb.is_empty() {
            info.thumb = dir.thumb;
        }
        Ok(info)
    }

    pub fn discover_person(&self, c: &Ctx, tag_key: &str) -> PersonInfo {
        let tag = encode(tag_key);
        let mut info = self
            .get::<People>(c, &format!("/library/people/{tag}"))
            .ok()
            .and_then(|p| p.metadata.into_iter().next())
            .unwrap_or_default();
        info.known_for = self
            .get::<Container>(c, &format!("/library/people/{tag}/person_known_for"))
            .map_or_default(|ct| ct.metadata);
        info.known_for
            .retain(|it| matches!(it.kind, ItemKind::Movie | ItemKind::Show));
        for date in [&mut info.born, &mut info.died] {
            if date.is_char_boundary(10) {
                date.truncate(10);
            }
        }
        info
    }

    pub fn find_person(&self, c: &Ctx, name: &str, tag_key: &str) -> R<Option<String>> {
        if self.is_jellyfin() {
            return jellyfin::find_person(self, c, name);
        }
        let hits = self
            .get::<Container>(
                c,
                &format!(
                    "/library/search?query={}&limit=20&searchTypes=people",
                    encode(name)
                ),
            )?
            .search_result;
        let mut dirs: Vec<Directory> = hits
            .into_iter()
            .filter_map(|h| h.directory)
            .filter(|d| !d.id.is_empty() && d.tag.eq_ignore_ascii_case(name))
            .collect();
        dirs.dedup_by(|a, b| a.id == b.id);
        for d in dirs {
            let key = if d.tag_key.is_empty() {
                self.get::<Container>(c, &format!("/library/people/{}", d.id))?
                    .directory
                    .into_iter()
                    .next()
                    .unwrap_or_default()
                    .tag_key
            } else {
                d.tag_key
            };
            if key == tag_key {
                return Ok(Some(d.id));
            }
        }
        Ok(None)
    }

    pub fn hub_items(&self, c: &Ctx, key: &str) -> R<Vec<Item>> {
        if self.is_jellyfin() {
            return jellyfin::hub_items(self, c, key);
        }
        Ok(self.paged_all(c, &escape_uri(key), 0, HUB_MAX, 100)?.0)
    }

    pub fn watchlist(
        &self,
        c: &Ctx,
        shows: bool,
        start: usize,
        size: usize,
        sort: Sort,
    ) -> R<(Vec<Item>, usize)> {
        // Discover rejects container sizes above 100.
        self.paged_all(c, &watchlist_path(shows, sort), start, start + size, 100)
    }

    fn paged_all(
        &self,
        c: &Ctx,
        path: &str,
        start: usize,
        end: usize,
        step: usize,
    ) -> R<(Vec<Item>, usize)> {
        if start >= end {
            return Ok((Vec::new(), 0));
        }
        let (mut items, total) = self.paged(c, path, start, step.min(end - start))?;
        let end = end.min(total);
        let from = start + items.len();
        if items.is_empty() || from >= end {
            return Ok((items, total));
        }
        let pages: Vec<R<(Vec<Item>, usize)>> = std::thread::scope(|s| {
            let jobs: Vec<_> = (from..end)
                .step_by(step)
                .map(|at| s.spawn(move || self.paged(c, path, at, step.min(end - at))))
                .collect();
            jobs.into_iter()
                .map(|j| {
                    j.join()
                        .unwrap_or_else(|_| Err("page request panicked".into()))
                })
                .collect()
        });
        // A short page means the list shrank while loading; later offsets would leave a gap.
        for (page, at) in pages.into_iter().zip((from..end).step_by(step)) {
            let (page, _) = page?;
            let short = page.len() < step.min(end - at);
            items.extend(page);
            if short {
                break;
            }
        }
        Ok((items, total))
    }

    fn paged(&self, c: &Ctx, path: &str, start: usize, size: usize) -> R<(Vec<Item>, usize)> {
        let sep = if path.contains('?') { '&' } else { '?' };
        let trim = if self.id == DISCOVER_ID {
            ""
        } else {
            LIST_TRIM
        };
        let ct: Container = self.get(
            c,
            &format!(
                "{path}{sep}X-Plex-Container-Start={start}&X-Plex-Container-Size={size}{trim}"
            ),
        )?;
        let total = ct.total_size.unwrap_or(start + ct.size);
        Ok((ct.metadata, total))
    }

    pub fn metadata(&self, c: &Ctx, key: &str) -> R<Item> {
        self.fetch_metadata(c, key, "")
    }

    pub fn detail(&self, c: &Ctx, key: &str) -> R<Item> {
        let include = if self.id == DISCOVER_ID {
            ""
        } else {
            "&includeRelated=1&includeRelatedCount=20&includeChildren=1&excludeAllLeaves=1"
        };
        self.fetch_metadata(c, key, include)
    }

    fn fetch_metadata(&self, c: &Ctx, key: &str, include: &str) -> R<Item> {
        if self.is_jellyfin() {
            return jellyfin::metadata(self, c, key);
        }
        let user = if self.id == DISCOVER_ID {
            "&includeUserState=1"
        } else {
            ""
        };
        let mut it = self.get::<Container>(c, &format!("/library/metadata/{key}?includeOnDeck=1&includeMarkers=1&includeGuids=1&includeExtras=1{user}{include}"))?.metadata.into_iter().next().ok_or("Item not found")?;
        for (i, m) in it.media.iter_mut().enumerate() {
            m.source_id = i.to_string();
        }
        Ok(it)
    }

    fn related(&self, c: &Ctx, it: &Item) -> R<Vec<Hub>> {
        let mut hubs = if self.is_jellyfin() {
            jellyfin::related(self, c, &it.rating_key)?
        } else if self.id == DISCOVER_ID {
            self.discover_related(c, &it.rating_key)?
        } else {
            it.related.hub.clone()
        };
        hubs.retain(|h| !h.metadata.is_empty());
        hubs.truncate(3);
        Ok(hubs)
    }

    fn discover_related(&self, c: &Ctx, key: &str) -> R<Vec<Hub>> {
        let stubs = self
            .get::<Container>(c, &format!("/library/metadata/{key}/related"))?
            .hub;
        Ok(std::thread::scope(|s| {
            let rows: Vec<_> = stubs
                .into_iter()
                .filter(|h| h.kind != ItemKind::Clip)
                .take(3)
                .map(|h| {
                    s.spawn(move || Hub {
                        metadata: self
                            .get::<Container>(c, &h.key)
                            .map_or_default(|ct| ct.metadata),
                        title: h.title,
                        key: h.key,
                        id: h.id,
                        ..Default::default()
                    })
                })
                .collect();
            rows.into_iter().filter_map(|t| t.join().ok()).collect()
        }))
    }

    pub fn detail_rows(&self, c: &Ctx, it: &Item) -> R<(Vec<Hub>, Vec<Person>)> {
        match it.kind {
            ItemKind::Movie | ItemKind::Show => Ok((self.related(c, it)?, Vec::new())),
            ItemKind::Episode if !it.grandparent_rating_key.is_empty() => {
                let show = self.detail(c, &it.grandparent_rating_key)?;
                Ok((self.related(c, &show)?, show.cast().to_vec()))
            }
            _ => Ok(Default::default()),
        }
    }

    fn library_action(&self, c: &Client, path: &str, put: bool) -> R<()> {
        let url = format!("{}{path}&identifier=com.plexapp.plugins.library", self.uri);
        if put {
            c.put(&url, Some(&self.token))
        } else {
            c.get(&url, Some(&self.token))
                .call()
                .map(drain)
                .map_err(err)
        }
    }

    pub fn set_watched(&self, c: &Client, key: &str, watched: bool) -> R<()> {
        if self.is_jellyfin() {
            return jellyfin::set_watched(self, c, key, watched);
        }
        self.library_action(
            c,
            &format!(
                "{}/{}?key={}",
                if self.id == DISCOVER_ID {
                    "/actions"
                } else {
                    "/:"
                },
                if watched { "scrobble" } else { "unscrobble" },
                encode(key)
            ),
            false,
        )
    }

    pub fn remove_from_continue_watching(&self, c: &Client, key: &str) -> R<()> {
        if self.is_jellyfin() {
            return jellyfin::clear_progress(self, c, key);
        }
        let url = format!(
            "{}/actions/removeFromContinueWatching?ratingKey={}",
            self.uri,
            encode(key)
        );
        c.put(&url, Some(&self.token))
    }

    pub fn can_search_subtitles(&self) -> bool {
        !self.is_jellyfin() && self.id != DISCOVER_ID
    }

    pub fn search_subtitles(
        &self,
        c: &Client,
        key: &str,
        language: &str,
    ) -> R<Vec<SubtitleResult>> {
        let url = format!(
            "{}/library/metadata/{}/subtitles?language={}&hearingImpaired=0&forced=0",
            self.uri,
            encode(key),
            encode(language)
        );
        let env: Envelope<SubtitleResults> = c.get_json(&url, Some(&self.token))?;
        let mut results = env.media_container.stream;
        for r in results.iter_mut().filter(|r| r.codec.is_empty()) {
            r.codec = "srt".into();
        }
        results.sort_by(|a, b| {
            b.perfect_match
                .cmp(&a.perfect_match)
                .then(b.score.unwrap_or(0.0).total_cmp(&a.score.unwrap_or(0.0)))
        });
        Ok(results)
    }

    pub fn download_subtitle(
        &self,
        c: &Client,
        key: &str,
        media: &Media,
        result: &SubtitleResult,
        language: &str,
    ) -> R<Option<(usize, Stream)>> {
        let known: Vec<&str> = media
            .subtitle_streams()
            .filter(|s| s.is_external_subtitle())
            .map(|s| s.key.as_str())
            .collect();
        let part = media.part.first().and_then(|p| p.id);
        self.request_subtitle(c, key, result, language)?;
        let ctx = Ctx::new(c.clone(), Source::Live);
        for _ in 0..SUBTITLE_POLL_TRIES {
            std::thread::sleep(SUBTITLE_POLL);
            let Ok(it) = self.metadata(&ctx, key) else {
                continue;
            };
            let added = it
                .media
                .iter()
                .flat_map(|m| &m.part)
                .filter(|p| p.id == part)
                .find_map(|p| p.subtitle_missing_from(&known));
            if let Some((i, stream)) = added {
                return Ok(Some((i, stream.clone())));
            }
        }
        Ok(None)
    }

    fn request_subtitle(&self, c: &Client, key: &str, s: &SubtitleResult, language: &str) -> R<()> {
        let params = [
            ("key", s.key.as_str()),
            ("codec", s.codec.as_str()),
            ("language", first(&[&s.language_code, language])),
            (
                "hearingImpaired",
                if s.hearing_impaired { "1" } else { "0" },
            ),
            ("forced", if s.forced { "1" } else { "0" }),
            ("providerTitle", &s.provider_title),
        ];
        let query: Vec<String> = params
            .iter()
            .map(|(k, v)| format!("{k}={}", encode(v)))
            .collect();
        let url = format!(
            "{}/library/metadata/{}/subtitles?{}",
            self.uri,
            encode(key),
            query.join("&")
        );
        c.put(&url, Some(&self.token))
    }

    pub fn can_rate(&self) -> bool {
        !self.is_jellyfin() && self.id != DISCOVER_ID
    }

    pub fn can_remove_next_up(&self) -> bool {
        !self.is_jellyfin() && self.id != DISCOVER_ID
    }

    pub fn rate(&self, c: &Client, key: &str, stars: Option<u8>) -> R<()> {
        let rating = stars.map_or(-1, |s| i32::from(s.min(5)) * 2);
        self.library_action(
            c,
            &format!("/:/rate?key={}&rating={rating}", encode(key)),
            true,
        )
    }

    fn plex_children(&self, c: &Ctx, key: &str) -> R<Vec<Item>> {
        Ok(self
            .get::<Container>(
                c,
                &format!("/library/metadata/{key}/children?excludeAllLeaves=1{LIST_TRIM}"),
            )?
            .metadata)
    }

    fn show_seasons(&self, c: &Ctx, show: &str) -> R<Vec<Item>> {
        if self.is_jellyfin() {
            return jellyfin::seasons(self, c, show);
        }
        self.plex_children(c, show)
    }

    pub fn episodes(&self, c: &Ctx, season: &str) -> R<Vec<Item>> {
        if self.is_jellyfin() {
            return jellyfin::episodes(self, c, season);
        }
        self.plex_children(c, season)
    }

    pub fn seasons(&self, c: &Ctx, show: &mut Item, discover: Option<&Server>) -> R<Vec<Item>> {
        let id = show
            .guid
            .strip_prefix("plex://show/")
            .filter(|_| self.id != DISCOVER_ID);
        let (seasons, airing) = std::thread::scope(|s| {
            let airing = id.zip(discover).map(|(id, d)| {
                s.spawn(move || d.get::<Container>(c, &format!("/library/metadata/{id}")))
            });
            let seasons = match std::mem::take(&mut show.children.metadata) {
                inline if !inline.is_empty() => Ok(inline),
                _ => self.show_seasons(c, &show.rating_key),
            };
            (seasons, airing.and_then(|h| h.join().ok()?.ok()))
        });
        if let Some(d) = airing.and_then(|ct| ct.metadata.into_iter().next()) {
            show.is_continuing_series = d.is_continuing_series;
            show.next_episode_originally_available_at = d.next_episode_originally_available_at;
        }
        seasons
    }

    pub fn match_guid(&self, c: &Ctx, kind: ItemKind, external: &str) -> R<Option<String>> {
        let kind_id = match kind {
            ItemKind::Movie => 1,
            ItemKind::Show => 2,
            _ => return Ok(None),
        };
        if self.id != DISCOVER_ID {
            return Ok(None);
        }
        Ok(self
            .get::<Container>(
                c,
                &format!(
                    "/library/metadata/matches?type={kind_id}&guid={}",
                    encode(external)
                ),
            )?
            .metadata
            .into_iter()
            .find(|it| it.kind == kind)
            .map(|it| it.guid)
            .filter(|g| g.starts_with("plex://")))
    }

    // ffmpeg probes every HLS variant serially (~7s); Discover trailer variants are self-contained.
    fn single_variant(&self, c: &Ctx, mut it: Item) -> Item {
        if let Some(part) = it
            .media
            .first_mut()
            .and_then(|m| m.part.first_mut())
            .filter(|p| {
                Path::new(&p.key)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"))
            })
            && let Ok(master) = self.fetch_cached(c, &part.key)
            && let Ok(master) = std::str::from_utf8(&master)
            && let Some(variant) = best_variant(master)
        {
            variant.clone_into(&mut part.key);
        }
        it
    }

    pub fn by_guid(&self, c: &Ctx, guid: &str) -> R<Vec<Item>> {
        if self.is_jellyfin() || self.id == DISCOVER_ID {
            return Ok(Vec::new());
        }
        Ok(self
            .get::<Container>(
                c,
                &format!("/library/all?guid={}&includeGuids=1", encode(guid)),
            )?
            .metadata)
    }

    pub fn metadata_batch(&self, c: &Ctx, keys: &[&str]) -> R<Vec<Item>> {
        if self.is_jellyfin() {
            return Ok(std::thread::scope(|s| {
                let jobs: Vec<_> = keys
                    .iter()
                    .map(|k| s.spawn(move || self.metadata(c, k)))
                    .collect();
                jobs.into_iter()
                    .filter_map(|j| {
                        j.join()
                            .ok()?
                            .inspect_err(|e| log::warn!("metadata on {}: {e}", self.name))
                            .ok()
                    })
                    .collect()
            }));
        }
        Ok(self
            .get::<Container>(
                c,
                &format!("/library/metadata/{}?includeGuids=1", keys.join(",")),
            )?
            .metadata)
    }

    pub fn all_episodes(&self, c: &Ctx, show: &str) -> R<Vec<Item>> {
        if self.is_jellyfin() {
            return jellyfin::all_episodes(self, c, show);
        }
        Ok(self
            .get::<Container>(c, &format!("/library/metadata/{show}/allLeaves"))?
            .metadata)
    }

    pub fn search(&self, c: &Ctx, q: &str) -> R<Vec<(Item, f64)>> {
        if self.is_jellyfin() {
            return jellyfin::search(self, c, q);
        }
        let q = encode(q);
        let scored: Vec<(Item, f64)> = self
            .get::<Container>(
                c,
                &format!(
                    "/library/search?query={q}&limit=40&searchTypes=movies,tv&includeCollections=0"
                ),
            )
            .map_or_default(|ct| {
                ct.search_result
                    .into_iter()
                    .filter_map(|h| Some((h.metadata?, h.score.unwrap_or(0.0))))
                    .collect()
            });
        if !scored.is_empty() {
            return Ok(scored);
        }
        let hubs = self
            .get::<Container>(c, &format!("/hubs/search?query={q}&limit=30"))?
            .hub;
        let items = hubs
            .into_iter()
            .filter(|h| {
                matches!(
                    h.kind,
                    ItemKind::Movie | ItemKind::Show | ItemKind::Season | ItemKind::Episode
                )
            })
            .flat_map(|h| h.metadata);
        Ok(items
            .enumerate()
            .map(|(i, it)| (it, 1.0 - i as f64 * 0.01))
            .collect())
    }

    pub fn timeline(
        &self,
        c: &Client,
        key: &str,
        state: PlayState,
        time_ms: u64,
        duration_ms: u64,
        transcode_session: Option<&str>,
    ) -> Timeline {
        if self.is_jellyfin() {
            return if jellyfin::timeline(self, c, key, state, time_ms, transcode_session) {
                Timeline::Sent
            } else {
                Timeline::Unsent
            };
        }
        if self.id == DISCOVER_ID {
            return Timeline::Unsent;
        }
        let state = state.as_str();
        let url = format!(
            "{}/:/timeline?ratingKey={key}&key=%2Flibrary%2Fmetadata%2F{key}&state={state}&time={time_ms}&duration={duration_ms}",
            self.uri
        );
        match c
            .get(&url, Some(&self.token))
            .call()
            .and_then(|mut r| r.body_mut().read_to_vec())
        {
            Ok(body) => {
                log::debug!(
                    "{} timeline {state} {key} at {}s",
                    self.name,
                    time_ms / 1000
                );
                termination(&body).map_or(Timeline::Sent, |text| {
                    log::info!("{} terminated playback of {key}: {text}", self.name);
                    Timeline::Terminated(text)
                })
            }
            Err(e) => {
                log::warn!("{} timeline {state} for {key} failed: {e}", self.name);
                Timeline::Unsent
            }
        }
    }

    pub fn image_url(&self, path: &str, w: u32, h: u32) -> String {
        if self.id == DISCOVER_ID && path.starts_with("http") {
            return direct_image_url(path, w);
        }
        if self.is_jellyfin() {
            return jellyfin::image_url(self, path, w, h);
        }
        let (fill, format) = if path.contains("clearLogo") {
            (0, "png")
        } else {
            (1, "jpeg")
        };
        format!(
            "{}/photo/:/transcode?width={w}&height={h}&minSize={fill}&upscale={fill}&format={format}&url={}&X-Plex-Token={}",
            self.uri,
            encode(path),
            self.token
        )
    }

    pub fn media_url(&self, key: &str) -> String {
        if key.starts_with("https://") {
            return key.to_owned();
        }
        if self.is_jellyfin() {
            return jellyfin::media_url(self, key);
        }
        format!(
            "{}{key}{}X-Plex-Token={}",
            self.uri,
            if key.contains('?') { '&' } else { '?' },
            self.token
        )
    }

    #[expect(clippy::too_many_arguments)]
    pub fn stream_url(
        &self,
        c: &Client,
        key: &str,
        media: &Media,
        kbps: u32,
        force_transcode: bool,
        audio_codecs: &str,
        picks: Picks,
    ) -> (String, Option<Transcode>) {
        let transcode = if self.id == DISCOVER_ID {
            None
        } else if force_transcode {
            Some(Quality::find(kbps).unwrap_or(&QUALITIES[0]))
        } else {
            Quality::find(kbps).filter(|q| !q.covers(media))
        };
        let Some(q) = transcode else {
            return (
                media
                    .part
                    .first()
                    .map_or_default(|p| self.media_url(&p.key)),
                None,
            );
        };
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let addressable = |s: &Stream| {
            if self.is_jellyfin() {
                s.index.is_some()
            } else {
                s.id.is_some()
            }
        };
        let t = Transcode {
            quality: q,
            session: format!("plaivo-{nanos:x}"),
            audio: picks
                .audio
                .filter(|&i| media.audio_streams().nth(i).is_some_and(addressable)),
            burn: picks.subtitle.filter(|&i| {
                media
                    .subtitle_streams()
                    .nth(i)
                    .is_some_and(|s| addressable(s) && s.subtitle_file(true).is_none())
            }),
        };
        log::info!(
            "transcoding {key} at {} kbps, audio {:?}, burning {:?}",
            q.kbps,
            t.audio,
            t.burn
        );
        if !self.is_jellyfin()
            && let Err(e) = self.select_streams(c, media, &t)
        {
            log::warn!("{} could not select the streams for {key}: {e}", self.name);
        }
        (self.transcode_url(c, key, media, audio_codecs, &t), Some(t))
    }

    fn select_streams(&self, c: &Client, media: &Media, t: &Transcode) -> R<()> {
        let Some(part) = media.part.first().and_then(|p| p.id) else {
            return Ok(());
        };
        let id = |s: Option<&Stream>| s.and_then(|s| s.id);
        let audio = id(t.audio.and_then(|i| media.audio_streams().nth(i)));
        let subtitle = id(t.burn.and_then(|i| media.subtitle_streams().nth(i)));
        let query: Vec<String> = [("audioStreamID", audio), ("subtitleStreamID", subtitle)]
            .into_iter()
            .filter_map(|(k, v)| Some(format!("{k}={}", v?)))
            .collect();
        if query.is_empty() {
            return Ok(());
        }
        let url = format!(
            "{}/library/parts/{part}?{}&allParts=1",
            self.uri,
            query.join("&")
        );
        c.put(&url, Some(&self.token))
    }

    pub fn transcode_url(
        &self,
        c: &Client,
        key: &str,
        media: &Media,
        audio_codecs: &str,
        t: &Transcode,
    ) -> String {
        if self.is_jellyfin() {
            return jellyfin::transcode_url(self, c, key, media, audio_codecs, t);
        }
        let (q, session) = (t.quality, t.session.as_str());
        let audio_id = t
            .audio
            .and_then(|i| media.audio_streams().nth(i)?.id)
            .map(|id| id.to_string());
        let extra = format!(
            "add-limitation(scope=videoCodec&scopeName=*&type=upperBound&name=video.bitrate&value={}&replace=true)+add-transcode-target(type=videoProfile&context=streaming&protocol=hls&container=mpegts&videoCodec=h264&audioCodec={})",
            q.kbps,
            audio_codecs.replace(',', "%2C")
        );
        let (kbps, quality, path) = (
            q.kbps.to_string(),
            q.quality.to_string(),
            format!("/library/metadata/{key}"),
        );
        let params = [
            ("path", path.as_str()),
            ("mediaIndex", first(&[&media.source_id, "0"])),
            ("partIndex", "0"),
            ("protocol", "hls"),
            ("fastSeek", "1"),
            ("directPlay", "0"),
            ("directStream", "0"),
            ("directStreamAudio", "1"),
            ("videoResolution", q.resolution),
            ("videoQuality", &quality),
            ("maxVideoBitrate", &kbps),
            ("subtitles", if t.burn.is_some() { "burn" } else { "none" }),
            ("location", "lan"),
            ("autoAdjustQuality", "0"),
            ("mediaBufferSize", "102400"),
            ("session", session),
            ("X-Plex-Session-Identifier", session),
            ("X-Plex-Client-Profile-Extra", &extra),
            ("X-Plex-Client-Profile-Name", "Generic"),
            ("X-Plex-Platform", "Generic"),
            ("X-Plex-Product", PRODUCT),
            ("X-Plex-Client-Identifier", &c.client_id),
            ("X-Plex-Token", &self.token),
        ];
        let query: Vec<String> = params
            .iter()
            .copied()
            .chain(audio_id.as_deref().map(|id| ("audioStreamID", id)))
            .map(|(k, v)| format!("{k}={}", encode(v)))
            .collect();
        format!(
            "{}/video/:/transcode/universal/start.m3u8?{}",
            self.uri,
            query.join("&")
        )
    }

    pub fn stop_transcode(&self, c: &Client, session: &str) {
        if self.is_jellyfin() {
            return jellyfin::stop_transcode(self, c, session);
        }
        let url = format!(
            "{}/video/:/transcode/universal/stop?session={}",
            self.uri,
            encode(session)
        );
        if let Err(e) = c.get(&url, Some(&self.token)).call().map(drain) {
            log::debug!("{} stop transcode {session}: {e}", self.name);
        }
    }

    pub fn release_transcode(
        &self,
        c: &Client,
        key: &str,
        time_ms: u64,
        duration_ms: u64,
        session: &str,
    ) {
        // Plex answers 400 to a new transcode while the old playback is still reported as active
        self.timeline(
            c,
            key,
            PlayState::Stopped,
            time_ms,
            duration_ms,
            Some(session),
        );
        self.stop_transcode(c, session);
    }
}

pub struct Quality {
    pub kbps: u32,
    pub height: u32,
    pub resolution: &'static str,
    pub quality: u8,
    pub label: &'static str,
}

pub const QUALITIES: &[Quality] = &[
    Quality {
        kbps: 20000,
        height: 1080,
        resolution: "1920x1080",
        quality: 100,
        label: "1080p (High)",
    },
    Quality {
        kbps: 12000,
        height: 1080,
        resolution: "1920x1080",
        quality: 90,
        label: "1080p (Medium)",
    },
    Quality {
        kbps: 10000,
        height: 1080,
        resolution: "1920x1080",
        quality: 75,
        label: "1080p",
    },
    Quality {
        kbps: 8000,
        height: 1080,
        resolution: "1920x1080",
        quality: 60,
        label: "1080p (Low)",
    },
    Quality {
        kbps: 4000,
        height: 720,
        resolution: "1280x720",
        quality: 100,
        label: "720p (High)",
    },
    Quality {
        kbps: 3000,
        height: 720,
        resolution: "1280x720",
        quality: 75,
        label: "720p (Medium)",
    },
    Quality {
        kbps: 2000,
        height: 720,
        resolution: "1280x720",
        quality: 60,
        label: "720p",
    },
    Quality {
        kbps: 1500,
        height: 480,
        resolution: "720x480",
        quality: 60,
        label: "480p",
    },
    Quality {
        kbps: 720,
        height: 320,
        resolution: "576x320",
        quality: 40,
        label: "320p",
    },
];

impl Quality {
    pub fn find(kbps: u32) -> Option<&'static Quality> {
        QUALITIES.iter().find(|q| q.kbps == kbps)
    }

    pub fn covers(&self, m: &Media) -> bool {
        matches!((m.bitrate, m.height), (Some(b), Some(h)) if b <= u64::from(self.kbps) && h <= u64::from(self.height))
    }
}

pub fn fmt_bitrate(kbps: u64) -> String {
    if kbps >= 1000 {
        format!("{:.1} Mbps", kbps as f64 / 1000.0).replace(".0 ", " ")
    } else {
        format!("{kbps} kbps")
    }
}

pub fn quality_label(kbps: u32, original: Option<&str>) -> String {
    match (Quality::find(kbps), original) {
        (Some(q), _) => format!("{} · {}", q.label, fmt_bitrate(u64::from(q.kbps))),
        (None, Some(source)) => format!("Original · {source}"),
        (None, None) => "Original".into(),
    }
}

pub const SPEEDS: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

pub fn speed_label(speed: f64) -> String {
    if speed == 1.0 {
        "Normal".into()
    } else {
        format!("{speed}×")
    }
}

pub fn channel_layout(channels: u32) -> String {
    match channels {
        1 => "Mono".into(),
        2 => "Stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n}ch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_labels_tell_same_language_subtitles_apart() {
        let label = |json: &str| serde_json::from_str::<Stream>(json).unwrap().track_label(1);
        assert_eq!(
            label(
                r#"{"title":"Dialogue","displayTitle":"English","extendedDisplayTitle":"Dialogue (English PGS)"}"#
            ),
            "Dialogue (English PGS)"
        );
        assert_eq!(label(r#"{"displayTitle":"English"}"#), "English");
        assert_eq!(label("{}"), "Track 2");
    }

    #[test]
    fn timeline_reply_carries_owner_termination() {
        let stopped =
            br#"{"MediaContainer":{"size":0,"terminationCode":2006,"terminationText":"Bedtime"}}"#;
        assert_eq!(termination(stopped).as_deref(), Some("Bedtime"));
        let silent = br#"{"MediaContainer":{"size":0,"terminationCode":2006}}"#;
        assert!(termination(silent).is_some());
        assert_eq!(termination(br#"{"MediaContainer":{"size":0}}"#), None);
        assert_eq!(termination(b""), None);
    }

    #[test]
    fn card_text_lines_skip_missing_parts() {
        let movie = Item {
            kind: ItemKind::Movie,
            audience_rating: Some(8.0),
            year: Some(2010),
            ..Default::default()
        };
        assert_eq!(movie.meta_line(), "Movie · ★ 8.0 · 2010");
        assert_eq!(movie.list_meta(), "2010 · ★ 8.0");
        let ep = Item {
            title: "Pilot".into(),
            index: Some(1),
            duration: Some(3_000_000),
            ..Default::default()
        };
        assert_eq!(ep.episode_title(), "1. Pilot");
        assert_eq!(ep.episode_meta(), "50m");
        assert_eq!(fmt_duration(95 * 60_000), "1h 35m");
        let person = PersonInfo {
            born: "1970".into(),
            birthplace: "Oslo".into(),
            ..Default::default()
        };
        assert_eq!(
            person.facts(),
            [
                ("Born", "1970".to_owned()),
                ("Birthplace", "Oslo".to_owned())
            ]
        );
    }

    #[test]
    fn show_details_carry_seasons_and_discover_watchlist_state() {
        let json = r#"{"MediaContainer":{"Metadata":[{"ratingKey":"1","type":"show","guid":"plex://show/5d9c","watchlistedAt":1786839675,"Children":{"size":1,"Metadata":[{"ratingKey":"2","type":"season","index":1}]}}]}}"#;
        let it = serde_json::from_str::<Envelope<Container>>(json)
            .unwrap()
            .media_container
            .metadata
            .remove(0);
        assert_eq!(it.children.metadata[0].rating_key, "2");
        assert_eq!(it.known_watchlisted(DISCOVER_ID), Some(true));
        assert_eq!(it.known_watchlisted("srv"), None);
        assert_eq!(Item::default().known_watchlisted(DISCOVER_ID), Some(false));
    }

    #[test]
    fn trailers_play_their_best_video_variant() {
        let master = [
            "#EXTM3U",
            r#"#EXT-X-STREAM-INF:BANDWIDTH=154000,CODECS="mp4a.40.2,avc1.4D401F",RESOLUTION=320x240"#,
            "https://cdn/v0.m3u8",
            r#"#EXT-X-STREAM-INF:BANDWIDTH=1640000,CODECS="mp4a.40.2,avc1.4D401F",RESOLUTION=720x540"#,
            "https://cdn/v4.m3u8",
            r#"#EXT-X-STREAM-INF:BANDWIDTH=2000000,CODECS="mp4a.40.2""#,
            "https://cdn/audio.m3u8",
        ]
        .join("\n");
        assert_eq!(best_variant(&master), Some("https://cdn/v4.m3u8"));
        let relative = [
            "#EXTM3U",
            "#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=1x1",
            "rel.m3u8",
        ]
        .join("\n");
        assert_eq!(best_variant(&relative), None);
        let srv = Server {
            uri: "http://h".into(),
            token: "t".into(),
            ..Default::default()
        };
        assert_eq!(srv.media_url("https://cdn/v4.m3u8"), "https://cdn/v4.m3u8");
    }

    #[test]
    fn discover_part_and_stream_ids_are_not_numbers() {
        let part: Part = serde_json::from_str(
            r#"{"id":"65a6ee7de93b86d9513a9940","Stream":[{"id":"65a6ee7de93b86d9513a9941"}]}"#,
        )
        .unwrap();
        assert_eq!(part.id, None);
        assert_eq!(part.stream[0].id, None);
        let part: Part = serde_json::from_str(r#"{"id":42,"Stream":[{"id":"7"}]}"#).unwrap();
        assert_eq!(part.id, Some(42));
        assert_eq!(part.stream[0].id, Some(7));
    }

    #[test]
    fn play_skips_specials_unless_nothing_else_exists() {
        let season = |key: &str, index: i64, watched: bool| Item {
            rating_key: key.into(),
            kind: ItemKind::Season,
            index: Some(index),
            leaf_count: Some(2),
            viewed_leaf_count: Some(if watched { 2 } else { 0 }),
            ..Default::default()
        };
        let pick = |children: &[Item]| next_child(children).map(|i| i.rating_key.clone());
        let normal = [
            season("s0", 0, false),
            season("s1", 1, true),
            season("s2", 2, false),
        ];
        assert_eq!(pick(&normal).as_deref(), Some("s2"));
        let all_watched = [
            season("s0", 0, true),
            season("s1", 1, true),
            season("s2", 2, true),
        ];
        assert_eq!(pick(&all_watched).as_deref(), Some("s1"));
        let only_specials_left = [season("s0", 0, false), season("s1", 1, true)];
        assert_eq!(
            pick(&only_specials_left).as_deref(),
            Some("s1"),
            "unwatched specials do not outrank a rewatch from season 1"
        );
        assert_eq!(pick(&[season("s0", 0, true)]).as_deref(), Some("s0"));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn only_https_plex_direct_addresses_are_retried_from_memory() {
        assert!(is_plex_direct_https(
            "https://45-56-96-162.abc.plex.direct:8443"
        ));
        assert!(!is_plex_direct_https(
            "http://45-56-96-162.abc.plex.direct:8443"
        ));
        assert!(!is_plex_direct_https("https://45.56.96.162:8443"));
        assert!(!is_plex_direct_https("https://evil.com/x.plex.direct"));
        assert!(!is_plex_direct_https("https://plex.direct.evil.com"));
    }

    #[test]
    fn a_working_connection_waits_only_for_better_tiers() {
        let tiers = [0, 1, 1, 2];
        let ok = |s: &str| Some(s.to_owned());
        let pending_local = best_connection(
            &tiers,
            &[false, false, true, false],
            &[None, None, ok("b"), None],
        );
        assert_eq!(pending_local, None);
        let peer_still_pending = best_connection(
            &tiers,
            &[true, false, true, false],
            &[None, None, ok("b"), None],
        );
        assert_eq!(peer_still_pending, Some(2));
        let both_ready = best_connection(
            &tiers,
            &[true, true, true, false],
            &[None, ok("a"), ok("b"), None],
        );
        assert_eq!(both_ready, Some(1));
    }

    #[test]
    fn recent_hub_lists_open_on_their_date_sort() {
        assert_eq!(
            initial_sort(
                "/library/sections/1/all?sort=originallyAvailableAt:desc&originallyAvailableAt>=-1y"
            ),
            Some(Sort::Released)
        );
        assert_eq!(
            initial_sort("/hubs/home/recentlyAdded?type=1&sectionID=1"),
            Some(Sort::Added)
        );
        assert_eq!(initial_sort("latest:abc"), Some(Sort::Added));
        assert_eq!(
            initial_sort("/library/sections/1/all?sort=lastViewedAt:desc"),
            None
        );
        assert_eq!(initial_sort("/hubs/continueWatching/items"), None);
    }

    #[test]
    fn hub_lists_sort_with_missing_values_last() {
        let a = Item {
            added_at: Some(5),
            audience_rating: Some(7.),
            year: Some(1999),
            ..Item {
                rating_key: "a".into(),
                kind: ItemKind::Movie,
                title: "beta".into(),
                ..Default::default()
            }
        };
        let b = Item {
            audience_rating: Some(9.),
            originally_available_at: "2005-01-02".into(),
            ..Item {
                rating_key: "b".into(),
                kind: ItemKind::Movie,
                title: "Alpha".into(),
                ..Default::default()
            }
        };
        let c = Item {
            added_at: Some(9),
            grandparent_title: "Gamma".into(),
            ..Item {
                rating_key: "c".into(),
                kind: ItemKind::Episode,
                title: "Aardvark".into(),
                ..Default::default()
            }
        };
        let keys = |sort: Sort| {
            let mut v = vec![&a, &b, &c];
            sort_items(&mut v, sort);
            v.iter()
                .map(|it| it.rating_key.as_str())
                .collect::<String>()
        };
        assert_eq!(keys(Sort::Title), "bac");
        assert_eq!(keys(Sort::Added), "cab");
        assert_eq!(keys(Sort::Released), "bac");
        assert_eq!(keys(Sort::Rating), "bac");
    }

    #[test]
    fn letter_starts_count_groups_before_the_letter() {
        let json = r##"{"MediaContainer":{"Directory":[{"key":"%23","title":"#","size":3},{"key":"A","title":"A","size":5},{"key":"C","title":"C","size":2},{"key":"É","title":"É","size":4}]}}"##;
        let first: Envelope<FirstCharacters> = serde_json::from_str(json).unwrap();
        let groups = &first.media_container.groups;
        assert_eq!(titles_before(groups, '#'), 0);
        assert_eq!(titles_before(groups, 'A'), 3);
        assert_eq!(titles_before(groups, 'B'), 8);
        assert_eq!(titles_before(groups, 'C'), 8);
        assert_eq!(titles_before(groups, 'Z'), 10);
    }

    #[test]
    fn parses_metadata_container() {
        let json = r#"{"MediaContainer":{"size":1,"totalSize":40,"Metadata":[{"ratingKey":"7","type":"episode","title":"Pilot","parentIndex":1,"index":2,"duration":1000,"viewOffset":250,"Media":[{"Part":[{"key":"/library/parts/1/file.mkv","Stream":[{"streamType":3,"key":"/library/streams/9","codec":"srt","languageCode":"eng","displayTitle":"English","forced":true}]}]}]}]}}"#;
        let ct: Envelope<Container> = serde_json::from_str(json).unwrap();
        let it = &ct.media_container.metadata[0];
        assert_eq!(ct.media_container.total_size, Some(40));
        assert_eq!(it.episode_label(), "S1 · E2");
        assert_eq!(it.progress(), 0.25);
        assert_eq!(it.media[0].part[0].stream[0].key, "/library/streams/9");
        assert!(it.media[0].part[0].stream[0].forced);
    }

    #[test]
    fn parses_related_hubs_inline_with_metadata() {
        let json = r#"{"MediaContainer":{"size":1,"Metadata":[{"ratingKey":"5","type":"show","Related":{"Hub":[{"title":"More with Yoko Hikasa","hubIdentifier":"actor","Metadata":[{"ratingKey":"8","type":"show"}]},{"title":"Empty","Metadata":[]}]}}]}}"#;
        let ct: Envelope<Container> = serde_json::from_str(json).unwrap();
        let it = ct.media_container.metadata.into_iter().next().unwrap();
        let srv = Server::default();
        let ctx = Ctx::new(Client::new("c".into()), Source::Cache);
        let (hubs, cast) = srv.detail_rows(&ctx, &it).unwrap();
        assert_eq!(hubs.len(), 1);
        assert_eq!(hubs[0].title, "More with Yoko Hikasa");
        assert_eq!(hubs[0].metadata[0].rating_key, "8");
        assert!(cast.is_empty());
    }

    #[test]
    fn hub_keys_escape_only_characters_invalid_in_uris() {
        assert_eq!(
            escape_uri("/library/sections/1/all?sort=a:desc&originallyAvailableAt>=-1y&t=a b%20"),
            "/library/sections/1/all?sort=a:desc&originallyAvailableAt%3E=-1y&t=a%20b%20"
        );
    }

    #[test]
    fn merge_continue_interleaves_servers_by_recency() {
        let it = |key: &str, guid: &str, at: Option<i64>| Item {
            rating_key: key.into(),
            guid: guid.into(),
            last_viewed_at: at,
            ..Default::default()
        };
        let a = [
            it("1", "plex://movie/x", Some(300)),
            it("2", "", None),
            it("3", "", Some(100)),
        ];
        let b = [
            it("1", "", Some(400)),
            it("9", "plex://movie/x", Some(250)),
            it("8", "", Some(200)),
        ];
        let merged: Vec<_> = merge_continue(&[("a", &a[..]), ("b", &b[..])])
            .into_iter()
            .map(|(s, it)| format!("{s}{}", it.rating_key))
            .collect();
        assert_eq!(merged, ["b1", "a1", "a2", "b8", "a3"]);
        assert!(merge_continue(&[("a", &[][..])]).is_empty());
    }

    fn movie(key: &str, title: &str, year: i64, guids: &[&str], at: i64) -> Item {
        Item {
            rating_key: key.into(),
            kind: ItemKind::Movie,
            title: title.into(),
            year: Some(year),
            guids: guids.iter().map(|g| Guid { id: (*g).into() }).collect(),
            view_offset: Some(1),
            last_viewed_at: Some(at),
            ..Default::default()
        }
    }

    fn episode(key: &str, show: &str, s: i64, e: i64, at: Option<i64>) -> Item {
        Item {
            rating_key: key.into(),
            kind: ItemKind::Episode,
            grandparent_title: show.into(),
            parent_index: Some(s),
            index: Some(e),
            view_offset: at.map(|_| 1),
            last_viewed_at: at,
            ..Default::default()
        }
    }

    fn merged(lists: &[(&str, &[Item])]) -> Vec<String> {
        merge_continue(lists)
            .into_iter()
            .map(|(s, it)| format!("{s}{}", it.rating_key))
            .collect()
    }

    #[test]
    fn merge_continue_matches_movies_across_backends() {
        let plex = [
            movie("1", "Arrival", 2016, &["imdb://tt2543164"], 100),
            movie("2", "Heat", 1995, &[], 90),
            movie("3", "Dune", 2021, &["tmdb://438631"], 80),
        ];
        let jf = [
            movie("a", "Arrival (2016)", 2016, &["imdb://tt2543164"], 200),
            movie("b", "Heat", 1995, &["tmdb://949"], 50),
            movie("c", "Dune", 2021, &["tmdb://1"], 40),
            movie("d", "Heat", 1986, &[], 30),
        ];
        assert_eq!(
            merged(&[("p", &plex[..]), ("j", &jf[..])]),
            ["ja", "p2", "p3", "jc", "jd"]
        );
    }

    #[test]
    fn merge_continue_keeps_the_furthest_episode_of_a_show() {
        let jf = [
            episode("j3", "Severance", 1, 3, Some(300)),
            movie("m", "Heat", 1995, &[], 250),
            episode("j9", "Other Show", 1, 9, None),
        ];
        let plex = [
            episode("p7", "Severance", 1, 7, Some(100)),
            episode("p2", "Other Show", 2, 1, Some(90)),
        ];
        assert_eq!(
            merged(&[("j", &jf[..]), ("p", &plex[..])]),
            ["pp7", "jm", "pp2"]
        );
        let same = [episode("p4", "Severance", 1, 4, Some(100))];
        let next = [
            episode("j4", "Severance", 1, 4, None),
            movie("x", "Heat", 1995, &[], 500),
        ];
        assert_eq!(merged(&[("j", &next[..]), ("p", &same[..])]), ["jx", "pp4"]);
    }

    #[test]
    fn merge_continue_never_collapses_one_servers_list() {
        let jf = [
            episode("1", "Severance", 1, 3, Some(300)),
            episode("2", "Severance", 1, 5, Some(200)),
            episode("2", "Severance", 1, 5, Some(200)),
        ];
        assert_eq!(merged(&[("j", &jf[..])]), ["j1", "j2"]);
    }

    #[test]
    fn continue_row_keeps_the_home_hub_only_while_it_lists_everything() {
        let prefs = crate::settings::Settings::default().card_prefs();
        let home = Hub {
            id: "continueWatching".into(),
            key: "/hubs/continue".into(),
            title: "Keep Watching".into(),
            kind: ItemKind::Movie,
            metadata: vec![movie("1", "Arrival", 2016, &[], 100)],
            more: true,
        };
        let remote = [movie("9", "Heat", 1995, &[], 200)];
        let row = continue_row("h", &home, [("h", &[][..])], &prefs).unwrap();
        assert_eq!(
            (row.title, row.key, row.more, row.wide),
            ("Keep Watching", "/hubs/continue", true, true)
        );
        let row = continue_row("h", &home, [("r", &remote[..])], &prefs).unwrap();
        assert_eq!((row.key, row.more), ("", false));
        assert_eq!(
            row.items
                .iter()
                .map(|&(s, it)| format!("{s}{}", it.rating_key))
                .collect::<Vec<_>>(),
            ["r9", "h1"]
        );
        let none = Hub::default();
        let row = continue_row("h", &none, [("r", &remote[..])], &prefs).unwrap();
        assert_eq!(
            (row.title, row.key, row.wide),
            ("Continue Watching", "", true)
        );
        assert!(continue_row("h", &none, [], &prefs).is_none());
    }

    #[test]
    fn resume_needs_five_seconds_and_less_than_95_percent() {
        let at = |offset: u64| Item {
            view_offset: Some(offset),
            duration: Some(100_000),
            ..Default::default()
        };
        assert_eq!(at(5_000).resume_ms(), None);
        assert_eq!(at(5_001).resume_ms(), Some(5_001));
        assert_eq!(at(94_000).resume_ms(), Some(94_000));
        assert_eq!(at(95_000).resume_ms(), None);
        assert_eq!(Item::default().resume_ms(), None);
    }

    #[test]
    fn external_subtitles_are_keyed_text_streams() {
        let s = |stream_type, key: &str| Stream {
            stream_type,
            key: key.into(),
            ..Default::default()
        };
        assert!(s(StreamKind::Subtitle, "/library/streams/1").is_external_subtitle());
        assert!(!s(StreamKind::Subtitle, "").is_external_subtitle());
        assert!(!s(StreamKind::Audio, "/library/streams/2").is_external_subtitle());
    }

    #[test]
    fn stream_kind_round_trips_plex_numbers() {
        let kinds: Vec<StreamKind> = serde_json::from_str("[1, 2, 3, 4]").unwrap();
        assert_eq!(
            kinds,
            [
                StreamKind::Video,
                StreamKind::Audio,
                StreamKind::Subtitle,
                StreamKind::Other
            ]
        );
        assert_eq!(serde_json::to_string(&kinds[2]).unwrap(), "3");
    }

    #[test]
    fn hub_more_reads_bools_and_defaults_off() {
        let more = |json: &str| serde_json::from_str::<Hub>(json).unwrap().more;
        assert!(more(r#"{"more":true}"#));
        assert!(more(r#"{"more":1}"#));
        assert!(!more(r#"{"more":false}"#));
        assert!(!more("{}"));
    }

    #[test]
    fn continue_hubs_detected_by_any_id() {
        for id in [
            "home.continue",
            "continueWatching",
            "home.ondeck",
            "home.onDeck",
            "movie.inprogress.1",
            "tv.ondeck.2",
        ] {
            assert!(
                Hub {
                    id: id.into(),
                    ..Default::default()
                }
                .is_continue(),
                "{id}"
            );
        }
        assert!(
            !Hub {
                id: "home.movies.recent".into(),
                ..Default::default()
            }
            .is_continue()
        );
    }

    #[test]
    fn episodes_collapse_into_their_show() {
        let ep = Item {
            kind: ItemKind::Episode,
            rating_key: "9".into(),
            grandparent_rating_key: "1".into(),
            grandparent_title: "Dexter".into(),
            ..Default::default()
        };
        let show = ep.into_show();
        assert_eq!(
            (show.kind, show.rating_key.as_str(), show.title.as_str()),
            (ItemKind::Show, "1", "Dexter")
        );
    }

    #[test]
    fn only_a_rejected_token_means_the_sign_in_expired() {
        assert_eq!(
            DiscoveryError::from(ureq::Error::StatusCode(401)),
            DiscoveryError::SignInExpired
        );
        for e in [ureq::Error::StatusCode(503), ureq::Error::HostNotFound] {
            assert!(matches!(DiscoveryError::from(e), DiscoveryError::Failed(_)));
        }
    }

    #[test]
    fn auth_url_encodes_the_forward_url() {
        let client = Client::new("c".into());
        let plain =
            "https://app.plex.tv/auth#?clientID=c&code=abc&context%5Bdevice%5D%5Bproduct%5D=Plaivo";
        assert_eq!(client.auth_url("abc", None), plain);
        assert_eq!(
            client.auth_url("abc", Some("https://plaivo.app/signed-in")),
            format!("{plain}&forwardUrl=https%3A%2F%2Fplaivo.app%2Fsigned-in")
        );
    }

    #[test]
    fn encode_escapes_reserved_characters() {
        assert_eq!(encode("a b/c:d"), "a%20b%2Fc%3Ad");
    }

    #[test]
    fn parses_search_results() {
        let json = r#"{"MediaContainer":{"SearchResult":[{"score":0.9,"Metadata":{"ratingKey":"5","type":"movie","title":"X"}}],"SearchResults":[{"SearchResult":[{"Metadata":{"ratingKey":"abc","guid":"plex://show/1","type":"show","title":"Y"}}]}]}}"#;
        let ct: Envelope<Container> = serde_json::from_str(json).unwrap();
        assert_eq!(ct.media_container.search_result[0].score, Some(0.9));
        assert_eq!(
            ct.media_container.search_results[0].search_result[0]
                .metadata
                .as_ref()
                .unwrap()
                .guid,
            "plex://show/1"
        );
    }

    #[test]
    fn kinds_fall_back_to_other_and_round_trip() {
        let it: Item = serde_json::from_str(
            r#"{"type":"artist","Marker":[{"type":"recap"},{"type":"commercial"}]}"#,
        )
        .unwrap();
        assert_eq!(it.kind, ItemKind::Other);
        assert_eq!(
            it.marker
                .iter()
                .map(|m| m.kind.labels().map(|l| l.skipped))
                .collect::<Vec<_>>(),
            [None, Some("Skipped Ad")]
        );
        let season = Item {
            kind: ItemKind::Season,
            ..Default::default()
        };
        let json = serde_json::to_string(&season).unwrap();
        assert!(json.contains(r#""type":"season""#));
        assert_eq!(
            serde_json::from_str::<Item>(&json).unwrap().kind,
            ItemKind::Season
        );
    }

    #[test]
    fn quality_speed_and_channel_labels() {
        assert_eq!(quality_label(8000, Some("x")), "1080p (Low) · 8 Mbps");
        assert_eq!(
            quality_label(0, Some("4K · 60 Mbps")),
            "Original · 4K · 60 Mbps"
        );
        assert_eq!(quality_label(1234, None), "Original");
        assert_eq!(
            SPEEDS.map(speed_label)[..],
            ["0.5×", "0.75×", "Normal", "1.25×", "1.5×", "1.75×", "2×"]
        );
        assert_eq!(
            [1, 2, 6, 8, 3].map(channel_layout),
            ["Mono", "Stereo", "5.1", "7.1", "3ch"]
        );
    }

    #[test]
    fn markers_and_quality() {
        let json = r#"{"MediaContainer":{"Metadata":[{"ratingKey":"7","Marker":[{"type":"intro","startTimeOffset":1000,"endTimeOffset":60000}],"Media":[{"bitrate":3100,"height":1080}]}]}}"#;
        let ct: Envelope<Container> = serde_json::from_str(json).unwrap();
        let it = &ct.media_container.metadata[0];
        assert_eq!(
            (it.marker[0].kind, it.marker[0].end_time_offset),
            (MarkerKind::Intro, 60000)
        );
        assert!(Quality::find(4000).unwrap().covers(&Media {
            bitrate: Some(3100),
            height: Some(720),
            ..Default::default()
        }));
        assert!(!Quality::find(4000).unwrap().covers(&it.media[0]));
        assert_eq!(
            (fmt_bitrate(3100), fmt_bitrate(20000), fmt_bitrate(720)),
            ("3.1 Mbps".into(), "20 Mbps".into(), "720 kbps".into())
        );
    }

    #[test]
    fn transcode_url_burns_only_embedded_subtitles() {
        let srv = Server {
            name: "s".into(),
            id: "i".into(),
            uri: "http://h".into(),
            token: "t".into(),
            owned: true,
            ..Default::default()
        };
        let stream = |stream_type, id, key: &str| Stream {
            stream_type,
            id: Some(id),
            key: key.into(),
            ..Default::default()
        };
        let media = Media {
            part: vec![Part {
                stream: vec![
                    stream(StreamKind::Audio, 11, ""),
                    stream(StreamKind::Audio, 12, ""),
                    stream(StreamKind::Subtitle, 21, "/library/streams/21"),
                    stream(StreamKind::Subtitle, 22, ""),
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let transcode = |subtitle| {
            let picks = Picks {
                audio: Some(1),
                subtitle,
            };
            let (url, t) = srv.stream_url(
                &Client::new("c".into()),
                "7",
                &media,
                QUALITIES[0].kbps,
                true,
                "aac,mp3",
                picks,
            );
            (url, t.unwrap().burn)
        };
        let (url, burn) = transcode(Some(1));
        assert!(url.starts_with(
            "http://h/video/:/transcode/universal/start.m3u8?path=%2Flibrary%2Fmetadata%2F7&"
        ));
        assert!(url.contains("scopeName%3D%2A") && url.contains("audioCodec%3Daac%252Cmp3%29"));
        assert!(url.contains("&subtitles=burn&") && url.ends_with("&audioStreamID=12"));
        assert_eq!(burn, Some(1));
        let (url, burn) = transcode(Some(0));
        assert!(url.contains("&subtitles=none&"));
        assert_eq!(burn, None, "sidecar subtitles are loaded by the player");
    }

    #[test]
    fn people_search_hit() {
        let json = r#"{"MediaContainer":{"SearchResult":[{"score":0.9,"Directory":{"id":38797,"tag":"Anna Kendrick","tagKey":"5d776833eb5d26001f1e0245","type":"tag","tagType":6}}]}}"#;
        let d = serde_json::from_str::<Envelope<Container>>(json)
            .unwrap()
            .media_container
            .search_result
            .remove(0)
            .directory
            .unwrap();
        assert_eq!(
            (d.id.as_str(), d.tag.as_str(), d.tag_key.as_str()),
            ("38797", "Anna Kendrick", "5d776833eb5d26001f1e0245")
        );
    }

    #[test]
    fn person_info() {
        let json = r#"{"MediaContainer":{"Metadata":[{"summary":"Bio","bornAt":"1976-09-04T00:00:00Z","birthPlace":"Savannah, Georgia, USA"}]}}"#;
        let p = serde_json::from_str::<Envelope<People>>(json)
            .unwrap()
            .media_container
            .metadata
            .remove(0);
        assert_eq!(
            (p.summary.as_str(), &p.born[..10], p.birthplace.as_str()),
            ("Bio", "1976-09-04", "Savannah, Georgia, USA")
        );
    }

    #[test]
    fn detail_metadata() {
        let json = r#"{"MediaContainer":{"Metadata":[{"ratingKey":"7","guid":"plex://movie/5d77","type":"movie","primaryExtraKey":"/library/metadata/91","userRating":8.0,
            "Role":[{"id":38797,"tag":"Jacob Elordi","role":"Hig","thumb":"https://img/x.jpg"}],"Director":[{"tag":"Ridley Scott"}],
            "Rating":[{"image":"imdb://image.rating","value":6.3,"type":"audience"},{"image":"rottentomatoes://image.rating.rotten","value":4.1,"type":"critic"},{"image":"rottentomatoes://image.rating.upright","value":6.9,"type":"audience"},{"image":"themoviedb://image.rating","value":7.2,"type":"audience"}],
            "Image":[{"type":"coverPoster","url":"/p"},{"type":"clearLogo","url":"/library/metadata/7/clearLogo/1"}],
            "Extras":{"Metadata":[{"ratingKey":"90","type":"clip","subtype":"trailer"},{"ratingKey":"91","type":"clip","subtype":"trailer"}]},
            "Media":[{"videoResolution":"4k","videoCodec":"hevc","videoDynamicRange":"DV P8","Part":[{"Stream":[{"streamType":2,"displayTitle":"Commentary"},{"streamType":2,"displayTitle":"English (EAC3 5.1)","selected":true},{"streamType":3,"displayTitle":"English (SRT)"}]}]}]}]}}"#;
        let it = serde_json::from_str::<Envelope<Container>>(json)
            .unwrap()
            .media_container
            .metadata
            .remove(0);
        let labels: Vec<String> = it
            .rating_labels()
            .into_iter()
            .map(|(s, v)| format!("{s:?} {v}"))
            .collect();
        assert_eq!(
            labels,
            ["Imdb 6.3", "Critics 41%", "Audience 69%", "Tmdb 72%"]
        );
        let audio = |codec: &str, ch| {
            Item {
                media: vec![Media {
                    audio_codec: codec.into(),
                    audio_channels: ch,
                    ..Default::default()
                }],
                ..Default::default()
            }
            .audio_label()
        };
        assert_eq!(
            (
                audio("eac3", Some(6)),
                audio("aac", Some(2)),
                audio("truehd", None)
            ),
            ("EAC3 5.1".into(), "AAC 2.0".into(), "TRUEHD".into())
        );
        assert_eq!(
            (it.logo(), it.plex_guid(), it.user_rating),
            ("/library/metadata/7/clearLogo/1", Some("5d77"), Some(8.0))
        );
        assert_eq!(
            it.trailer(),
            Some("91"),
            "primary extra wins over the first trailer"
        );
        assert_eq!(
            it.media_line(0),
            "4K · HEVC · DV P8 · English (EAC3 5.1) · English (SRT)"
        );
        assert_eq!(
            (
                it.role[0].id.as_str(),
                it.role[0].role.as_str(),
                it.director[0].tag.as_str()
            ),
            ("38797", "Hig", "Ridley Scott")
        );
        assert_eq!(
            Item {
                audience_rating: Some(7.25),
                ..Default::default()
            }
            .rating_labels(),
            [(RatingSource::Stars, "7.2".to_owned())]
        );
        assert_eq!(
            Item {
                guid: "com.plexapp.agents.imdb://tt1".into(),
                ..Default::default()
            }
            .plex_guid(),
            None
        );
    }

    #[test]
    fn watchlist_state_reads_object_or_array_user_state() {
        let state = |s: &str| watchlisted_in(&serde_json::from_str(s).unwrap());
        assert!(state(
            r#"{"MediaContainer":{"UserState":{"watchlistedAt":{"value":1731000000}}}}"#
        ));
        assert!(state(
            r#"{"MediaContainer":{"UserState":[{"watchlistedAt":1731000000}]}}"#
        ));
        assert!(!state(
            r#"{"MediaContainer":{"UserState":{"viewCount":0}}}"#
        ));
    }

    #[test]
    fn parses_subtitle_search_results() {
        let json = r#"{"MediaContainer":{"size":2,"Stream":[{"id":1,"key":"/sync/subtitles/abc","codec":"srt","languageCode":"en","language":"English","providerTitle":"OpenSubtitles","displayTitle":"English (SRT)","hearingImpaired":"1","perfectMatch":true,"forced":0,"score":"8.5"},{"key":"/sync/subtitles/def","score":3}]}}"#;
        let r = serde_json::from_str::<Envelope<SubtitleResults>>(json)
            .unwrap()
            .media_container
            .stream;
        assert_eq!(
            (
                r[0].hearing_impaired,
                r[0].perfect_match,
                r[0].forced,
                r[0].score
            ),
            (true, true, false, Some(8.5))
        );
        assert_eq!(
            (
                r[0].provider_title.as_str(),
                r[1].score,
                r[1].codec.as_str()
            ),
            ("OpenSubtitles", Some(3.0), "")
        );
    }

    #[test]
    fn downloaded_subtitles_are_matched_to_their_search_result() {
        let media: Media = serde_json::from_str(
            r#"{"Part":[{"id":1,"Stream":[{"streamType":2},{"streamType":3,"codec":"mov_text"},{"streamType":3,"key":"/library/streams/163719","sourceKey":"/library/streams/5089554","score":"9177"}]}]}"#,
        )
        .unwrap();
        let find = |json: &str| media.downloaded_subtitle(&serde_json::from_str(json).unwrap());
        assert_eq!(
            find(r#"{"key":"/library/streams/163750","sourceKey":"/library/streams/5089554"}"#),
            Some(1)
        );
        assert_eq!(
            find(r#"{"key":"/library/streams/163719","sourceKey":"/library/streams/10055512"}"#),
            None
        );
        assert_eq!(find(r#"{"key":"/library/streams/163750"}"#), None);
    }

    #[test]
    fn a_new_subtitle_is_found_by_its_position_among_the_subtitles() {
        let part: Part = serde_json::from_str(
            r#"{"id":1,"Stream":[{"streamType":2},{"streamType":3,"codec":"pgs"},{"streamType":3,"key":"/library/streams/1"},{"streamType":3,"key":"/library/streams/2"}]}"#,
        )
        .unwrap();
        let found = |known: &[&str]| {
            part.subtitle_missing_from(known)
                .map(|(i, s)| (i, s.key.as_str()))
        };
        assert_eq!(
            found(&["/library/streams/1"]),
            Some((2, "/library/streams/2"))
        );
        assert_eq!(found(&["/library/streams/1", "/library/streams/2"]), None);
    }

    #[test]
    fn subtitle_labels_show_the_score_and_tags() {
        let result = SubtitleResult {
            display_title: "English (SRT)".into(),
            provider_title: "OpenSubtitles".into(),
            score: Some(91.6),
            perfect_match: true,
            hearing_impaired: true,
            ..Default::default()
        };
        assert_eq!(result.label(), "English (SRT)");
        assert_eq!(
            result.detail(),
            "OpenSubtitles · Score 92 · Perfect match · SDH"
        );
        assert_eq!(external_label(Some(91.6)), "External (Score 92)");
        assert_eq!(external_label(None), "External");
    }

    #[test]
    fn transcoded_subtitles_say_how_they_are_shown() {
        let burned = Stream {
            stream_type: StreamKind::Subtitle,
            ..Default::default()
        };
        let plain = Stream {
            key: "/library/streams/1".into(),
            ..burned.clone()
        };
        let scored = Stream {
            score: Some(50.),
            ..plain.clone()
        };
        assert_eq!(burned.transcode_subtitle_detail(), "Burned in");
        assert_eq!(plain.transcode_subtitle_detail(), "");
        assert_eq!(scored.transcode_subtitle_detail(), "External (Score 50)");
    }

    #[test]
    fn media_urls_keep_existing_queries() {
        let srv = Server {
            uri: "http://h".into(),
            token: "t".into(),
            ..Default::default()
        };
        assert_eq!(
            srv.media_url("/library/parts/1/file.mkv"),
            "http://h/library/parts/1/file.mkv?X-Plex-Token=t"
        );
        assert_eq!(
            srv.media_url("/services/iva/assets/9/video.mp4?fmt=4&bitrate=5000"),
            "http://h/services/iva/assets/9/video.mp4?fmt=4&bitrate=5000&X-Plex-Token=t"
        );
    }

    #[test]
    fn watchlist_sorts_recently_added_by_watchlisted_date() {
        assert_eq!(
            watchlist_path(false, Sort::Added),
            "/library/sections/watchlist/all?type=1&sort=watchlistedAt:desc&includeGuids=1"
        );
        assert_eq!(
            watchlist_path(true, Sort::Title),
            "/library/sections/watchlist/all?type=2&sort=titleSort&includeGuids=1"
        );
    }

    #[test]
    fn plex_user_prefers_the_friendly_name() {
        let user = |json: &str| PlexUser::from(serde_json::from_str::<User>(json).unwrap());
        assert_eq!(
            user(
                r#"{"id":1,"uuid":"a1b2","title":"t","username":"u","friendlyName":"Sam","thumb":"https://plex.tv/users/1/avatar?c=2"}"#
            ),
            PlexUser {
                id: "a1b2".into(),
                name: "Sam".into(),
                thumb: Some("https://plex.tv/users/1/avatar?c=2".into()),
            }
        );
        assert_eq!(
            user(r#"{"friendlyName":"","username":"u","thumb":""}"#),
            PlexUser {
                id: String::new(),
                name: "u".into(),
                thumb: None,
            }
        );
    }

    #[test]
    fn hero_and_suggestions_take_movies_and_shows_in_row_order() {
        let it = |key: &str, kind: ItemKind, art: &str| Item {
            rating_key: key.into(),
            kind,
            art: art.into(),
            ..Default::default()
        };
        let row = |server: &str, items: Vec<Item>| LibraryHub {
            server: server.into(),
            hub: Hub {
                metadata: items,
                ..Default::default()
            },
            ..Default::default()
        };
        let shows: Vec<Item> = (0..8)
            .map(|i| it(&format!("s{i}"), ItemKind::Show, "/a"))
            .collect();
        let hubs = [
            row(
                "a",
                vec![
                    it("ep", ItemKind::Episode, "/a"),
                    it("m2", ItemKind::Movie, "/a"),
                    it("bare", ItemKind::Movie, ""),
                    it("m2", ItemKind::Movie, "/a"),
                ],
            ),
            row("b", vec![it("m2", ItemKind::Movie, "/a")]),
            row("a", shows),
        ];
        let rows: Vec<(&LibraryHub, &str)> = hubs.iter().map(|h| (h, "")).collect();
        let picked: Vec<(&str, &str)> = pick_hero(&rows)
            .iter()
            .map(|(s, i)| (*s, i.rating_key.as_str()))
            .collect();
        assert_eq!(
            picked,
            [
                ("a", "m2"),
                ("b", "m2"),
                ("a", "s0"),
                ("a", "s1"),
                ("a", "s2"),
                ("a", "s3")
            ]
        );
        assert!(pick_hero(&[]).is_empty());
        let suggested: Vec<(&str, &str)> = pick_suggestions(&rows)
            .iter()
            .take(4)
            .map(|(s, i)| (*s, i.rating_key.as_str()))
            .collect();
        assert_eq!(
            suggested,
            [("a", "m2"), ("a", "bare"), ("b", "m2"), ("a", "s0")]
        );
    }

    #[test]
    fn home_rows_follow_server_then_library_order_and_name_servers_when_mixed() {
        let row = |server: &str, name: &str, section: &str, title: &str| LibraryHub {
            server: server.into(),
            server_name: name.into(),
            library: library_key(server, section),
            hub: Hub {
                title: title.into(),
                ..Default::default()
            },
        };
        let hubs = [
            row("b", "Beta", "1", "Recently Added in Movies"),
            row("a", "Alpha", "1", "Recently Added in Movies"),
            row("a", "Alpha", "2", "Recently Added in TV"),
            row("a", "Alpha", "3", "Recently Added in Anime"),
            row("gone", "Gone", "1", "Recently Added in Old"),
        ];
        let settings = Settings {
            library_order: vec!["a/2".into(), "a/1".into()],
            hidden_libraries: vec!["a/3".into()],
            ..Default::default()
        };
        let rows: Vec<(&str, &str)> = arrange_home(&hubs, &["a", "b"], &settings)
            .into_iter()
            .map(|(h, source)| (h.hub.title.as_str(), source))
            .collect();
        assert_eq!(
            rows,
            [
                ("Recently Added in TV", "Alpha"),
                ("Recently Added in Movies", "Alpha"),
                ("Recently Added in Movies", "Beta"),
            ]
        );
        assert!(
            arrange_home(&hubs, &["a"], &settings)
                .iter()
                .all(|(_, source)| source.is_empty())
        );
    }

    #[test]
    fn time_left_only_when_partly_watched() {
        let at = |offset: Option<u64>| Item {
            view_offset: offset,
            duration: Some(2 * 3_600_000),
            ..Default::default()
        };
        assert_eq!(
            at(Some(48 * 60_000)).time_left().as_deref(),
            Some("1h 12m left")
        );
        assert_eq!(
            at(Some(2 * 3_600_000 - 5 * 60_000)).time_left().as_deref(),
            Some("5m left")
        );
        assert_eq!(at(None).time_left(), None);
        assert_eq!(at(Some(0)).time_left(), None);
        assert_eq!(at(Some(2 * 3_600_000 - 59_000)).time_left(), None);
        assert_eq!(
            at(Some(2 * 3_600_000 - 60_000)).time_left().as_deref(),
            Some("1m left")
        );
    }

    #[test]
    fn discover_images_load_directly() {
        let discover = Client::new("c".into()).discover("t");
        assert_eq!(
            discover.image_url("https://image.tmdb.org/t/p/original/a.jpg", 300, 450),
            "https://image.tmdb.org/t/p/w342/a.jpg"
        );
        assert_eq!(
            discover.image_url("https://image.tmdb.org/t/p/original/b.jpg", 480, 270),
            "https://image.tmdb.org/t/p/w500/b.jpg"
        );
        assert_eq!(
            discover.image_url("https://image.tmdb.org/t/p/original/c.jpg", 1920, 1080),
            "https://image.tmdb.org/t/p/w1280/c.jpg"
        );
        assert_eq!(
            direct_image_url("https://image.tmdb.org/t/p/original/d.jpg", 780),
            "https://image.tmdb.org/t/p/w780/d.jpg"
        );
        assert_eq!(
            discover.image_url("https://metadata-static.plex.tv/p.jpg", 300, 450),
            "https://metadata-static.plex.tv/p.jpg"
        );
        assert!(
            discover
                .image_url("/library/metadata/1/thumb", 300, 450)
                .contains("/photo/:/transcode?")
        );
    }

    #[test]
    fn offline_servers_skip_the_cache() {
        let srv = Server {
            name: "nas".into(),
            id: "offline-test".into(),
            ..Default::default()
        };
        let ctx = Ctx::new(Client::new("c".into()), Source::Cache);
        set_down(&srv.id, true);
        assert_eq!(
            srv.try_fetch_cached(&ctx, "/library/sections").unwrap_err(),
            "nas is offline"
        );
        set_down(&srv.id, false);
        assert!(!is_down(&srv.id));
    }

    #[test]
    fn watched_rules() {
        let show = Item {
            leaf_count: Some(3),
            viewed_leaf_count: Some(3),
            ..Default::default()
        };
        let movie = Item {
            view_count: Some(1),
            ..Default::default()
        };
        assert!(show.is_watched() && movie.is_watched() && !Item::default().is_watched());
    }
}
