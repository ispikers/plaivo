use crate::join;
use crate::plex::{Item, ItemKind, Media, StreamKind, fmt_bitrate, fmt_resolution};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::FromStart => "Play from beginning",
            Action::MarkWatched => "Mark as watched",
            Action::MarkUnwatched => "Mark as unwatched",
            Action::ClearProgress => "Remove from Continue Watching",
            Action::Trailer => "Play trailer",
            Action::Rate => "Rate",
            Action::Versions => "Play version…",
            Action::FileInfo => "File info",
            Action::Download => "Download",
            Action::AddToWatchlist => "Add to watchlist",
            Action::RemoveFromWatchlist => "Remove from watchlist",
            Action::Details => "View details",
            Action::Season => "View season",
        }
    }

    pub fn done(self) -> Option<&'static str> {
        Some(match self {
            Action::MarkWatched => "Marked as watched",
            Action::MarkUnwatched => "Marked as unwatched",
            Action::ClearProgress => "Removed from Continue Watching",
            Action::Download => "Added to downloads",
            Action::AddToWatchlist => "Added to watchlist",
            Action::RemoveFromWatchlist => "Removed from watchlist",
            Action::FromStart
            | Action::Trailer
            | Action::Rate
            | Action::Versions
            | Action::FileInfo
            | Action::Details
            | Action::Season => return None,
        })
    }
}

pub struct Context {
    pub local: bool,
    pub details: bool,
    pub season: bool,
    pub can_rate: bool,
    pub can_download: bool,
    pub signed_in: bool,
    pub watchlisted: Option<bool>,
    pub continue_watching: bool,
}

pub fn in_library(it: &Item, local: bool) -> bool {
    local
        && matches!(
            it.kind,
            ItemKind::Movie | ItemKind::Episode | ItemKind::Show | ItemKind::Season
        )
}

pub fn actions(it: &Item, c: &Context) -> Vec<Action> {
    let library = in_library(it, c.local);
    let in_progress = c.local
        && it.view_offset.is_some_and(|o| o > 0)
        && matches!(it.kind, ItemKind::Movie | ItemKind::Episode);
    let season = c.season && it.kind == ItemKind::Episode && !it.parent_rating_key.is_empty();
    let plex_title = c.signed_in
        && it.plex_guid().is_some()
        && matches!(it.kind, ItemKind::Movie | ItemKind::Show);
    let mut v = Vec::new();
    if in_progress {
        v.push(Action::FromStart);
    }
    if it.trailer().is_some() {
        v.push(Action::Trailer);
    }
    if library || (plex_title && !c.local) {
        let started = in_progress || it.viewed_leaf_count.is_some_and(|n| n > 0);
        if !it.is_watched() {
            v.push(Action::MarkWatched);
        }
        if it.is_watched() || started {
            v.push(Action::MarkUnwatched);
        }
    }
    if library && c.can_rate {
        v.push(Action::Rate);
    }
    if c.local && it.media.len() > 1 {
        v.push(Action::Versions);
    }
    if c.local && !it.media.is_empty() {
        v.push(Action::FileInfo);
    }
    if library && c.can_download {
        v.push(Action::Download);
    }
    if plex_title {
        v.push(if c.watchlisted == Some(true) {
            Action::RemoveFromWatchlist
        } else {
            Action::AddToWatchlist
        });
    }
    if in_progress || (library && c.continue_watching) {
        v.push(Action::ClearProgress);
    }
    if c.details {
        v.push(Action::Details);
    }
    if season {
        v.push(Action::Season);
    }
    v
}

pub fn version_label(m: &Media) -> String {
    join(&[
        fmt_resolution(&m.video_resolution),
        m.video_codec.to_ascii_uppercase(),
        m.video_dynamic_range.clone(),
        m.bitrate.map_or_default(fmt_bitrate),
        m.container.to_ascii_uppercase(),
    ])
}

