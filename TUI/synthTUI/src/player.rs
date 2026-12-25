use crate::{config::Config, spotify::Track};
use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use log::{debug, warn};
use rand::seq::SliceRandom;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command as StdCommand, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
    time::Instant,
};
use tokio_tungstenite::{connect_async, tungstenite::Message};

const WS_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
const WS_DISCOVERY_POLL: Duration = Duration::from_millis(50);
const STATE_POLL_INTERVAL: Duration = Duration::from_millis(500);
const SOLOIST_EXIT_EXPIRED: i32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RepeatMode::Off => "Off",
            RepeatMode::All => "All",
            RepeatMode::One => "One",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlaybackQueue {
    pub tracks: Vec<Track>,
    pub order: Vec<usize>,
    pub current_pos: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

impl PlaybackQueue {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            order: Vec::new(),
            current_pos: None,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }

    pub fn set_context_and_play(&mut self, tracks: Vec<Track>, start_index: usize) -> Option<Track> {
        if tracks.is_empty() {
            return None;
        }
        let clamped = start_index.min(tracks.len() - 1);
        self.tracks = tracks;
        self.order = (0..self.tracks.len()).collect();
        if self.shuffle {
            self.order.retain(|&i| i != clamped);
            self.order.shuffle(&mut rand::rng());
            self.order.insert(0, clamped);
            self.current_pos = Some(0);
        } else {
            self.current_pos = Some(clamped);
        }
        self.current_track().cloned()
    }

    pub fn current_track(&self) -> Option<&Track> {
        let pos = self.current_pos?;
        let idx = *self.order.get(pos)?;
        self.tracks.get(idx)
    }

    pub fn push(&mut self, track: Track) {
        let idx = self.tracks.len();
        self.tracks.push(track);
        self.order.push(idx);
    }

    pub fn remove_at_order_pos(&mut self, order_pos: usize) {
        if order_pos >= self.order.len() {
            return;
        }
        self.order.remove(order_pos);
        if let Some(cur) = self.current_pos {
            if self.order.is_empty() {
                self.current_pos = None;
            } else if order_pos < cur {
                self.current_pos = Some(cur - 1);
            } else if order_pos == cur && cur >= self.order.len() {
                self.current_pos = Some(self.order.len() - 1);
            }
        }
    }

    pub fn ordered_tracks(&self) -> Vec<(usize, &Track)> {
        self.order
            .iter()
            .enumerate()
            .filter_map(|(pos, &idx)| self.tracks.get(idx).map(|t| (pos, t)))
            .collect()
    }

    pub fn jump_to_order_pos(&mut self, pos: usize) -> Option<Track> {
        if pos >= self.order.len() {
            return None;
        }
        self.current_pos = Some(pos);
        self.current_track().cloned()
    }

    pub fn toggle_shuffle(&mut self) {
        let current_idx = self.current_pos.and_then(|p| self.order.get(p).copied());
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.order = (0..self.tracks.len()).collect();
            if let Some(cur) = current_idx {
                self.order.retain(|&i| i != cur);
                self.order.shuffle(&mut rand::rng());
                self.order.insert(0, cur);
                self.current_pos = Some(0);
            }
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.current_pos = current_idx;
        }
    }

    pub fn next(&mut self, auto_advance: bool) -> Option<Track> {
        if self.order.is_empty() {
            return None;
        }
        if auto_advance && self.repeat == RepeatMode::One {
            return self.current_track().cloned();
        }
        let next_pos = match self.current_pos {
            Some(pos) if pos + 1 < self.order.len() => Some(pos + 1),
            Some(_)
                if self.repeat == RepeatMode::All
                    || (!auto_advance && self.repeat == RepeatMode::One) =>
            {
                Some(0)
            }
            None => Some(0),
            _ => None,
        }?;
        self.current_pos = Some(next_pos);
        self.current_track().cloned()
    }

    pub fn prev(&mut self) -> Option<Track> {
        if self.order.is_empty() {
            return None;
        }
        let prev_pos = match self.current_pos {
            Some(pos) if pos > 0 => pos - 1,
            Some(_) if self.repeat == RepeatMode::All => self.order.len() - 1,
            _ => 0,
        };
        self.current_pos = Some(prev_pos);
        self.current_track().cloned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerEvent {
    AuthState {
        logged_in: bool,
        is_active: bool,
        device_name: String,
    },
    Loading,
    Playing {
        position_ms: u64,
        quality: Option<String>,
    },
    Paused {
        position_ms: u64,
    },
    Stopped,
    PositionChanged {
        position_ms: u64,
    },
    EndOfTrack,
    Unavailable {
        reason: String,
    },
    VolumeChanged {
        volume: u8,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum PlaybackStatus {
    #[default]
    Idle,
    Playing,
    Paused,
    Buffering,
}

impl PlaybackStatus {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "idle" => Some(Self::Idle),
            "playing" => Some(Self::Playing),
            "paused" => Some(Self::Paused),
            "buffering" => Some(Self::Buffering),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WsCmd {
    LoadTrack {
        uri: String,
        start_playing: bool,
        position_ms: u32,
    },
    Play,
    Pause,
    Stop,
    Activate,
    Seek {
        position_ms: u32,
    },
    SetVolume {
        volume: u8,
    },
    GetState,
}

fn ws_cmd_to_json(cmd: &WsCmd) -> Vec<Value> {
    match cmd {
        WsCmd::LoadTrack {
            uri,
            start_playing,
            position_ms,
        } => {
            let mut cmds = vec![json!({
                "type": "command",
                "command": "play",
                "uri": uri,
            })];
            if *position_ms > 0 {
                cmds.push(json!({
                    "type": "command",
                    "command": "seek",
                    "position_ms": position_ms,
                }));
            }
            if !start_playing {
                cmds.push(json!({
                    "type": "command",
                    "command": "pause",
                }));
            }
            cmds
        }
        WsCmd::Play => vec![json!({ "type": "command", "command": "play" })],
        WsCmd::Pause | WsCmd::Stop => vec![json!({ "type": "command", "command": "pause" })],
        WsCmd::Activate => vec![json!({ "type": "command", "command": "activate" })],
        WsCmd::Seek { position_ms } => vec![json!({
            "type": "command",
            "command": "seek",
            "position_ms": position_ms,
        })],
        WsCmd::SetVolume { volume } => vec![json!({
            "type": "command",
            "command": "set_volume",
            "volume": (*volume).min(100),
        })],
        WsCmd::GetState => vec![json!({ "type": "command", "command": "get_state" })],
    }
}

fn adjust_position_for_timestamp(v: &Value, position_ms: u64) -> u64 {
    let Some(ts_ms) = v.pointer("/position/timestamp_ms").and_then(|n| n.as_u64()) else {
        return position_ms;
    };
    let speed = v
        .pointer("/position/speed")
        .and_then(|n| n.as_f64())
        .unwrap_or(1.0);
    if speed <= 0.0 || ts_ms == 0 {
        return position_ms;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(ts_ms);
    let delta_ms = now_ms.saturating_sub(ts_ms);
    if delta_ms > 5_000 {
        return position_ms;
    }
    position_ms.saturating_add((delta_ms as f64 * speed).round() as u64)
}

fn format_quality(v: &Value) -> Option<String> {
    let tier = v.get("tier")?.as_str()?;
    match tier {
        "low" => Some("LOW".to_string()),
        "normal" => Some("NORMAL".to_string()),
        "high" => Some("HIGH".to_string()),
        "very_high" => Some("VERY HIGH".to_string()),
        "lossless" => match v.get("source_bit_depth").and_then(|b| b.as_u64()) {
            Some(bits) => Some(format!("LOSSLESS {bits}-BIT")),
            None => Some("LOSSLESS".to_string()),
        },
        _ => None,
    }
}

#[derive(Debug, Default)]
struct SoloistState {
    logged_in: bool,
    is_active: bool,
    device_name: String,
    status: PlaybackStatus,
    position_ms: u64,
    quality: Option<String>,
    last_volume: Option<u8>,
    active_track_playing: bool,
    suppress_idle: bool,
}

impl SoloistState {
    fn handle_client_cmd(&mut self, cmd: &WsCmd) -> Vec<PlayerEvent> {
        match cmd {
            WsCmd::LoadTrack { position_ms, .. } => {
                self.suppress_idle = true;
                self.active_track_playing = false;
                self.position_ms = *position_ms as u64;
                vec![PlayerEvent::Loading]
            }
            WsCmd::Pause => {
                self.suppress_idle = true;
                self.active_track_playing = false;
                Vec::new()
            }
            WsCmd::Stop => {
                self.suppress_idle = true;
                self.active_track_playing = false;
                self.status = PlaybackStatus::Idle;
                vec![PlayerEvent::Stopped]
            }
            WsCmd::Seek { position_ms } => {
                self.position_ms = *position_ms as u64;
                Vec::new()
            }
            WsCmd::SetVolume { volume } => {
                self.last_volume = Some((*volume).min(100));
                Vec::new()
            }
            WsCmd::Play | WsCmd::Activate | WsCmd::GetState => Vec::new(),
        }
    }

    fn apply_status(&mut self, new_status: PlaybackStatus) -> Option<PlayerEvent> {
        match new_status {
            PlaybackStatus::Buffering => {
                self.status = PlaybackStatus::Buffering;
                Some(PlayerEvent::Loading)
            }
            PlaybackStatus::Playing => {
                self.status = PlaybackStatus::Playing;
                self.active_track_playing = true;
                self.suppress_idle = false;
                Some(PlayerEvent::Playing {
                    position_ms: self.position_ms,
                    quality: self.quality.clone(),
                })
            }
            PlaybackStatus::Paused => {
                self.status = PlaybackStatus::Paused;
                self.active_track_playing = false;
                Some(PlayerEvent::Paused {
                    position_ms: self.position_ms,
                })
            }
            PlaybackStatus::Idle => {
                let was_playing = self.active_track_playing;
                let suppress = self.suppress_idle;
                self.status = PlaybackStatus::Idle;
                self.active_track_playing = false;
                self.suppress_idle = false;
                if was_playing && !suppress {
                    Some(PlayerEvent::EndOfTrack)
                } else {
                    None
                }
            }
        }
    }

    fn handle_server_json(&mut self, v: &Value) -> Vec<PlayerEvent> {
        let mut events = Vec::new();
        let Some(msg_type) = v.get("type").and_then(|t| t.as_str()) else {
            return events;
        };

        match msg_type {
            "auth_state" => {
                if let Some(logged_in) = v.get("logged_in").and_then(|b| b.as_bool()) {
                    self.logged_in = logged_in;
                }
                if let Some(is_active) = v.get("is_active").and_then(|b| b.as_bool()) {
                    self.is_active = is_active;
                }
                if let Some(name) = v.get("device_name").and_then(|s| s.as_str()) {
                    self.device_name = name.to_string();
                }
                events.push(PlayerEvent::AuthState {
                    logged_in: self.logged_in,
                    is_active: self.is_active,
                    device_name: self.device_name.clone(),
                });
            }
            "device_changed" => {
                if let Some(is_active) = v.get("is_active").and_then(|b| b.as_bool()) {
                    self.is_active = is_active;
                }
                if let Some(name) = v.get("device_name").and_then(|s| s.as_str()) {
                    self.device_name = name.to_string();
                }
                events.push(PlayerEvent::AuthState {
                    logged_in: self.logged_in,
                    is_active: self.is_active,
                    device_name: self.device_name.clone(),
                });
            }
            "playback_state" => {
                let prev_status = self.status;
                let prev_quality = self.quality.clone();
                if let Some(pos) = v.pointer("/position/position_ms").and_then(|n| n.as_u64()) {
                    let is_playing = v.get("status").and_then(|s| s.as_str()) == Some("playing");
                    self.position_ms = if is_playing {
                        adjust_position_for_timestamp(v, pos)
                    } else {
                        pos
                    };
                }
                if let Some(q) = v.get("audio_quality") {
                    self.quality = format_quality(q);
                }
                if let Some(is_active) = v.get("is_active").and_then(|b| b.as_bool()) {
                    self.is_active = is_active;
                }
                if let Some(vol) = v.get("volume").and_then(|n| n.as_u64()) {
                    let vol = vol.min(100) as u8;
                    if self.last_volume != Some(vol) {
                        self.last_volume = Some(vol);
                        events.push(PlayerEvent::VolumeChanged { volume: vol });
                    }
                }
                if let Some(status_str) = v.get("status").and_then(|s| s.as_str()) {
                    if let Some(status) = PlaybackStatus::from_str(status_str) {
                        if prev_status == PlaybackStatus::Playing
                            && status == PlaybackStatus::Playing
                            && prev_quality == self.quality
                        {
                            events.push(PlayerEvent::PositionChanged {
                                position_ms: self.position_ms,
                            });
                        } else if let Some(ev) = self.apply_status(status) {
                            events.push(ev);
                        }
                    }
                }
            }
            "playback_changed" => {
                if let Some(status_str) = v.get("status").and_then(|s| s.as_str()) {
                    if let Some(status) = PlaybackStatus::from_str(status_str) {
                        if let Some(ev) = self.apply_status(status) {
                            events.push(ev);
                        }
                    }
                }
            }
            "position_sync" => {
                if let Some(pos) = v.pointer("/position/position_ms").and_then(|n| n.as_u64()) {
                    let adjusted = if self.status == PlaybackStatus::Playing {
                        adjust_position_for_timestamp(v, pos)
                    } else {
                        pos
                    };
                    self.position_ms = adjusted;
                    events.push(PlayerEvent::PositionChanged {
                        position_ms: adjusted,
                    });
                }
            }
            "volume_changed" => {
                if let Some(vol) = v.get("volume").and_then(|n| n.as_u64()) {
                    let vol = vol.min(100) as u8;
                    self.last_volume = Some(vol);
                    events.push(PlayerEvent::VolumeChanged { volume: vol });
                }
            }
            "error" => {
                self.active_track_playing = false;
                let reason = v
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("Unknown Soloist error")
                    .to_string();
                events.push(PlayerEvent::Unavailable { reason });
            }
            // Informational / ack events that need no UI state transition.
            "track_changed"
            | "context_changed"
            | "options_changed"
            | "queue_changed"
            | "command_result" => {}
            other => {
                debug!("ignoring unknown Soloist WS event type: {other}");
            }
        }

        events
    }
}

pub fn find_soloist_bin(config: &Config) -> Option<PathBuf> {
    if let Some(custom) = config.soloist_bin.as_deref().map(str::trim) {
        if !custom.is_empty() {
            let path = PathBuf::from(custom);
            if is_executable(&path) {
                return Some(path);
            }
        }
    }

    if let Ok(env_bin) = std::env::var("SOLOIST_BIN") {
        let trimmed = env_bin.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if is_executable(&path) {
                return Some(path);
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("soloist");
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }

    if let Some(home) = dirs::home_dir() {
        let candidate = home.join(".local").join("bin").join("soloist");
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }

    let usr_local = PathBuf::from("/usr/local/bin/soloist");
    if is_executable(&usr_local) {
        return Some(usr_local);
    }

    None
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Checks whether a Soloist API key has been saved by `soloist setup-api-key`
/// in `<data_dir>/credentials/api_key`.
/// Note: Soloist 2.1.1.11 ignores `SOLOIST_API_KEY` env vars, and we never pass `-k` on argv.
pub fn has_api_key(_config: &Config) -> bool {
    let key_path = Config::soloist_data_dir()
        .join("credentials")
        .join("api_key");
    fs::metadata(key_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

/// Saves a Soloist API key into `Config::soloist_data_dir()` by piping it to
/// `soloist setup-api-key --data-dir <dir>` over stdin (never passed on argv).
pub fn setup_api_key(config: &Config, key: &str) -> Result<()> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        bail!("Soloist API key cannot be empty");
    }
    let bin = find_soloist_bin(config)
        .context("soloist binary not found; install it to ~/.local/bin/soloist first")?;
    let data_dir = Config::soloist_data_dir();
    fs::create_dir_all(&data_dir)
        .with_context(|| format!("failed to create Soloist data dir {}", data_dir.display()))?;

    let mut child = StdCommand::new(&bin)
        .arg("setup-api-key")
        .arg("--data-dir")
        .arg(&data_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to run {}", bin.display()))?;

    {
        let stdin = child
            .stdin
            .as_mut()
            .context("failed to open stdin for soloist setup-api-key")?;
        writeln!(stdin, "{trimmed}")
            .context("failed to write API key to soloist setup-api-key")?;
    }

    let output = child
        .wait_with_output()
        .context("failed waiting for soloist setup-api-key")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            bail!("soloist setup-api-key failed ({})", output.status);
        }
        bail!("soloist setup-api-key failed ({}): {detail}", output.status);
    }
    Ok(())
}

pub struct PlayerEngine {
    child: Option<Child>,
    cmd_tx: mpsc::UnboundedSender<WsCmd>,
    event_tx: mpsc::UnboundedSender<PlayerEvent>,
    ws_task: Option<JoinHandle<()>>,
    config: Config,
    current_volume: Arc<AtomicU8>,
}

impl PlayerEngine {
    pub async fn start(config: &Config) -> Result<(Self, mpsc::UnboundedReceiver<PlayerEvent>)> {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let initial_volume = config.volume.min(100);
        let current_volume = Arc::new(AtomicU8::new(initial_volume));
        let (child, cmd_tx, ws_task) =
            spawn_and_connect(config, initial_volume, event_tx.clone(), current_volume.clone())
                .await?;

        Ok((
            Self {
                child: Some(child),
                cmd_tx,
                event_tx,
                ws_task: Some(ws_task),
                config: config.clone(),
                current_volume,
            },
            event_rx,
        ))
    }

    pub fn load_track(&self, track: &Track, start_playing: bool, position_ms: u32) -> Result<()> {
        if track.uri.trim().is_empty() {
            bail!("track URI is empty");
        }
        self.cmd_tx
            .send(WsCmd::LoadTrack {
                uri: track.uri.clone(),
                start_playing,
                position_ms,
            })
            .context("Soloist player task is not running")
    }

    pub fn play(&self) {
        let _ = self.cmd_tx.send(WsCmd::Play);
    }

    pub fn pause(&self) {
        let _ = self.cmd_tx.send(WsCmd::Pause);
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(WsCmd::Stop);
    }

    pub fn activate(&self) {
        let _ = self.cmd_tx.send(WsCmd::Activate);
    }

    pub fn seek(&self, position_ms: u32) {
        let _ = self.cmd_tx.send(WsCmd::Seek { position_ms });
    }

    pub fn set_volume(&self, pct: u8) {
        let clamped = pct.min(100);
        self.current_volume.store(clamped, Ordering::Relaxed);
        let _ = self.cmd_tx.send(WsCmd::SetVolume { volume: clamped });
    }

    pub async fn set_audio_device(&mut self, device: Option<String>) -> Result<()> {
        if let Some(handle) = self.ws_task.take() {
            handle.abort();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }

        self.config.audio_device = device;
        let volume = self.current_volume.load(Ordering::Relaxed);
        let (child, cmd_tx, ws_task) = spawn_and_connect(
            &self.config,
            volume,
            self.event_tx.clone(),
            self.current_volume.clone(),
        )
        .await?;

        self.child = Some(child);
        self.cmd_tx = cmd_tx;
        self.ws_task = Some(ws_task);
        Ok(())
    }
}

impl Drop for PlayerEngine {
    fn drop(&mut self) {
        if let Some(handle) = self.ws_task.take() {
            handle.abort();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
        }
    }
}

async fn spawn_and_connect(
    config: &Config,
    volume: u8,
    event_tx: mpsc::UnboundedSender<PlayerEvent>,
    current_volume: Arc<AtomicU8>,
) -> Result<(Child, mpsc::UnboundedSender<WsCmd>, JoinHandle<()>)> {
    let bin = find_soloist_bin(config)
        .context("soloist binary not found; install it to ~/.local/bin/soloist")?;
    let data_dir = Config::soloist_data_dir();
    let cache_dir = Config::soloist_cache_dir();

    fs::create_dir_all(&data_dir)
        .with_context(|| format!("failed to create Soloist data dir {}", data_dir.display()))?;
    fs::create_dir_all(&cache_dir)
        .with_context(|| format!("failed to create Soloist cache dir {}", cache_dir.display()))?;

    // Clear stale discovery files so we only connect to the instance we spawn.
    let ws_addr_path = data_dir.join("ws.addr");
    let ws_port_path = data_dir.join("ws.port");
    let _ = fs::remove_file(&ws_addr_path);
    let _ = fs::remove_file(&ws_port_path);

    let mut cmd = Command::new(&bin);
    cmd.args(["-n", &config.soloist_device_name])
        .arg("-D")
        .arg(&data_dir)
        .arg("-C")
        .arg(&cache_dir)
        .args(["-i", &volume.to_string(), "-w", "127.0.0.1:0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(dev) = config.audio_device.as_deref().map(str::trim) {
        if !dev.is_empty() {
            cmd.args(["-d", dev]);
        }
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to spawn Soloist binary {}", bin.display()))?;

    let stderr_tail: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    if let Some(stderr) = child.stderr.take() {
        let tail = stderr_tail.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                debug!("soloist: {line}");
                if let Ok(mut buf) = tail.lock() {
                    buf.push(line);
                    if buf.len() > 20 {
                        let excess = buf.len() - 20;
                        buf.drain(0..excess);
                    }
                }
            }
        });
    }

    let ws_url = wait_for_ws_endpoint(&mut child, &ws_addr_path, &ws_port_path, &stderr_tail)
        .await?;
    debug!("connecting to Soloist WS at {ws_url}");

    let mut last_err = None;
    let mut ws_stream = None;
    for _ in 0..5 {
        match connect_async(&ws_url).await {
            Ok((stream, _)) => {
                ws_stream = Some(stream);
                break;
            }
            Err(e) => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    let Some(ws_stream) = ws_stream else {
        let _ = child.kill().await;
        let err = last_err.map(|e| e.to_string()).unwrap_or_default();
        bail!("failed to connect to Soloist WebSocket at {ws_url}: {err}");
    };

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let ws_task = tokio::spawn(run_ws_loop(ws_stream, cmd_rx, event_tx, current_volume));
    Ok((child, cmd_tx, ws_task))
}

async fn wait_for_ws_endpoint(
    child: &mut Child,
    addr_path: &Path,
    port_path: &Path,
    stderr_tail: &Arc<Mutex<Vec<String>>>,
) -> Result<String> {
    let deadline = Instant::now() + WS_DISCOVERY_TIMEOUT;
    loop {
        if let Some(status) = child.try_wait().context("failed checking Soloist status")? {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let detail = stderr_tail
                .lock()
                .ok()
                .map(|lines| lines.join(" | "))
                .unwrap_or_default();
            if status.code() == Some(SOLOIST_EXIT_EXPIRED) {
                bail!(
                    "Spotify Soloist binary has expired (exit code 10). Download a fresh build from https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates"
                );
            }
            if detail.is_empty() {
                bail!("Soloist exited unexpectedly ({status}) before opening WebSocket");
            }
            bail!("Soloist exited unexpectedly ({status}): {detail}");
        }

        if let (Ok(addr), Ok(port_raw)) = (fs::read_to_string(addr_path), fs::read_to_string(port_path)) {
            let addr = addr.trim();
            if let Ok(port) = port_raw.trim().parse::<u16>() {
                if !addr.is_empty() && port > 0 {
                    return Ok(format!("ws://{addr}:{port}"));
                }
            }
        }

        if Instant::now() >= deadline {
            let _ = child.kill().await;
            let detail = stderr_tail
                .lock()
                .ok()
                .map(|lines| lines.join(" | "))
                .unwrap_or_default();
            if detail.is_empty() {
                bail!("timed out waiting for Soloist WebSocket discovery files");
            }
            bail!("timed out waiting for Soloist WebSocket discovery files: {detail}");
        }

        tokio::time::sleep(WS_DISCOVERY_POLL).await;
    }
}

async fn run_ws_loop(
    ws_stream: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    mut cmd_rx: mpsc::UnboundedReceiver<WsCmd>,
    event_tx: mpsc::UnboundedSender<PlayerEvent>,
    current_volume: Arc<AtomicU8>,
) {
    let (mut ws_tx, mut ws_rx) = ws_stream.split();
    let mut state = SoloistState::default();
    let mut poll = tokio::time::interval(STATE_POLL_INTERVAL);
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else {
                    break;
                };
                for ev in state.handle_client_cmd(&cmd) {
                    let _ = event_tx.send(ev);
                }
                for payload in ws_cmd_to_json(&cmd) {
                    let text = payload.to_string();
                    if let Err(e) = ws_tx.send(Message::Text(text.into())).await {
                        warn!("failed sending Soloist WS command: {e}");
                        let _ = event_tx.send(PlayerEvent::Unavailable {
                            reason: format!("Soloist WS send failed: {e}"),
                        });
                        return;
                    }
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<Value>(text.as_str()) {
                            Ok(val) => {
                                for ev in state.handle_server_json(&val) {
                                    if let PlayerEvent::VolumeChanged { volume } = ev {
                                        current_volume.store(volume, Ordering::Relaxed);
                                    }
                                    let _ = event_tx.send(ev);
                                }
                            }
                            Err(e) => {
                                warn!("invalid Soloist WS JSON: {e}");
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = ws_tx.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        debug!("Soloist WS closed");
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        warn!("Soloist WS read error: {e}");
                        let _ = event_tx.send(PlayerEvent::Unavailable {
                            reason: format!("Soloist connection lost: {e}"),
                        });
                        break;
                    }
                }
            }
            _ = poll.tick() => {
                if state.logged_in && state.active_track_playing {
                    for payload in ws_cmd_to_json(&WsCmd::GetState) {
                        let text = payload.to_string();
                        if let Err(e) = ws_tx.send(Message::Text(text.into())).await {
                            warn!("failed polling Soloist state: {e}");
                            return;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: id.to_string(),
            uri: format!("spotify:track:{id}"),
            title: format!("Track {id}"),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            duration_ms: 180_000,
            cover_url: None,
        }
    }

    #[test]
    fn queue_next_prev_and_repeat_modes() {
        let mut q = PlaybackQueue::new();
        let first = q.set_context_and_play(vec![track("1"), track("2")], 0);
        assert_eq!(first.unwrap().id, "1");

        // Repeat::Off stops after last track.
        assert_eq!(q.next(true).unwrap().id, "2");
        assert!(q.next(true).is_none());

        // Repeat::One replays current track on auto advance.
        q.repeat = RepeatMode::One;
        assert_eq!(q.next(true).unwrap().id, "2");

        // Repeat::All wraps around.
        q.repeat = RepeatMode::All;
        assert_eq!(q.next(true).unwrap().id, "1");
        assert_eq!(q.prev().unwrap().id, "2");
    }

    #[test]
    fn queue_shuffle_keeps_current_track_first() {
        let mut q = PlaybackQueue::new();
        let list: Vec<Track> = (0..10).map(|i| track(&i.to_string())).collect();
        q.shuffle = true;
        let current = q.set_context_and_play(list, 4).unwrap();
        assert_eq!(current.id, "4");
        assert_eq!(q.order.len(), 10);
        assert_eq!(q.order[0], 4);
    }

    #[test]
    fn ws_command_serialization() {
        let load = ws_cmd_to_json(&WsCmd::LoadTrack {
            uri: "spotify:track:abc".to_string(),
            start_playing: false,
            position_ms: 12_345,
        });
        assert_eq!(load.len(), 3);
        assert_eq!(
            load[0],
            json!({ "type": "command", "command": "play", "uri": "spotify:track:abc" })
        );
        assert_eq!(
            load[1],
            json!({ "type": "command", "command": "seek", "position_ms": 12_345 })
        );
        assert_eq!(
            load[2],
            json!({ "type": "command", "command": "pause" })
        );

        let load_immediate = ws_cmd_to_json(&WsCmd::LoadTrack {
            uri: "spotify:track:xyz".to_string(),
            start_playing: true,
            position_ms: 0,
        });
        assert_eq!(load_immediate.len(), 1);
        assert_eq!(
            ws_cmd_to_json(&WsCmd::SetVolume { volume: 150 }),
            vec![json!({ "type": "command", "command": "set_volume", "volume": 100 })]
        );
        assert_eq!(
            ws_cmd_to_json(&WsCmd::Seek { position_ms: 5000 }),
            vec![json!({ "type": "command", "command": "seek", "position_ms": 5000 })]
        );
        assert_eq!(
            ws_cmd_to_json(&WsCmd::Play),
            vec![json!({ "type": "command", "command": "play" })]
        );
        assert_eq!(
            ws_cmd_to_json(&WsCmd::Pause),
            vec![json!({ "type": "command", "command": "pause" })]
        );
        assert_eq!(
            ws_cmd_to_json(&WsCmd::GetState),
            vec![json!({ "type": "command", "command": "get_state" })]
        );
    }

    #[test]
    fn parse_auth_state_and_device_changed() {
        let mut s = SoloistState::default();
        let evs = s.handle_server_json(&json!({
            "type": "auth_state",
            "logged_in": true,
            "is_active": false,
            "device_name": "synthTUI"
        }));
        assert_eq!(
            evs,
            vec![PlayerEvent::AuthState {
                logged_in: true,
                is_active: false,
                device_name: "synthTUI".to_string(),
            }]
        );

        let evs = s.handle_server_json(&json!({
            "type": "device_changed",
            "is_active": true,
            "device_name": "synthTUI"
        }));
        assert_eq!(
            evs,
            vec![PlayerEvent::AuthState {
                logged_in: true,
                is_active: true,
                device_name: "synthTUI".to_string(),
            }]
        );
    }

    #[test]
    fn parse_playback_state_position_volume_and_error() {
        let mut s = SoloistState::default();
        let evs = s.handle_server_json(&json!({
            "type": "playback_state",
            "status": "playing",
            "audio_quality": { "tier": "lossless", "source_bit_depth": 24 },
            "position": { "position_ms": 42_000, "timestamp_ms": 1, "speed": 1.0 },
            "volume": 65,
            "is_active": true
        }));
        assert_eq!(
            evs,
            vec![
                PlayerEvent::VolumeChanged { volume: 65 },
                PlayerEvent::Playing {
                    position_ms: 42_000,
                    quality: Some("LOSSLESS 24-BIT".to_string()),
                },
            ]
        );

        // Repeated playback_state poll while already playing emits only PositionChanged.
        let poll_evs = s.handle_server_json(&json!({
            "type": "playback_state",
            "status": "playing",
            "audio_quality": { "tier": "lossless", "source_bit_depth": 24 },
            "position": { "position_ms": 44_000, "timestamp_ms": 2, "speed": 1.0 },
            "volume": 65,
            "is_active": true
        }));
        assert_eq!(
            poll_evs,
            vec![PlayerEvent::PositionChanged { position_ms: 44_000 }]
        );

        let pos_evs = s.handle_server_json(&json!({
            "type": "position_sync",
            "position": { "position_ms": 45_500 }
        }));
        assert_eq!(
            pos_evs,
            vec![PlayerEvent::PositionChanged { position_ms: 45_500 }]
        );

        let vol_evs = s.handle_server_json(&json!({
            "type": "volume_changed",
            "volume": 80
        }));
        assert_eq!(vol_evs, vec![PlayerEvent::VolumeChanged { volume: 80 }]);

        let err_evs = s.handle_server_json(&json!({
            "type": "error",
            "message": "track unavailable"
        }));
        assert_eq!(
            err_evs,
            vec![PlayerEvent::Unavailable {
                reason: "track unavailable".to_string()
            }]
        );
    }

    #[test]
    fn end_of_track_transition_and_suppression() {
        let mut s = SoloistState::default();

        // Natural end: playing -> idle emits EndOfTrack.
        assert_eq!(
            s.handle_server_json(&json!({ "type": "playback_changed", "status": "playing" })),
            vec![PlayerEvent::Playing {
                position_ms: 0,
                quality: None
            }]
        );
        assert_eq!(
            s.handle_server_json(&json!({ "type": "playback_changed", "status": "idle" })),
            vec![PlayerEvent::EndOfTrack]
        );

        // Explicit pause suppresses false EndOfTrack on idle.
        s.handle_server_json(&json!({ "type": "playback_changed", "status": "playing" }));
        assert!(s.handle_client_cmd(&WsCmd::Pause).is_empty());
        assert!(
            s.handle_server_json(&json!({ "type": "playback_changed", "status": "idle" }))
                .is_empty()
        );

        // Explicit stop emits Stopped and suppresses false EndOfTrack on idle.
        s.handle_server_json(&json!({ "type": "playback_changed", "status": "playing" }));
        assert_eq!(
            s.handle_client_cmd(&WsCmd::Stop),
            vec![PlayerEvent::Stopped]
        );
        assert!(
            s.handle_server_json(&json!({ "type": "playback_changed", "status": "idle" }))
                .is_empty()
        );

        // LoadTrack emits Loading and suppresses transient idle from previous track.
        s.handle_server_json(&json!({ "type": "playback_changed", "status": "playing" }));
        assert_eq!(
            s.handle_client_cmd(&WsCmd::LoadTrack {
                uri: "spotify:track:next".to_string(),
                start_playing: true,
                position_ms: 0,
            }),
            vec![PlayerEvent::Loading]
        );
        assert!(
            s.handle_server_json(&json!({ "type": "playback_changed", "status": "idle" }))
                .is_empty()
        );
    }
}
