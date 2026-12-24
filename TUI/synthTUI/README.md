# synthTUI

A Spotify Premium terminal player written in Rust with **in-TUI local playback** (`librespot` + PipeWire/ALSA), synced lyrics (LRCLIB), library/playlist browsing, search, queue management, and local audio output device switching. No remote control of external Spotify apps.

## Requirements

- **Spotify Premium** account (required for `librespot` local streaming and 2026 Development Mode Web API)
- A Spotify Developer App Client ID from <https://developer.spotify.com/dashboard>
- Linux with `pw-play` (PipeWire) or `aplay` (ALSA) — no `libasound2-dev` headers required to compile

## Setup

1. In the Spotify Developer Dashboard, create an app and add this **exact** Redirect URI (Spotify rejects `localhost`; use `127.0.0.1`):
   ```text
   http://127.0.0.1:8888/callback
   ```
2. Run:
   ```bash
   cargo run --release
   ```
3. On first launch:
   - Paste your Spotify Client ID (saved to `~/.config/synthtui/config.json`, or set `SPOTIFY_CLIENT_ID`).
   - Authorize Web API access in your browser (PKCE OAuth on `127.0.0.1:8888/callback`).
   - Authorize local `librespot` streaming in your browser (uses `http://127.0.0.1:8898/login`; cached under `~/.cache/synthtui/librespot`).

Use `cargo run --release -- --login` anytime to re-authenticate.

## Keybindings

| Key | Action |
|---|---|
| `h` / `l` / `Tab` | Switch focus between Library sidebar and main pane |
| `j` / `k` / `↑` / `↓` | Move selection |
| `Enter` | Open playlist / play track / open album or artist / switch output device |
| `1` – `5` | Switch views: Tracks, Search, Lyrics, Queue, Devices |
| `/` | Start search (`t` cycles Tracks / Albums / Artists) |
| `Space` | Play / Pause |
| `n` / `p` | Next / Previous track |
| `[` / `]` | Seek `-5s` / `+5s` |
| `-` / `+` | Volume `-5%` / `+5%` |
| `s` / `r` | Toggle Shuffle / Cycle Repeat (`Off` / `All` / `One`) |
| `a` / `d` | Add track to queue / Remove item from queue |
| `L` | Save track to Liked Songs |
| `?` | Toggle help overlay |
| `q` / `Ctrl+C` | Quit |

## Notes

- **Dual OAuth**: Spotify's internal streaming service rejects custom Developer App Client IDs, so `synthTUI` uses your Client ID (PKCE) for Web API metadata/library/search and `librespot`'s official desktop OAuth client solely for local audio streaming.
- **2026 Web API**: Uses `/v1/playlists/{id}/items` (falling back to `/tracks` if needed and decoding both `item` and `track` wrappers) and `/v1/me/library` for saving tracks.
- **Device picker**: Switches local PipeWire/ALSA audio output devices inside the TUI (not Spotify Connect remote devices).
