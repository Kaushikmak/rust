<div align="center">

# `●` synthTUI

**Your Spotify ecosystem, reimagined for the terminal.**

Fast, keyboard-first Rust TUI with **true Spotify Connect cross-device sync**, official **Spotify Soloist** lossless local playback, **real-time PipeWire FFT visuals**, and **smart synced lyrics** — all in a single 6.6 MB binary.

<p>
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024%20edition-DEA584?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Spotify Connect" src="https://img.shields.io/badge/Spotify-Connect%20Sync-1DB954?style=flat-square&logo=spotify&logoColor=white" />
  <img alt="Spotify Soloist" src="https://img.shields.io/badge/Engine-Soloist%202.1.1.11-1DB954?style=flat-square" />
  <img alt="PipeWire FFT" src="https://img.shields.io/badge/Visualizer-PipeWire%20FFT-4B9CD3?style=flat-square" />
  <img alt="Linux x86_64" src="https://img.shields.io/badge/Platform-Linux%20x86__64-24292F?style=flat-square&logo=linux&logoColor=white" />
  <img alt="Unit Tests" src="https://img.shields.io/badge/Tests-29%20passing-1DB954?style=flat-square" />
  <img alt="MIT License" src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" />
</p>

<p>
  <a href="https://synthtui-web-production.up.railway.app/"><strong>Live Website</strong></a> •
  <a href="https://github.com/Kaushikmak/rust/releases">Releases</a> •
  <a href="#-remote-device-sync">Remote Sync</a> •
  <a href="#-screenshots">Screenshots</a> •
  <a href="#-features">Features</a> •
  <a href="#-installation">Installation</a> •
  <a href="#-keybindings">Keybindings</a> •
  <a href="#-configuration">Configuration</a>
</p>

</div>

---

## 📸 Screenshots

*Rendered previews of **synthTUI** playing **Blinding Lights — The Weeknd** across all three visualizer themes and local/remote modes.*

### Cover Art Theme · Local Lossless Playback & PipeWire FFT
![synthTUI playing Blinding Lights with Cover Art k-means theme](assets/tracks-blinding-lights.png)

### Aurora Theme · Spotlight Synced Lyrics
![synthTUI playing Blinding Lights with Aurora theme and synced lyrics](assets/lyrics-blinding-lights.png)

### Cyberpunk Theme · Live Remote Device Sync (Spotify Connect)
![synthTUI synced to Nothing Phone via Spotify Connect with Cyberpunk theme](assets/devices-connect.png)

---

## 📡 Remote Device Sync

**synthTUI works just like the official Spotify Desktop ↔ Android apps.** Start a track on your phone, walk back to your desk, open `synthtui`, and everything is already in lockstep.

| Capability | How synthTUI handles it |
|---|---|
| **Automatic live mirroring** | Polls `GET /v1/me/player` every `2.5s` with RTT/2 compensation and a `350ms` drift deadband — zero backward/forward progress jitter. |
| **Full remote control** | `Space`, `n`/`p`, `[`/`]`, `s`, `r`, and `Enter` target the active remote `device_id` directly and auto-resync playback state on `404` device drops or handoff races. |
| **Seamless device handoff** | Open **`5 Devices`** and press `Enter` on any Spotify Connect device to transfer playback. Picking **`synthTUI`** activates the local **Soloist** engine directly over WebSocket (`activate` + track/position load), avoiding Spotify Connect's HTTP 500 bug on Soloist IDs. |
| **Smart volume locking** | Detects devices with `supports_volume: false` (such as Android phones), displays a clean `VOL ---` indicator instead of throwing `403 VOLUME_CONTROL_DISALLOW`. |
| **Synced lyrics & visuals remotely** | Mirrors track changes into **LRCLIB** lyrics and shows a calm, palette-matched ambient wave while audio plays on a remote device (no fake FFT bars). |
| **Zero-jitter local priority** | When playing locally on **synthTUI**, Soloist's WebSocket (`500ms` sync + timestamp drift correction) stays the single source of truth. |

---

## ✨ Features

- **🎧 Official Spotify Soloist Playback** — Lossless-capable (`LOSSLESS 24-BIT`) local playback via Spotify's official headless player. Works on newer Spotify Premium accounts where `librespot` hits `error audio key 0 1` (`#1649`).
- **📊 Real-Time PipeWire FFT Visualizer** — Zero-dependency radix-2 Cooley-Tukey FFT (`22,050 Hz`, `N = 1024`, 50% overlapping Hann window, ~43 updates/sec, 32 log-spaced bands from `40 Hz` to `9.9 kHz`) tapping PipeWire's `monitor_FL`/`monitor_FR` ports via `pw-record`.
- **🎨 4 Switchable Themes (`Ctrl+←` / `Ctrl+→`)** — Smooth `1.0s` cross-fade, persisted across restarts:
  - **Cover Art** — Deterministic k-means (`k = 6`) extraction from Spotify's `300×300` cover preserving the album's real dominant hues.
  - **Aurora** — Teal, cyan, emerald, indigo, seafoam, soft aqua.
  - **Cyberpunk** — Hot neon magenta, electric cyan, acid lime, synth violet, coral, ice blue.
  - **Off** — Clean `#121212` minimal dark canvas.
