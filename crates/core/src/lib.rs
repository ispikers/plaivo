pub mod detail;
pub mod downloads;
pub mod jellyfin;
pub mod menu;
pub mod plex;
pub mod prefs;
pub mod search;
pub mod settings;
pub mod show_tracks;
pub mod store;
pub mod trackers;
pub mod watch_together;

use plex::Server;
use serde::{Deserialize, Serialize};
use settings::{LibraryPrefs, Settings};
use show_tracks::ShowTracks;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Account {
    pub client_id: String,
    pub token: Option<String>,
    #[serde(default)]
    pub plex_id: String,
    #[serde(default)]
    pub servers: Vec<Server>,
    #[serde(default)]
    pub jellyfin: Vec<Server>,
    #[serde(default)]
    pub signed_out_prefs: BTreeMap<String, LibraryPrefs>,
}

static ACCOUNT_WRITES: store::Writes = store::Writes::new();

impl Account {
    fn path() -> std::path::PathBuf {
        store::config_dir().join("config.json")
    }

    pub fn load() -> Self {
        let read = store::try_read_json::<Account>(&Self::path());
        let unread = read.is_err();
        let mut a = read.ok().flatten().unwrap_or_default();
        if a.client_id.is_empty() {
            use std::hash::{BuildHasher, RandomState};
            let rs = RandomState::new();
            a.client_id = format!("{:016x}{:016x}", rs.hash_one(1u8), rs.hash_one(2u8));
            if !unread {
                a.save();
            }
        }
        a
    }

    pub fn save(&self) {
        ACCOUNT_WRITES.now(&Self::path(), self);
    }

    pub fn save_later(&self) -> impl FnOnce() + Send + 'static {
        ACCOUNT_WRITES.later(Self::path(), self.clone())
    }

    pub fn flush(&self) {
        ACCOUNT_WRITES.flush(&Self::path(), self);
    }

    pub fn all_servers(&self) -> Vec<Server> {
        self.servers.iter().chain(&self.jellyfin).cloned().collect()
    }

    pub fn server(&self, id: &str) -> Option<&Server> {
        self.servers
            .iter()
            .chain(&self.jellyfin)
            .find(|s| s.id == id)
    }

    pub fn add_jellyfin(&mut self, srv: Server) {
        match self.jellyfin.iter_mut().find(|s| s.id == srv.id) {
            Some(old) => *old = srv,
            None => self.jellyfin.push(srv),
        }
    }

    pub fn is_other_plex_user(&self, id: &str) -> bool {
        !self.plex_id.is_empty() && self.plex_id != id
    }

    pub fn set_plex_id(&mut self, id: &str, settings: &mut Settings) -> bool {
        id.clone_into(&mut self.plex_id);
        let Some(prefs) = self.signed_out_prefs.remove(id) else {
            return false;
        };
        settings.restore_library_prefs(prefs);
        true
    }

    fn forget_plex(&mut self, settings: &mut Settings) {
        self.token = None;
        self.servers.clear();
        let prefs = settings.take_library_prefs(|server| self.server(server).is_some());
        let plex_id = std::mem::take(&mut self.plex_id);
        if !plex_id.is_empty() {
            self.signed_out_prefs.insert(plex_id, prefs);
        }
    }

    pub fn has_servers(&self) -> bool {
        self.token.is_some() || !self.jellyfin.is_empty()
    }
}

pub const CLIENT: &str = concat!("Plaivo/", env!("CARGO_PKG_VERSION"));

pub const DISK_CACHE_BYTES: u64 = 768 << 20;
pub(crate) const WATCHED_PCT: f64 = 90.0;

pub fn grid_columns(width: f32, card: f32, gap: f32) -> i32 {
    let pitch = card + gap;
    if ![width, card, gap].iter().all(|v| v.is_finite()) || pitch <= 0. {
        return 1;
    }
    ((width + gap) / pitch).ceil().max(1.) as i32
}

pub fn sign_out(account: &mut Account, settings: &mut Settings, tracks: &mut ShowTracks) {
    account.forget_plex(settings);
    tracks.keep_servers(|id| account.server(id).is_some());
    prefs::forget();
    if account.server(&settings.home_server).is_none() {
        settings.home_server.clear();
    }
    settings.recent_searches.clear();
    std::thread::spawn(store::clear_cache);
}

#[cfg(not(target_os = "android"))]
pub(crate) fn http() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder().tls_config(
        TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .build(),
    )
}

#[cfg(target_os = "android")]
pub(crate) fn http() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
}

pub fn first<'a>(options: &[&'a str]) -> &'a str {
    options
        .iter()
        .copied()
        .find(|s| !s.is_empty())
        .unwrap_or("")
}

pub fn redact(line: &str) -> String {
    if !line.contains("Token") && !line.contains("ApiKey") {
        return line.to_owned();
    }
    ["X-Plex-Token", "ApiKey", "Token"]
        .iter()
        .fold(line.to_owned(), |l, key| redact_key(&l, key))
}

fn redact_key(line: &str, key: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find(key) {
        let after = &rest[i + key.len()..];
        let Some(sep) = after.chars().next().filter(|c| *c == '=' || *c == ':') else {
            out.push_str(&rest[..i + key.len()]);
            rest = after;
            continue;
        };
        let value = after[1..].trim_start();
        let (quote, value) = match value.strip_prefix('"') {
            Some(v) => ("\"", v),
            None => ("", value),
        };
        let end = value
            .find(|c: char| c == '&' || c == '"' || c == '\'' || c == ',' || c.is_whitespace())
            .unwrap_or(value.len());
        out.push_str(&rest[..i + key.len()]);
        out.push(sep);
        out.push_str(quote);
        out.push_str("<redacted>");
        rest = &value[end..];
    }
    out.push_str(rest);
    out
}