pub fn stars(it: &Item) -> u8 {
    it.user_rating
        .map_or(0, |r| (r / 2.).round().clamp(0., 5.) as u8)
}

pub fn version_title(i: usize) -> String {
    format!("Version {}", i + 1)
}

#[derive(Debug, PartialEq)]
pub struct FileInfoLine {
    pub label: String,
    pub value: String,
    pub header: bool,
}

pub fn file_info(it: &Item) -> Vec<FileInfoLine> {
    let mut lines = Vec::new();
    for (i, m) in it.media.iter().enumerate() {
        if it.media.len() > 1 {
            lines.push(FileInfoLine {
                label: version_title(i),
                value: version_label(m),
                header: true,
            });
        }
        let part = m.part.first();
        let streams = |t| {
            part.map_or_default(|p| {
                p.stream
                    .iter()
                    .filter(|s| s.stream_type == t)
                    .map(|s| s.display_title.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        };
        let fields = [
            ("File", part.map_or_default(|p| p.file.clone())),
            ("Container", m.container.to_ascii_uppercase()),
            (
                "Video",
                join(&[
                    fmt_resolution(&m.video_resolution),
                    m.video_codec.to_ascii_uppercase(),
                    m.video_dynamic_range.clone(),
                ]),
            ),
            ("Bitrate", m.bitrate.map_or_default(fmt_bitrate)),
            ("Audio", streams(StreamKind::Audio)),
            ("Subtitles", streams(StreamKind::Subtitle)),
        ];
        lines.extend(
            fields
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| FileInfoLine {
                    label: k.to_owned(),
                    value: v,
                    header: false,
                }),
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plex::{MetadataList, Part, Stream};

    fn ctx() -> Context {
        Context {
            local: true,
            details: true,
            season: false,
            can_rate: true,
            can_download: true,
            signed_in: true,
            watchlisted: None,
            continue_watching: false,
        }
    }

    #[test]
    fn only_local_playable_kinds_are_library_items() {
        let of = |kind| Item {
            kind,
            ..Default::default()
        };
        assert!(in_library(&of(ItemKind::Season), true));
        assert!(!in_library(&of(ItemKind::Season), false));
        assert!(!in_library(&of(ItemKind::Person), true));
    }

    #[test]
    fn episode_pages_offer_their_season() {
        let ep = Item {
            kind: ItemKind::Episode,
            parent_rating_key: "s1".into(),
            ..Default::default()
        };
        let here = Context {
            details: false,
            season: true,
            ..ctx()
        };
        assert_eq!(actions(&ep, &here).last(), Some(&Action::Season));
        assert!(!actions(&ep, &ctx()).contains(&Action::Season));
        let movie = Item {
            kind: ItemKind::Movie,
            ..Default::default()
        };
        assert!(!actions(&movie, &here).contains(&Action::Season));
    }

    #[test]
    fn continue_watching_menus_share_one_order() {
        let next_up = Item {
            kind: ItemKind::Episode,
            parent_rating_key: "s1".into(),
            media: vec![Media::default()],
            ..Default::default()
        };
        let row = Context {
            continue_watching: true,
            ..ctx()
        };
        let common = [
            Action::MarkWatched,
            Action::Rate,
            Action::FileInfo,
            Action::Download,
            Action::ClearProgress,
        ];
        assert_eq!(
            actions(&next_up, &row),
            [&common[..], &[Action::Details]].concat()
        );
        let started = Item {
            view_offset: Some(60_000),
            duration: Some(1_200_000),
            ..next_up.clone()
        };
        assert_eq!(
            actions(&started, &ctx()),
            [
                &[
                    Action::FromStart,
                    Action::MarkWatched,
                    Action::MarkUnwatched
                ],
                &common[1..],
                &[Action::Details]
            ]
            .concat()
        );
        let page = Context {
            details: false,
            season: true,
            ..row
        };
        assert_eq!(
            actions(&next_up, &page),
            [&common[..], &[Action::Season]].concat()
        );
        assert!(!actions(&next_up, &ctx()).contains(&Action::ClearProgress));
    }

    #[test]
    fn partly_watched_shows_offer_both_marks() {
        let show = |viewed| Item {
            kind: ItemKind::Show,
            leaf_count: Some(10),
            viewed_leaf_count: Some(viewed),
            ..Default::default()
        };
        let marks = |it: &Item| {
            actions(it, &ctx())
                .into_iter()
                .filter(|a| matches!(a, Action::MarkWatched | Action::MarkUnwatched))
                .collect::<Vec<_>>()
        };
        assert_eq!(marks(&show(0)), [Action::MarkWatched]);
        assert_eq!(
            marks(&show(4)),
            [Action::MarkWatched, Action::MarkUnwatched]
        );
        assert_eq!(marks(&show(10)), [Action::MarkUnwatched]);
    }

    #[test]
    fn library_items_get_the_full_menu() {
        let movie = Item {
            kind: ItemKind::Movie,
            guid: "plex://movie/5d77".into(),
            view_count: Some(1),
            extras: Some(MetadataList {
                metadata: vec![Item {
                    rating_key: "9".into(),
                    subtype: "trailer".into(),
                    ..Default::default()
                }],
            }),
            media: vec![Media::default(), Media::default()],
            ..Default::default()
        };
        let all = [
            Action::Trailer,
            Action::MarkUnwatched,
            Action::Rate,
            Action::Versions,
            Action::FileInfo,
            Action::Download,
            Action::RemoveFromWatchlist,
            Action::Details,
        ];
        assert_eq!(
            actions(
                &movie,
                &Context {
                    watchlisted: Some(true),
                    ..ctx()
                }
            ),
            all
        );
        let discover = actions(
            &movie,
            &Context {
                local: false,
                can_rate: false,
                can_download: false,
                ..ctx()
            },
        );
        assert_eq!(
            discover,
            [
                Action::Trailer,
                Action::MarkUnwatched,
                Action::AddToWatchlist,
                Action::Details
            ]
        );
    }

    #[test]
    fn discover_titles_offer_their_trailer_and_watched_state() {
        let movie = Item {
            kind: ItemKind::Movie,
            guid: "plex://movie/675a".into(),
            primary_extra_key: "/library/metadata/675a/extras/6a61".into(),
            ..Default::default()
        };
        let discover = Context {
            local: false,
            can_rate: false,
            can_download: false,
            ..ctx()
        };
        assert_eq!(movie.trailer(), Some("6a61"));
        assert_eq!(
            actions(&movie, &discover),
            [
                Action::Trailer,
                Action::MarkWatched,
                Action::AddToWatchlist,
                Action::Details
            ]
        );
        let signed_out = Context {
            signed_in: false,
            ..discover
        };
        assert_eq!(
            actions(&movie, &signed_out),
            [Action::Trailer, Action::Details]
        );
    }

    #[test]
    fn file_info_lists_each_version() {
        let m = |res: &str| Media {
            video_resolution: res.into(),
            container: "mkv".into(),
            part: vec![Part {
                file: "/m.mkv".into(),
                stream: vec![Stream {
                    stream_type: StreamKind::Audio,
                    display_title: "English (AC3 5.1)".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let it = Item {
            media: vec![m("1080"), m("4k")],
            ..Default::default()
        };
        let info = file_info(&it);
        let line = |label: &str, value: &str, header| FileInfoLine {
            label: label.into(),
            value: value.into(),
            header,
        };
        assert_eq!(info[0], line("Version 1", "1080p · MKV", true));
        assert!(info.contains(&line("Audio", "English (AC3 5.1)", false)));
        assert_eq!(info.iter().filter(|l| l.header).count(), 2);
        assert_eq!(version_label(&it.media[1]), "4K · MKV");
    }

    #[test]
    fn ten_point_ratings_round_to_five_stars() {
        let it = Item {
            user_rating: Some(7.0),
            ..Default::default()
        };
        assert_eq!(stars(&it), 4);
    }
}