- **🎤 Spotlight Synced Lyrics (LRCLIB)** — Ranks candidates by exact sub-second duration match and version-tag filtering (`live`, `remix`, `acoustic`, `slowed`, `karaoke`, `cover`) with double-spaced uppercase focus pill — zero manual offset tweaking needed.
- **📚 Full Library Pagination** — Loads up to **5,000 items** per list (`100` pages) across playlists, Liked Songs, playlist tracks, and albums.
- **🔍 Fast Search & Queue** — Search tracks, albums, and artists (2026 Dev Mode compliant `limit=10`), open album tracks, browse artist tracks via search fallback, and manage a client-side queue with shuffle & repeat.
- **📱 Responsive Layout** — Adapts cleanly from compact `36×12` terminals (single-pane focus mode, collapsing badges/columns/tab labels) to ultrawide displays.
- **⚡ Tiny & Self-Contained** — Pure Rust (`ratatui 0.30.2`, `crossterm 0.29.0`, `tokio`, `reqwest`, `tokio-tungstenite`, `image`). Zero `libasound2-dev` or C audio headers required to compile.

---

## 🚀 Installation

### Option A — Package Manager / Prebuilt Release (Linux `x86_64`)

Prebuilt packages are attached to every [GitHub Release](https://github.com/Kaushikmak/rust/releases) (`synthtui-v*`):

- **Debian / Ubuntu (`.deb`):**
  ```bash
  curl -fLO https://github.com/Kaushikmak/rust/releases/download/synthtui-v0.1.0/synthtui_0.1.0-1_amd64.deb
  sudo apt install ./synthtui_0.1.0-1_amd64.deb
  ```
- **Fedora / RHEL (`.rpm`):**
  ```bash
  curl -fLO https://github.com/Kaushikmak/rust/releases/download/synthtui-v0.1.0/synthtui-0.1.0-1.x86_64.rpm
  sudo dnf install ./synthtui-0.1.0-1.x86_64.rpm
  ```
- **Arch Linux (`PKGBUILD`):**
  ```bash
  git clone https://github.com/Kaushikmak/rust.git
  cd rust/TUI/synthTUI/packaging/arch
  makepkg -si
  ```
- **Any Linux (`.tar.gz`):**
  ```bash
  curl -fL https://github.com/Kaushikmak/rust/releases/download/synthtui-v0.1.0/synthtui-v0.1.0-x86_64-unknown-linux-gnu.tar.gz | tar -xz
  mkdir -p ~/.local/bin && install -m 755 synthtui ~/.local/bin/synthtui
  ```
- **Cargo (from Git):**
  ```bash
  cargo install --git https://github.com/Kaushikmak/rust.git synthtui
  ```

> **Note:** Spotify Soloist is proprietary and not bundled inside packages. You still need **Step 1** below to install `~/.local/bin/soloist`.

### Option B — Build from Source

#### Prerequisites

- **Linux (`x86_64`)** with **PipeWire** (`pw-record` / `pw-dump` — default on Ubuntu 24.04/26.04, Fedora, Arch)
- **Spotify Premium** account (required for Soloist API key and 2026 Development Mode Web API)
- **Rust toolchain** (`cargo` with Edition 2024 support)

### Step 1 — Install Spotify Soloist (`2.1.1.11`)

```bash
curl --fail --location -o /tmp/soloist.tar.gz \
  https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz
tar -xzf /tmp/soloist.tar.gz -C /tmp
mkdir -p ~/.local/bin
install -m 755 /tmp/soloist ~/.local/bin/soloist
rm -f /tmp/soloist.tar.gz /tmp/soloist
```

> **Note:** Official Spotify Soloist builds expire **90 days** after their build date (`soloist --version` shows remaining lifetime). Re-run the command above to update when it expires.

### Step 2 — Create a Spotify Developer App (PKCE)

1. Open <https://developer.spotify.com/dashboard> and sign in with your **Spotify Premium** account.
2. Click **Create app** and add this **exact** Redirect URI (Spotify rejects `localhost`; use `127.0.0.1`):
   ```text
   http://127.0.0.1:8888/callback
   ```
   Click **Add**, check **Web API**, agree to the terms, and click **Save**.
3. Open **Settings** and copy your **Client ID** (no Client Secret needed — `synthTUI` uses PKCE).

### Step 3 — Generate a Soloist API Key

1. Open <https://developer.spotify.com/dashboard/soloist>.
2. Accept the terms and generate your personal **Soloist API key**.

### Step 4 — Build & Install `synthtui`

```bash
git clone https://github.com/Kaushikmak/rust.git
cd rust/TUI/synthTUI
cargo build --release
install -m 755 target/release/synthtui ~/.local/bin/synthtui
```

Ensure `~/.local/bin` is in your `$PATH`, then run from any terminal:

```bash
synthtui
```

### Step 5 — First-Run Onboarding (One Time Only)

On first launch, `synthtui` walks you through 3 one-time steps (all cached locally afterward):

1. Paste your **Spotify Client ID** → saved to `~/.config/synthtui/config.json` (`0600`).
2. Approve **Web API PKCE login** in your browser (includes `user-read-playback-state` and `user-modify-playback-state` for Connect sync).
3. Paste your **Soloist API key** → saved via `soloist setup-api-key --data-dir ~/.local/share/synthtui/soloist`.
4. **Pair once:** open the official Spotify app (phone/desktop) on the **same LAN** → **Devices / Connect** → select **`synthTUI`**. From then on, `synthtui` auto-restores your session and opens ready to play.

---

## ⌨️ Keybindings

| Key | Action |
|---|---|
| `h` / `l` / `←` / `→` / `Tab` | Switch focus between Library sidebar and main pane |
| `j` / `k` / `↑` / `↓` | Move selection |
| `Enter` | Open playlist / play track / open album or artist / transfer device or switch PipeWire sink |
| `1` – `5` | Switch views: **Tracks**, **Search**, **Lyrics**, **Queue**, **Devices** |
| `/` | Start search (`t` cycles Tracks / Albums / Artists) |
| `f` | Filter current playlist/library tracks (`Enter` keeps filter, `Esc` clears) |
| `Space` | Play / Pause (local or active remote device) |
| `n` / `p` (`>` / `<`) | Next / Previous track |
| `[` / `]` | Seek `-5s` / `+5s` |
| `-` / `+` (`=`) | Volume `-5%` / `+5%` (respects remote `supports_volume`) |
| `s` / `r` | Toggle Shuffle / Cycle Repeat (`Off` / `All` / `One`) |
| `Ctrl+←` / `Ctrl+→` | Cycle visualizer theme (`Cover Art` / `Aurora` / `Cyberpunk` / `Off`) |
| `a` / `d` | Add track to queue / Remove item from queue |
| `L` | Save track to Liked Songs |
| `?` | Toggle Keybindings help modal |
| `q` / `Ctrl+C` | Quit cleanly (stops `soloist` and `pw-record`) |

---

## 🛠 CLI Flags

| Flag | Description |
|---|---|
| `synthtui` | Launch TUI (auto-restores Web API token & Soloist session) |
| `synthtui --login` | Re-run Spotify Web API PKCE browser authorization |
| `synthtui --setup-soloist` | Replace the stored Soloist API key via `soloist setup-api-key` |
| `synthtui --diag` | Run live Soloist WebSocket & playback diagnostics (logs to stderr) |

---

## ⚙️ Configuration

| Path | Purpose |
|---|---|
| `~/.config/synthtui/config.json` | `client_id`, `redirect_port`, `volume`, `audio_device`, `soloist_device_name`, `soloist_bin`, `visualizer_theme` |
| `~/.config/synthtui/web_token.json` | Cached PKCE OAuth token, refresh token, and granted scopes (`0600`) |
| `~/.local/share/synthtui/soloist/` | Soloist API key (`credentials/api_key`), persistent Connect session, and WS discovery files |
| `~/.cache/synthtui/soloist/` | Soloist audio cache |
| `~/.cache/synthtui/lyrics/` | Persistent LRCLIB lyrics disk cache |
| `~/.cache/synthtui/synthtui.log` | Runtime diagnostics log |

---

## 🧩 2026 Spotify Web API Notes

- Uses explicit loopback redirect `http://127.0.0.1:8888/callback` (Spotify banned `localhost`), redirecting bare `/callback` visits with `302 Found` to Spotify's authorize URL.
- Uses `GET /v1/playlists/{id}/items` (decoding both `item` and legacy `track` wrappers) and `PUT /v1/me/library`.
- Caps `GET /v1/search` at `limit=10` (2026 Dev Mode rejects `limit > 10` with `400 Invalid limit`).
- Uses `GET /v1/search?q=artist:{name}&type=track` instead of `GET /v1/artists/{id}/top-tracks` (returns `403` in 2026 Dev Mode).
- Sends `Content-Length: 0` on bodyless `PUT`/`POST` requests (prevents `411 Length Required`) and treats any `2xx` playback action response as success without assuming JSON bodies.

---

## 🧪 Development & Releases

```bash
cargo test              # 29 unit tests (FFT, k-means palette, LRCLIB ranking & cache, track filter, Connect parser, UI layout)
cargo build --release   # Optimized binary (~6.6 MB, zero warnings)
```

Pushing a tag matching `synthtui-v*` (matching `Cargo.toml`'s version) triggers [`.github/workflows/synthtui-release.yml`](../../.github/workflows/synthtui-release.yml) to build and publish `.tar.gz`, `.deb`, `.rpm`, and `SHA256SUMS.txt` on GitHub Releases:

```bash
git tag synthtui-v0.1.0
git push origin synthtui-v0.1.0
```

> **Note:** Starting with the next release, unversioned aliases (`synthtui_amd64.deb`, `synthtui-x86_64.rpm`, `synthtui-linux-x86_64.tar.gz`) are also uploaded alongside the versioned artifacts so `https://github.com/Kaushikmak/rust/releases/latest/download/<asset>` URLs work directly.

## 📄 License

[MIT](LICENSE) © 2026 kaushikmak
