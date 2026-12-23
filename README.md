# Plaivo

A native Plex and Jellyfin client for Windows, macOS, Android and Android TV.

Video plays through mpv on desktop and ExoPlayer on Android, with hardware decoding and HDR. No browser engine, no web views.

## Download

Get the [latest release](https://github.com/ispikers/plaivo/releases/latest):

- **Windows 10 or 11 (x64):** [`Plaivo-win-Setup.exe`](https://github.com/ispikers/plaivo/releases/latest/download/Plaivo-win-Setup.exe). Installs in one click for your account, no admin prompt, and keeps itself up to date. [`Plaivo-win-Portable.zip`](https://github.com/ispikers/plaivo/releases/latest/download/Plaivo-win-Portable.zip) runs without installing.
- **macOS 15 or later (Apple Silicon):** [`Plaivo-osx-Setup.pkg`](https://github.com/ispikers/plaivo/releases/latest/download/Plaivo-osx-Setup.pkg). Also updates itself. [`Plaivo-osx-Portable.zip`](https://github.com/ispikers/plaivo/releases/latest/download/Plaivo-osx-Portable.zip) runs without installing.
- **Android 9 or later (phones, tablets and Android TV):** [Google Play](https://play.google.com/store/apps/details?id=xyz.spikers.plaivo). To build it yourself, see [BUILDING.md](BUILDING.md).

## Features

- Plex and Jellyfin servers side by side in one sidebar.
- Direct play by default, with quality presets when your connection can't keep up.
- Downloads for offline viewing; watched progress syncs when you're back online.
- Skip intro and credits, an Up next countdown, and episode queues.
- Watchlist, trailers, and mark as watched or unwatched.
- Preferred audio and subtitle languages, synced with your account.
- Watch Together, compatible with Plezy rooms.
- Trakt and MyAnimeList scrobbling.
- Desktop: a miniplayer and anime/video upscaling shaders (Anime4K, ArtCNN, NVScaler).

Coming later: chapters and Plex Home user switching.

## Player keys

| Key | Action |
| --- | --- |
| Space, K | Play or pause |
| Hold Space | 2× speed (solo only) |
| ← / → | Seek 10 s |
| Shift+← / → | Seek 30 s |
| ↑ / ↓ | Volume |
| M | Mute |
| F | Fullscreen |
| S | Skip intro or credits |
| Enter | Press the skip or Up next button on screen |
| Backspace | Cancel an automatic skip or Up next |
| N / P | Next or previous episode |
| Esc | Close a panel, leave fullscreen, then shrink to the miniplayer |

Settings → Keyboard shortcuts shows these in the app. Seek lengths and what Esc does can be changed in Settings → Playback.

## Troubleshooting

Turn on Settings → Advanced → Debug logging, reproduce the problem, then open Settings → Advanced → Logs, press Export and attach `plaivo-log.txt` to an issue. Logs are kept in memory only, never written to disk until you export them. Sign-in tokens are left out of them.

| | Windows | macOS |
| --- | --- | --- |
| Exported log | `%APPDATA%\Plaivo\logs` | `~/Library/Caches/Plaivo/logs` |
| Settings | `%APPDATA%\Plaivo` | `~/Library/Application Support/Plaivo` |

An `mpv.conf` in the settings folder is passed to mpv.

Uninstalling keeps your sign-ins, settings and downloads, so reinstalling picks up where you left off. To remove them, use Settings → Advanced → Delete all data before uninstalling, or delete the settings folder above.

## Credits

Plaivo's layout and look are modelled on [Plezy](https://github.com/edde746/plezy) by edde746, and so is its set of upscaling shader presets. Watch Together uses the same protocol as Plezy, so the two apps can share a room. MyAnimeList scrobbling uses edde746's [anime-mappings](https://github.com/edde746/anime-mappings).

## Legal

Plaivo is released under the [MIT License](LICENSE). The libmpv it ships is LGPL-2.1-or-later, built from source by `deps/build-libmpv.sh`.

Third-party licenses are listed under Settings → About → Open-source licenses.

Plaivo is not affiliated with Plex, Inc. or the Jellyfin project. Plaivo uses Trakt but is not endorsed or certified by Trakt.
