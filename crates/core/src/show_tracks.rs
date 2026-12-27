use crate::plex::Item;
use crate::prefs::TrackInfo;
use crate::store;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const SHOWS_KEPT: usize = 200;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleChoice {
    Off,
    Track(TrackInfo),
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct TrackChoices {
    pub audio: Option<TrackInfo>,
    pub subtitle: Option<SubtitleChoice>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    server: String,
    show: String,
    #[serde(flatten)]
    choices: TrackChoices,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(transparent)]
pub struct ShowTracks(Vec<Entry>);

static WRITES: store::Writes = store::Writes::new();

fn path() -> PathBuf {
    store::config_dir().join("show_tracks.json")
}

impl ShowTracks {
    pub fn load() -> Self {
        store::read_json(&path()).unwrap_or_default()
    }

    pub fn save_later(&self) -> impl FnOnce() + Send + 'static {
        WRITES.later(path(), self.clone())
    }

    pub fn flush(&self) {
        WRITES.flush(&path(), self);
    }

    pub fn choices(&self, server: &str, it: &Item) -> TrackChoices {
        self.position(server, &it.grandparent_rating_key)
            .map_or_default(|i| self.0[i].choices.clone())
    }

    pub fn choices_mut(&mut self, server: &str, show: &str) -> &mut TrackChoices {
        let entry = match self.position(server, show) {
            Some(i) => self.0.remove(i),
            None => Entry {
                server: server.to_owned(),
                show: show.to_owned(),
                choices: TrackChoices::default(),
            },
        };
        self.0.truncate(SHOWS_KEPT - 1);
        self.0.insert(0, entry);
        &mut self.0[0].choices
    }

    pub(crate) fn keep_servers(&mut self, keep: impl Fn(&str) -> bool) {
        self.0.retain(|e| keep(&e.server));
    }

    fn position(&self, server: &str, show: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|e| e.server == server && e.show == show)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(language: &str, title: &str) -> TrackInfo {
        TrackInfo {
            language: language.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    fn episode(show: &str) -> Item {
        Item {
            grandparent_rating_key: show.into(),
            ..Default::default()
        }
    }

    #[test]
    fn choices_belong_to_one_show_on_one_server_and_survive_a_round_trip() {
        let mut shows = ShowTracks::default();
        shows.choices_mut("s", "1").audio = Some(track("jpn", ""));
        shows.choices_mut("s", "1").subtitle =
            Some(SubtitleChoice::Track(track("eng", "Dialogue")));
        shows.choices_mut("s", "2").subtitle = Some(SubtitleChoice::Off);

        let json = serde_json::to_vec(&shows).unwrap();
        let shows: ShowTracks = serde_json::from_slice(&json).unwrap();

        assert_eq!(
            shows.choices("s", &episode("1")),
            TrackChoices {
                audio: Some(track("jpn", "")),
                subtitle: Some(SubtitleChoice::Track(track("eng", "Dialogue"))),
            }
        );
        assert_eq!(
            shows.choices("s", &episode("2")).subtitle,
            Some(SubtitleChoice::Off)
        );
        assert_eq!(
            shows.choices("other", &episode("1")),
            TrackChoices::default()
        );
        assert_eq!(shows.choices("s", &episode("")), TrackChoices::default());
    }

    #[test]
    fn the_longest_untouched_show_is_dropped_first() {
        let mut shows = ShowTracks::default();
        for i in 0..SHOWS_KEPT {
            shows.choices_mut("s", &i.to_string()).audio = Some(track("jpn", ""));
        }
        shows.choices_mut("s", "0").audio = Some(track("eng", ""));
        shows.choices_mut("s", "new").audio = Some(track("eng", ""));

        assert_eq!(shows.0.len(), SHOWS_KEPT);
        assert!(shows.choices("s", &episode("1")).audio.is_none());
        assert_eq!(
            shows.choices("s", &episode("0")).audio,
            Some(track("eng", ""))
        );
    }

    #[test]
    fn dropped_servers_take_their_shows_with_them() {
        let mut shows = ShowTracks::default();
        shows.choices_mut("plex", "1").audio = Some(track("jpn", ""));
        shows.choices_mut("jellyfin", "1").audio = Some(track("jpn", ""));
        shows.keep_servers(|s| s == "jellyfin");
        assert!(shows.choices("plex", &episode("1")).audio.is_none());
        assert!(shows.choices("jellyfin", &episode("1")).audio.is_some());
    }
}