pub fn join(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use plex::Backend;

    #[test]
    fn grid_columns_round_up_like_desktop() {
        assert_eq!(grid_columns(320., 100., 10.), 3);
        assert_eq!(grid_columns(319., 100., 10.), 3);
        assert_eq!(grid_columns(320.5, 100., 10.), 4);
        assert_eq!(grid_columns(300., 100., 0.), 3);
        assert_eq!(grid_columns(200., 100., 50.), 2);
        assert_eq!(grid_columns(100., 100., 50.), 1);
        assert_eq!(grid_columns(10., 100., 10.), 1);
        assert_eq!(grid_columns(0., 100., 10.), 1);
        assert_eq!(grid_columns(300., 0., 0.), 1);
        assert_eq!(grid_columns(f32::INFINITY, 100., 10.), 1);
        assert_eq!(grid_columns(300., f32::NAN, 10.), 1);
        assert_eq!(grid_columns(300., 100., f32::NEG_INFINITY), 1);
    }

    #[test]
    fn old_config_loads_and_jellyfin_servers_round_trip() {
        let old = r#"{"client_id":"abc","token":"t","servers":[{"name":"Home","id":"p1","uri":"https://1-2-3-4.x.plex.direct:32400","token":"pt","owned":true}]}"#;
        let mut a: Account = serde_json::from_str(old).unwrap();
        assert!(a.jellyfin.is_empty());
        assert_eq!(
            (a.servers[0].backend, a.servers[0].user_id.as_str()),
            (Backend::Plex, "")
        );
        a.jellyfin.push(Server {
            name: "nas".into(),
            id: "j1".into(),
            uri: "http://nas:8096".into(),
            token: "jt".into(),
            backend: Backend::Jellyfin,
            user_id: "u1".into(),
            ..Default::default()
        });
        let back: Account = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
        assert_eq!(back.servers, a.servers);
        assert_eq!(back.jellyfin, a.jellyfin);
        assert_eq!(back.client_id, "abc");
    }

    #[test]
    fn library_prefs_follow_the_plex_account() {
        let v = |k: &[&str]| k.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let state = |s: &Settings| {
            (
                s.library_order.clone(),
                s.hidden_libraries.clone(),
                s.hidden_servers.clone(),
            )
        };
        let jellyfin = (v(&["j/2", "j/1"]), v(&["j/3"]), v(&[]));
        let mut a: Account = serde_json::from_str(r#"{"client_id":"c","token":"t"}"#).unwrap();
        a.add_jellyfin(Server {
            id: "j".into(),
            backend: Backend::Jellyfin,
            ..Default::default()
        });
        let mut s = Settings {
            library_order: v(&["j/2", "j/1", "p/2", "p/1"]),
            hidden_libraries: v(&["j/3", "p/3"]),
            hidden_servers: v(&["off"]),
            ..Default::default()
        };

        let before = state(&s);
        assert!(!a.is_other_plex_user("sam"));
        assert!(!a.set_plex_id("sam", &mut s));
        assert_eq!(state(&s), before);
        assert!(!a.is_other_plex_user("sam"));
        assert!(a.is_other_plex_user("alex"));

        a.forget_plex(&mut s);
        assert!(a.plex_id.is_empty());
        assert_eq!(state(&s), jellyfin);

        let mut a: Account = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
        a.set_plex_id("alex", &mut s);
        assert_eq!(state(&s), jellyfin);
        s.set_library_hidden("p/1", true);
        a.forget_plex(&mut s);

        s.set_library_hidden("p/9", true);
        a.forget_plex(&mut s);
        assert_eq!(state(&s), jellyfin);

        assert!(a.set_plex_id("sam", &mut s));
        assert_eq!(state(&s), before);
        a.forget_plex(&mut s);
        a.set_plex_id("alex", &mut s);
        assert_eq!(s.hidden_libraries, v(&["j/3", "p/1"]));
    }

    #[test]
    fn tokens_never_reach_the_log() {
        assert_eq!(
            redact("GET http://h/a?X-Plex-Token=abc123&b=1 ok"),
            "GET http://h/a?X-Plex-Token=<redacted>&b=1 ok"
        );
        assert_eq!(
            redact("hdr X-Plex-Token: s3cr3t done"),
            "hdr X-Plex-Token:<redacted> done"
        );
        assert_eq!(
            redact("Playing: http://nas:8096/Videos/i/stream?Static=true&ApiKey=0b5d8e2f done"),
            "Playing: http://nas:8096/Videos/i/stream?Static=true&ApiKey=<redacted> done"
        );
        assert_eq!(
            redact(r#"Authorization: MediaBrowser Client="Plaivo", Token="0b5d8e2f", x"#),
            r#"Authorization: MediaBrowser Client="Plaivo", Token="<redacted>", x"#
        );
        assert_eq!(redact("no secrets here"), "no secrets here");
    }

    #[test]
    fn jellyfin_servers_merge_after_plex_and_re_add_replaces() {
        let jf = |id: &str, token: &str| Server {
            id: id.into(),
            token: token.into(),
            backend: Backend::Jellyfin,
            ..Default::default()
        };
        let mut a = Account {
            servers: vec![Server {
                id: "p1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!a.has_servers());
        a.add_jellyfin(jf("j1", "old"));
        a.add_jellyfin(jf("j2", "x"));
        a.add_jellyfin(jf("j1", "new"));
        assert!(a.has_servers());
        assert_eq!(
            a.all_servers()
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            ["p1", "j1", "j2"]
        );
        assert_eq!(a.server("j1").map(|s| s.token.as_str()), Some("new"));
        assert_eq!(a.server("p1").map(|s| s.backend), Some(Backend::Plex));
        assert!(a.server("nope").is_none());
    }
}
