# synthTUI

A Spotify Premium terminal player written in Rust with **in-TUI local playback** (**Spotify Soloist 2.1.1.11** + PipeWire), synced lyrics (LRCLIB), library/playlist browsing, search, queue management, and local audio output device switching. No remote control of external Spotify apps.

## Requirements

- **Spotify Premium** account (required for Spotify Soloist local playback and 2026 Development Mode Web API)
- A Spotify Developer App Client ID from <https://developer.spotify.com/dashboard>
- A personal **Spotify Soloist API key** from <https://developer.spotify.com/dashboard/soloist>
- **Spotify Soloist 2.1.1.11** (`x86_64` Linux) installed at `~/.local/bin/soloist` (or on `PATH`, or configured via `soloist_bin` in `~/.config/synthtui/config.json`)
- Linux with **PipeWire** (recommended; PulseAudio fallback does not support per-device selection)

## Setup

1. Install **Spotify Soloist 2.1.1.11** (`x86_64` Linux):
   ```bash
   curl --fail --location -o /tmp/soloist.tar.gz https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz
   tar -xzf /tmp/soloist.tar.gz -C /tmp
   mkdir -p ~/.local/bin && install -m 755 /tmp/soloist ~/.local/bin/soloist
   rm -f /tmp/soloist.tar.gz /tmp/soloist
   ```
   > Soloist builds **expire 90 days** after their build date (Soloist exits with code `10` when expired). Re-run the install commands above to update.

2. In the Spotify Developer Dashboard, create an app and add this **exact** Redirect URI (Spotify rejects `localhost`; use `127.0.0.1`):
   ```text
   http://127.0.0.1:8888/callback
   ```
3. Run:
   ```bash
   cargo run --release
   ```
4. On first launch:
   - Paste your Spotify Client ID (saved to `~/.config/synthtui/config.json`, or set `SPOTIFY_CLIENT_ID`).
   - Authorize Web API access in your browser (PKCE OAuth on `127.0.0.1:8888/callback`).
   - Paste your personal Soloist API key from <https://developer.spotify.com/dashboard/soloist> (saved via `soloist setup-api-key` under `~/.local/share/synthtui/soloist`).
   - **One-time LAN pairing:** Open an official Spotify app on the **same LAN**, tap **Connect**, and select your `synthTUI` Soloist device name. The session persists across restarts.

### CLI flags

- `--login` — Re-authenticate the Spotify Web API OAuth token.
- `--setup-soloist` — Re-enter and save your Spotify Soloist API key.
- `--diag` — Start Soloist, print `auth_state` (or LAN pairing instructions if not paired), and test playing the first liked track.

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

- **Local playback via Soloist**: `synthTUI` uses your Developer App Client ID (PKCE) for Web API metadata/library/search and spawns **Spotify Soloist** locally over a loopback WebSocket (`127.0.0.1`) for audio playback (including Lossless / Very High quality reporting when available).
- **2026 Web API**: Uses `/v1/playlists/{id}/items` (falling back to `/tracks` if needed and decoding both `item` and `track` wrappers) and `/v1/me/library` for saving tracks.
- **Device picker**: Switches local PipeWire output devices inside the TUI by restarting Soloist and resuming the current track at its last position (not remote Spotify Connect devices).
- **Logs**: Written to `~/.cache/synthtui/synthtui.log`.
