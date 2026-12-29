use crate::{
    audio::{AudioDevice, list_audio_devices},
    config::Config,
    lyrics::{LyricsState, fetch_lyrics, load_cached_lyrics, save_cached_lyrics},
    palette::{AURORA_PALETTE, Palette, VisualizerTheme, fetch_cover_palette},
    player::{PlaybackQueue, PlayerEngine, PlayerEvent, RepeatMode},
    spotify::{
        ConnectDevice, PlaybackSnapshot, PlaylistSummary, RepeatState, SearchResults,
        SpotifyClient, Track,
    },
    visualizer::AudioSpectrum,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{
    collections::HashMap,
    time::Instant,
};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Main,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Tracks,
    Search,
    Lyrics,
    Queue,
    Devices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTab {
    Tracks,
    Albums,
    Artists,
}

pub enum AppMessage {
    PlaylistsLoaded(Vec<PlaylistSummary>),
    TracksLoaded { title: String, tracks: Vec<Track> },
    SearchLoaded(SearchResults),
    LyricsLoaded { track_id: String, state: LyricsState },
    PaletteLoaded { url: String, palette: Palette },
    ConnectStateSynced(Option<PlaybackSnapshot>),
    ConnectDevicesLoaded(Vec<ConnectDevice>),
    Status(String),
    Error(String),
}

pub struct App {
    pub config: Config,
    pub spotify: SpotifyClient,
    pub player: PlayerEngine,
    pub msg_tx: mpsc::UnboundedSender<AppMessage>,

    pub focus: Focus,
    pub view: View,
    pub show_help: bool,
    pub should_quit: bool,

    // Sidebar
    pub playlists: Vec<PlaylistSummary>,
    pub sidebar_idx: usize,

    // Main tracks view
    pub tracks_title: String,
    pub tracks: Vec<Track>,
    pub track_idx: usize,
    pub tracks_filter: String,
    pub editing_filter: bool,

    // Search view
    pub search_input: String,
    pub editing_search: bool,
    pub search_tab: SearchTab,
    pub search_results: SearchResults,
    pub search_idx: usize,

    // Queue & playback state
    pub queue: PlaybackQueue,
    pub is_playing: bool,
    pub is_loading_track: bool,
    pub consecutive_failures: u8,
    pub volume: u8,
    pub position_ms: u64,
    pub position_updated_at: Option<Instant>,
    pub duration_ms: u64,

    // Lyrics
    pub lyrics: LyricsState,
    pub lyrics_cache: HashMap<String, LyricsState>,
    pub lyrics_scroll: usize,

    // Live PipeWire FFT spectrum capture
    pub spectrum: AudioSpectrum,

    // Visualizer theme (Cover Art / Aurora / Cyberpunk)
    pub visualizer_theme: VisualizerTheme,
    pub cover_palette: Option<Palette>,
    pub palette_url: Option<String>,
    pub palette_cache: HashMap<String, Palette>,
    pub current_palette: Palette,
    pub prev_palette: Palette,
    pub palette_transition_at: Option<Instant>,

    // Local audio output devices
    pub devices: Vec<AudioDevice>,
    pub device_idx: usize,
    pub active_device_id: Option<String>,

    // Soloist state
    pub soloist_logged_in: bool,
    pub soloist_device_name: String,
    pub audio_quality: Option<String>,
    pub pending_device_switch: Option<Option<String>>,

    // Spotify Connect cross-device sync
    pub active_connect_device: Option<ConnectDevice>,
    pub connect_devices: Vec<ConnectDevice>,
    pub remote_track: Option<Track>,

    // Status bar
    pub status: String,
    pub status_is_error: bool,
}

impl App {
    pub fn new(
        config: Config,
        spotify: SpotifyClient,
        player: PlayerEngine,
        msg_tx: mpsc::UnboundedSender<AppMessage>,
    ) -> Self {
        let devices = list_audio_devices();
        let active_device_id = config.audio_device.clone();
        let device_idx = devices
            .iter()
            .position(|d| d.id == active_device_id)
            .unwrap_or(0);
        let visualizer_theme = config
            .visualizer_theme
            .as_deref()
            .map(VisualizerTheme::from_id)
            .unwrap_or(VisualizerTheme::CoverArt);
        let initial_palette = visualizer_theme
            .fixed_palette()
            .unwrap_or(AURORA_PALETTE);
        let spectrum = AudioSpectrum::start(active_device_id.clone());
        let volume = config.volume;
        let soloist_device_name = config.soloist_device_name.clone();

        Self {
            config,
            spotify,
            player,
            msg_tx,
            focus: Focus::Sidebar,
            view: View::Tracks,
            show_help: false,
            should_quit: false,
            playlists: Vec::new(),
            sidebar_idx: 0,
            tracks_title: "Library".to_string(),
            tracks: Vec::new(),
            track_idx: 0,
            tracks_filter: String::new(),
            editing_filter: false,
            search_input: String::new(),
            editing_search: false,
            search_tab: SearchTab::Tracks,
            search_results: SearchResults::default(),
            search_idx: 0,
            queue: PlaybackQueue::new(),
            is_playing: false,
            is_loading_track: false,
            consecutive_failures: 0,
            volume,
            position_ms: 0,
            position_updated_at: None,
            duration_ms: 0,
            lyrics: LyricsState::Idle,
            lyrics_cache: HashMap::new(),
            lyrics_scroll: 0,
            spectrum,
            visualizer_theme,
            cover_palette: None,
            palette_url: None,
            palette_cache: HashMap::new(),
            current_palette: initial_palette,
            prev_palette: initial_palette,
            palette_transition_at: None,
            devices,
            device_idx,
            active_device_id,
            soloist_logged_in: false,
            soloist_device_name,
            audio_quality: None,
            pending_device_switch: None,
            active_connect_device: None,
            connect_devices: Vec::new(),
            remote_track: None,
            status: "Press ? for help • Enter to play • / to search".to_string(),
            status_is_error: false,
        }
    }

    pub fn kick_initial_load(&self) {
        let spotify = self.spotify.clone();
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            match spotify.playlists().await {
                Ok(list) => {
                    let _ = tx.send(AppMessage::PlaylistsLoaded(list));
                }
                Err(e) => {
                    let _ = tx.send(AppMessage::Error(format!("Playlists error: {e}")));
                }
            }
            match spotify.liked_tracks().await {
                Ok(tracks) => {
                    let _ = tx.send(AppMessage::TracksLoaded {
                        title: "♥ Liked Songs".to_string(),
                        tracks,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AppMessage::Error(format!("Liked songs error: {e}")));
                }
            }
        });
    }

    pub fn is_remote_active(&self) -> bool {
        self.active_connect_device
            .as_ref()
            .is_some_and(|d| d.name != self.soloist_device_name)
    }

    fn remote_device_id(&self) -> Option<String> {
        self.active_connect_device
            .as_ref()
            .filter(|d| d.name != self.soloist_device_name)
            .map(|d| d.id.clone())
    }

    pub fn displayed_track(&self) -> Option<&Track> {
        if self.is_remote_active() {
            self.remote_track
                .as_ref()
                .or_else(|| self.queue.current_track())
        } else {
            self.queue.current_track()
        }
    }

    pub fn active_device_label(&self) -> Option<&str> {
        self.active_connect_device
            .as_ref()
            .filter(|d| d.name != self.soloist_device_name)
            .map(|d| d.name.as_str())
    }

    pub fn total_device_rows(&self) -> usize {
        self.connect_devices.len() + self.devices.len()
    }

    pub fn filtered_track_indices(&self) -> Vec<usize> {
        filter_track_indices(&self.tracks, &self.tracks_filter)
    }

    fn clamp_track_idx(&mut self) {
        let len = self.filtered_track_indices().len();
        self.track_idx = self.track_idx.min(len.saturating_sub(1));
    }

    pub fn live_position_ms(&self) -> u64 {
        let base = self.position_ms;
        let extra = if self.is_playing {
            self.position_updated_at
                .map(|t| t.elapsed().as_millis() as u64)
                .unwrap_or(0)
        } else {
            0
        };
        let pos = base.saturating_add(extra);
        if self.duration_ms > 0 {
            pos.min(self.duration_ms)
        } else {
            pos
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_is_error = false;
    }

    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_is_error = true;
    }

    pub fn handle_app_message(&mut self, msg: AppMessage) {
        match msg {
            AppMessage::PlaylistsLoaded(list) => {
                self.playlists = list;
                self.sidebar_idx = self.sidebar_idx.min(self.playlists.len().saturating_sub(1));
            }
            AppMessage::TracksLoaded { title, tracks } => {
                self.tracks_title = title;
                let count = tracks.len();
                self.tracks = tracks;
                self.tracks_filter.clear();
                self.editing_filter = false;
                self.track_idx = 0;
                self.view = View::Tracks;
                self.set_status(format!("Loaded {count} tracks"));
            }
            AppMessage::SearchLoaded(results) => {
                let count = results.tracks.len();
                self.search_results = results;
                self.search_idx = 0;
                self.set_status(format!("Found {count} tracks"));
            }
            AppMessage::LyricsLoaded { track_id, state } => {
                self.lyrics_cache.insert(track_id.clone(), state.clone());
                if self.displayed_track().is_some_and(|t| t.id == track_id) {
                    self.lyrics = state;
                    self.lyrics_scroll = 0;
                }
            }
            AppMessage::PaletteLoaded { url, palette } => {
                self.palette_cache.insert(url.clone(), palette);
                if self.palette_url.as_deref() == Some(url.as_str()) {
                    self.cover_palette = Some(palette);
                    if self.visualizer_theme == VisualizerTheme::CoverArt {
                        self.set_palette(palette);
                    }
                }
            }
            AppMessage::ConnectStateSynced(snap) => self.apply_connect_snapshot(snap),
            AppMessage::ConnectDevicesLoaded(list) => {
                self.connect_devices = list;
                self.device_idx = self
                    .device_idx
                    .min(self.total_device_rows().saturating_sub(1));
            }
            AppMessage::Status(s) => self.set_status(s),
            AppMessage::Error(e) => self.set_error(e),
        }
    }

    pub fn handle_player_event(&mut self, event: PlayerEvent) {
        match event {
            PlayerEvent::AuthState {
                logged_in,
                is_active,
                device_name,
            } => {
                let was_logged_in = self.soloist_logged_in;
                self.soloist_logged_in = logged_in;
                if !device_name.is_empty() {
                    self.soloist_device_name = device_name;
                }
                if is_active && self.is_remote_active() {
                    self.active_connect_device = None;
                    self.remote_track = None;
                }
                if !logged_in {
                    self.set_status(format!(
                        "Not paired — open Spotify app on same LAN → Connect → '{}'",
                        self.soloist_device_name
                    ));
                } else if !was_logged_in || (!self.is_playing && !self.is_loading_track) {
                    self.set_status(format!("Soloist connected ({})", self.soloist_device_name));
                }
            }
            PlayerEvent::Loading => {
                self.is_loading_track = true;
                self.set_status("Buffering...");
            }
            PlayerEvent::Playing {
                position_ms,
                quality,
            } => {
                self.is_loading_track = false;
                self.consecutive_failures = 0;
                self.is_playing = true;
                self.position_ms = position_ms;
                self.position_updated_at = Some(Instant::now());
                if quality.is_some() {
                    self.audio_quality = quality;
                }
            }
            PlayerEvent::Paused { position_ms } => {
                self.is_loading_track = false;
                self.is_playing = false;
                self.position_ms = position_ms;
                self.position_updated_at = None;
            }
            PlayerEvent::Stopped => {
                self.is_loading_track = false;
                self.is_playing = false;
                self.position_updated_at = None;
            }
            PlayerEvent::PositionChanged { position_ms } => {
                if self.is_playing {
                    let local_est = self.live_position_ms();
                    self.position_ms = smooth_clock_sync(local_est, position_ms);
                    self.position_updated_at = Some(Instant::now());
                } else {
                    self.position_ms = position_ms;
                }
            }
            PlayerEvent::EndOfTrack => {
                if let Some(next) = self.queue.next(true) {
                    self.start_track(&next);
                } else {
                    self.is_playing = false;
                    self.position_ms = 0;
                    self.position_updated_at = None;
                    self.set_status("Queue finished");
                }
            }
            PlayerEvent::Unavailable { reason } => {
                self.is_loading_track = false;
                if !self.soloist_logged_in {
                    self.is_playing = false;
                    self.position_updated_at = None;
                    self.set_error(format!("Unavailable: {reason}"));
                    return;
                }
                self.consecutive_failures = self.consecutive_failures.saturating_add(1);
                if self.consecutive_failures >= 3 {
                    self.is_playing = false;
                    self.position_updated_at = None;
                    self.set_error(format!(
                        "Playback failed 3 times in a row ({reason}); see ~/.cache/synthtui/synthtui.log"
                    ));
                } else {
                    self.set_error(format!("Unavailable: {reason}; skipping..."));
                    if let Some(next) = self.queue.next(true) {
                        self.start_track(&next);
                    }
                }
            }
            PlayerEvent::VolumeChanged { volume } => {
                self.volume = volume;
                self.config.volume = volume;
            }
        }
    }

    fn apply_connect_snapshot(&mut self, snap: Option<PlaybackSnapshot>) {
        let Some(snap) = snap else {
            // No active playback session on any Spotify device.
            if self.is_remote_active() {
                self.active_connect_device = None;
                self.remote_track = None;
            }
            return;
        };

        let is_remote = snap
            .device
            .as_ref()
            .is_some_and(|d| d.name != self.soloist_device_name);
        self.active_connect_device = snap.device;

        // When playing locally on synthTUI's Soloist, keep Soloist WS as source of truth.
        if !is_remote {
            self.remote_track = None;
            return;
        }

        let was_playing = self.is_playing;
        let local_est = self.live_position_ms();
        let track_changed = snap.track.as_ref().is_some_and(|track| {
            self.remote_track
                .as_ref()
                .is_none_or(|prev| prev.id != track.id)
        });

        self.is_loading_track = false;
        self.is_playing = snap.is_playing;
        if track_changed || !snap.is_playing || !was_playing {
            self.position_ms = snap.progress_ms;
        } else {
            self.position_ms = smooth_clock_sync(local_est, snap.progress_ms);
        }
        self.position_updated_at = snap.is_playing.then(Instant::now);
        if let Some(v) = snap.volume_percent {
            self.volume = v;
        }
        self.queue.shuffle = snap.shuffle_state;
        self.queue.repeat = match snap.repeat_state {
            RepeatState::Off => RepeatMode::Off,
            RepeatState::Context => RepeatMode::All,
            RepeatState::Track => RepeatMode::One,
        };

        if let Some(track) = snap.track {
            self.duration_ms = track.duration_ms as u64;
            if track_changed {
                self.ensure_lyrics_for(&track);
                self.ensure_palette_for(&track);
                self.remote_track = Some(track);
            }
        }
    }

    pub fn start_track(&mut self, track: &Track) {
        if let Some(device_id) = self.remote_device_id() {
            let spotify = self.spotify.clone();
            let tx = self.msg_tx.clone();
            let uri = track.uri.clone();
            let title = track.title.clone();
            let artist = track.artist.clone();
            self.duration_ms = track.duration_ms as u64;
            self.position_ms = 0;
            self.position_updated_at = Some(Instant::now());
            self.is_playing = true;
            self.remote_track = Some(track.clone());
            self.ensure_lyrics_for(track);
            self.ensure_palette_for(track);
            self.set_status(format!("Playing: {title} — {artist}"));
            tokio::spawn(async move {
                let res = spotify.play_uri(&uri, 0, Some(&device_id)).await;
                handle_remote_result(&spotify, &tx, "Connect play", &device_id, res, false).await;
            });
            return;
        }

        self.remote_track = None;
        self.duration_ms = track.duration_ms as u64;
        self.position_ms = 0;
        self.position_updated_at = Some(Instant::now());
        self.is_loading_track = true;

        match self.player.load_track(track, true, 0) {
            Ok(()) => {
                self.is_playing = true;
                self.set_status(format!("Playing: {} — {}", track.title, track.artist));
                self.ensure_lyrics_for(track);
                self.ensure_palette_for(track);
            }
            Err(e) => {
                self.is_loading_track = false;
                self.set_error(format!("Playback error: {e}"));
            }
        }
    }

    fn ensure_lyrics_for(&mut self, track: &Track) {
        if let Some(cached) = self.lyrics_cache.get(&track.id).cloned() {
            self.lyrics = cached;
            self.lyrics_scroll = 0;
            return;
        }
        if let Some(disk_cached) = load_cached_lyrics(&track.id) {
            self.lyrics_cache
                .insert(track.id.clone(), disk_cached.clone());
            self.lyrics = disk_cached;
            self.lyrics_scroll = 0;
            return;
        }
        self.lyrics = LyricsState::Loading(track.title.clone());
        let track_clone = track.clone();
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            let state = match fetch_lyrics(&track_clone).await {
                Ok(s) => {
                    save_cached_lyrics(&track_clone.id, &s);
                    s
                }
                Err(e) => LyricsState::NotFound(format!("Lyrics error: {e}")),
            };
            let _ = tx.send(AppMessage::LyricsLoaded {
                track_id: track_clone.id,
                state,
            });
        });
    }

    pub fn active_palette(&self) -> Palette {
        let Some(started) = self.palette_transition_at else {
            return self.current_palette;
        };
        let t = (started.elapsed().as_secs_f32() / 1.0).clamp(0.0, 1.0);
        if t >= 1.0 {
            return self.current_palette;
        }
        let lerp = |a: u8, b: u8| -> u8 { (a as f32 + (b as f32 - a as f32) * t).round() as u8 };
        std::array::from_fn(|i| {
            let p = self.prev_palette[i];
            let c = self.current_palette[i];
            (lerp(p.0, c.0), lerp(p.1, c.1), lerp(p.2, c.2))
        })
    }

    fn set_palette(&mut self, next: Palette) {
        self.prev_palette = self.active_palette();
        self.current_palette = next;
        self.palette_transition_at = Some(Instant::now());
    }

    fn cycle_visualizer_theme(&mut self, forward: bool) {
        self.visualizer_theme = if forward {
            self.visualizer_theme.next()
        } else {
            self.visualizer_theme.prev()
        };
        self.config.visualizer_theme = Some(self.visualizer_theme.id().to_string());
        let _ = self.config.save();
        match self.visualizer_theme {
            VisualizerTheme::Off => {}
            VisualizerTheme::CoverArt => {
                if let Some(track) = self.displayed_track().cloned() {
                    self.palette_url = None;
                    self.ensure_palette_for(&track);
                } else {
                    self.set_palette(AURORA_PALETTE);
                }
            }
            theme => {
                if let Some(p) = theme.fixed_palette() {
                    self.set_palette(p);
                }
            }
        }
        self.set_status(format!("Visualizer theme: {}", self.visualizer_theme.label()));
    }

    fn ensure_palette_for(&mut self, track: &Track) {
        let Some(url) = track.cover_url.clone() else {
            self.cover_palette = None;
            if self.palette_url.take().is_some()
                && self.visualizer_theme == VisualizerTheme::CoverArt
            {
                self.set_palette(AURORA_PALETTE);
            }
            return;
        };
        if self.palette_url.as_deref() == Some(url.as_str()) {
            if let Some(cached) = self.palette_cache.get(&url).copied() {
                self.cover_palette = Some(cached);
                if self.visualizer_theme == VisualizerTheme::CoverArt {
                    self.set_palette(cached);
                }
            }
            return;
        }
        self.palette_url = Some(url.clone());
        if let Some(cached) = self.palette_cache.get(&url).copied() {
            self.cover_palette = Some(cached);
            if self.visualizer_theme == VisualizerTheme::CoverArt {
                self.set_palette(cached);
            }
            return;
        }
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            if let Ok(palette) = fetch_cover_palette(&url).await {
                let _ = tx.send(AppMessage::PaletteLoaded { url, palette });
            }
        });
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.player.stop();
            let _ = self.config.save();
            self.should_quit = true;
            return;
        }

        if self.show_help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q')) {
                self.show_help = false;
            }
            return;
        }

        if self.editing_search {
            self.handle_search_input_key(key);
            return;
        }

        if self.editing_filter {
            self.handle_filter_input_key(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') => {
                self.player.stop();
                let _ = self.config.save();
                self.should_quit = true;
            }
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Sidebar => Focus::Main,
                    Focus::Main => Focus::Sidebar,
                };
            }
            KeyCode::Char('1') => {
                self.view = View::Tracks;
                self.focus = Focus::Main;
            }
            KeyCode::Char('2') => {
                self.view = View::Search;
                self.focus = Focus::Main;
            }
            KeyCode::Char('3') => {
                self.view = View::Lyrics;
                self.focus = Focus::Main;
                if let Some(cur) = self.displayed_track().cloned() {
                    self.ensure_lyrics_for(&cur);
                }
            }
            KeyCode::Char('4') => {
                self.view = View::Queue;
                self.focus = Focus::Main;
            }
            KeyCode::Char('5') => {
                self.devices = list_audio_devices();
                let spotify = self.spotify.clone();
                let tx = self.msg_tx.clone();
                tokio::spawn(async move {
                    if let Ok(list) = spotify.devices().await {
                        let _ = tx.send(AppMessage::ConnectDevicesLoaded(list));
                    }
                });
                self.device_idx = 0;
                self.view = View::Devices;
                self.focus = Focus::Main;
            }
            KeyCode::Char('/') => {
                self.view = View::Search;
                self.focus = Focus::Main;
                self.editing_search = true;
            }
            KeyCode::Char('f') if self.view == View::Tracks => {
                self.focus = Focus::Main;
                self.editing_filter = true;
            }
            KeyCode::Esc if self.view == View::Tracks && !self.tracks_filter.is_empty() => {
                self.tracks_filter.clear();
                self.track_idx = 0;
                self.set_status("Filter cleared");
            }
            KeyCode::Char(' ') => self.toggle_play_pause(),
            KeyCode::Char('n') | KeyCode::Char('>') => {
                if let Some(device_id) = self.remote_device_id() {
                    let spotify = self.spotify.clone();
                    let tx = self.msg_tx.clone();
                    tokio::spawn(async move {
                        let res = spotify.next_track(Some(&device_id)).await;
                        handle_remote_result(&spotify, &tx, "Next", &device_id, res, true).await;
                    });
                } else if let Some(t) = self.queue.next(false) {
                    self.start_track(&t);
                }
            }
            KeyCode::Char('p') | KeyCode::Char('<') => {
                if let Some(device_id) = self.remote_device_id() {
                    let spotify = self.spotify.clone();
                    let tx = self.msg_tx.clone();
                    let restart = self.live_position_ms() > 3_000;
                    tokio::spawn(async move {
                        let res = if restart {
                            spotify.seek(0, Some(&device_id)).await
                        } else {
                            spotify.prev_track(Some(&device_id)).await
                        };
                        handle_remote_result(&spotify, &tx, "Prev", &device_id, res, true).await;
                    });
                } else if self.live_position_ms() > 3_000 {
                    self.player.seek(0);
                    self.position_ms = 0;
                    self.position_updated_at = Some(Instant::now());
                } else if let Some(t) = self.queue.prev() {
                    self.start_track(&t);
                }
            }
            KeyCode::Char('s') => {
                self.queue.toggle_shuffle();
                let enabled = self.queue.shuffle;
                let state = if enabled { "ON" } else { "OFF" };
                self.set_status(format!("Shuffle: {state}"));
                if let Some(device_id) = self.remote_device_id() {
                    let spotify = self.spotify.clone();
                    let tx = self.msg_tx.clone();
                    tokio::spawn(async move {
                        let res = spotify.set_shuffle(enabled, Some(&device_id)).await;
                        handle_remote_result(&spotify, &tx, "Shuffle", &device_id, res, false)
                            .await;
                    });
                }
            }
            KeyCode::Char('r') => {
                self.queue.repeat = self.queue.repeat.cycle();
                let mode = self.queue.repeat;
                self.set_status(format!("Repeat: {}", mode.label()));
                if let Some(device_id) = self.remote_device_id() {
                    let spotify = self.spotify.clone();
                    let tx = self.msg_tx.clone();
                    let api_mode = match mode {
                        RepeatMode::Off => RepeatState::Off,
                        RepeatMode::All => RepeatState::Context,
                        RepeatMode::One => RepeatState::Track,
                    };
                    tokio::spawn(async move {
                        let res = spotify.set_repeat(api_mode, Some(&device_id)).await;
                        handle_remote_result(&spotify, &tx, "Repeat", &device_id, res, false)
                            .await;
                    });
                }
            }
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_volume(5),
            KeyCode::Char('-') => self.adjust_volume(-5),
            KeyCode::Char(']') => self.seek_relative(5_000),
            KeyCode::Char('[') => self.seek_relative(-5_000),
            KeyCode::Char('L') => self.like_current_or_selected(),
            KeyCode::Right if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.cycle_visualizer_theme(true);
            }
            KeyCode::Left if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.cycle_visualizer_theme(false);
            }
            KeyCode::Char('h') | KeyCode::Left => self.focus = Focus::Sidebar,
            KeyCode::Char('l') | KeyCode::Right => self.focus = Focus::Main,
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(-1),
            KeyCode::Enter => self.activate_selected(),
            KeyCode::Char('a') => self.add_selected_to_queue(),
            KeyCode::Char('d') if self.view == View::Queue && self.focus == Focus::Main => {
                self.remove_selected_from_queue();
            }
            KeyCode::Char('t') if self.view == View::Search && self.focus == Focus::Main => {
                self.search_tab = match self.search_tab {
                    SearchTab::Tracks => SearchTab::Albums,
                    SearchTab::Albums => SearchTab::Artists,
                    SearchTab::Artists => SearchTab::Tracks,
                };
                self.search_idx = 0;
            }
            _ => {}
        }
    }

    fn handle_search_input_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.editing_search = false,
            KeyCode::Enter => {
                self.editing_search = false;
                let query = self.search_input.clone();
                let spotify = self.spotify.clone();
                let tx = self.msg_tx.clone();
                self.set_status(format!("Searching \"{query}\"..."));
                tokio::spawn(async move {
                    match spotify.search(&query).await {
                        Ok(results) => {
                            let _ = tx.send(AppMessage::SearchLoaded(results));
                        }
                        Err(e) => {
                            let _ = tx.send(AppMessage::Error(format!("Search error: {e}")));
                        }
                    }
                });
            }
            KeyCode::Backspace => {
                self.search_input.pop();
            }
            KeyCode::Char(c) => {
                self.search_input.push(c);
            }
            _ => {}
        }
    }

    fn handle_filter_input_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.tracks_filter.clear();
                self.editing_filter = false;
                self.track_idx = 0;
            }
            KeyCode::Enter => {
                self.editing_filter = false;
                self.clamp_track_idx();
            }
            KeyCode::Backspace => {
                self.tracks_filter.pop();
                self.clamp_track_idx();
            }
            KeyCode::Char(c) => {
                self.tracks_filter.push(c);
                self.clamp_track_idx();
            }
            _ => {}
        }
    }

    fn toggle_play_pause(&mut self) {
        if let Some(device_id) = self.remote_device_id() {
            let spotify = self.spotify.clone();
            let tx = self.msg_tx.clone();
            let pause = self.is_playing;
            if pause {
                self.position_ms = self.live_position_ms();
                self.position_updated_at = None;
                self.is_playing = false;
                self.set_status("Paused");
            } else {
                self.position_updated_at = Some(Instant::now());
                self.is_playing = true;
                self.set_status("Playing");
            }
            tokio::spawn(async move {
                let res = if pause {
                    spotify.pause(Some(&device_id)).await
                } else {
                    spotify.resume(Some(&device_id)).await
                };
                handle_remote_result(&spotify, &tx, "Playback control", &device_id, res, false)
                    .await;
            });
            return;
        }
        if self.queue.current_track().is_none() {
            let filtered: Vec<Track> = self
                .filtered_track_indices()
                .into_iter()
                .map(|i| self.tracks[i].clone())
                .collect();
            if !filtered.is_empty() {
                if let Some(t) = self.queue.set_context_and_play(filtered, self.track_idx) {
                    self.start_track(&t);
                }
            }
            return;
        }
        if self.is_playing {
            self.position_ms = self.live_position_ms();
            self.position_updated_at = None;
            self.is_playing = false;
            self.player.pause();
            self.set_status("Paused");
        } else {
            self.position_updated_at = Some(Instant::now());
            self.is_playing = true;
            self.player.play();
            self.set_status("Playing");
        }
    }

    fn adjust_volume(&mut self, delta: i16) {
        if let Some(device_id) = self.remote_device_id() {
            if let Some(dev) = self.active_connect_device.as_ref() {
                if !dev.supports_volume {
                    self.set_status(format!(
                        "{} does not allow remote volume control",
                        dev.name
                    ));
                    return;
                }
            }
            let next = (self.volume as i16 + delta).clamp(0, 100) as u8;
            self.volume = next;
            self.config.volume = next;
            let spotify = self.spotify.clone();
            let tx = self.msg_tx.clone();
            tokio::spawn(async move {
                let res = spotify.set_volume(next, Some(&device_id)).await;
                handle_remote_result(&spotify, &tx, "Volume", &device_id, res, false).await;
            });
            self.set_status(format!("Volume: {next}%"));
            return;
        }
        let next = (self.volume as i16 + delta).clamp(0, 100) as u8;
        self.volume = next;
        self.config.volume = next;
        self.player.set_volume(next);
        self.set_status(format!("Volume: {next}%"));
    }

    fn seek_relative(&mut self, delta_ms: i64) {
        if self.displayed_track().is_none() || self.duration_ms == 0 {
            return;
        }
        let cur = self.live_position_ms() as i64;
        let max = self.duration_ms as i64;
        let target = (cur + delta_ms).clamp(0, max) as u64;
        self.position_ms = target;
        if self.is_playing {
            self.position_updated_at = Some(Instant::now());
        }
        if let Some(device_id) = self.remote_device_id() {
            let spotify = self.spotify.clone();
            let tx = self.msg_tx.clone();
            tokio::spawn(async move {
                let res = spotify.seek(target as u32, Some(&device_id)).await;
                handle_remote_result(&spotify, &tx, "Seek", &device_id, res, false).await;
            });
        } else {
            self.player.seek(target as u32);
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        match self.focus {
            Focus::Sidebar => {
                self.sidebar_idx = shift_idx(self.sidebar_idx, delta, self.playlists.len());
            }
            Focus::Main => match self.view {
                View::Tracks => {
                    let len = self.filtered_track_indices().len();
                    self.track_idx = shift_idx(self.track_idx, delta, len);
                }
                View::Search => {
                    let len = match self.search_tab {
                        SearchTab::Tracks => self.search_results.tracks.len(),
                        SearchTab::Albums => self.search_results.albums.len(),
                        SearchTab::Artists => self.search_results.artists.len(),
                    };
                    self.search_idx = shift_idx(self.search_idx, delta, len);
                }
                View::Lyrics => {
                    let len = match &self.lyrics {
                        LyricsState::Synced(l) => l.len(),
                        LyricsState::Plain(l) => l.len(),
                        _ => 0,
                    };
                    self.lyrics_scroll = shift_idx(self.lyrics_scroll, delta, len);
                }
                View::Queue => {
                    self.track_idx = shift_idx(self.track_idx, delta, self.queue.order.len());
                }
                View::Devices => {
                    self.device_idx = shift_idx(self.device_idx, delta, self.total_device_rows());
                }
            },
        }
    }

    fn activate_selected(&mut self) {
        match self.focus {
            Focus::Sidebar => {
                let Some(pl) = self.playlists.get(self.sidebar_idx).cloned() else {
                    return;
                };
                let spotify = self.spotify.clone();
                let tx = self.msg_tx.clone();
                self.set_status(format!("Loading \"{}\"...", pl.name));
                tokio::spawn(async move {
                    let res = if pl.is_liked {
                        spotify.liked_tracks().await
                    } else {
                        spotify.playlist_tracks(&pl.id).await
                    };
                    match res {
                        Ok(tracks) => {
                            let _ = tx.send(AppMessage::TracksLoaded {
                                title: pl.name,
                                tracks,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(AppMessage::Error(format!("Load failed: {e}")));
                        }
                    }
                });
                self.focus = Focus::Main;
            }
            Focus::Main => match self.view {
                View::Tracks => {
                    let filtered: Vec<Track> = self
                        .filtered_track_indices()
                        .into_iter()
                        .map(|i| self.tracks[i].clone())
                        .collect();
                    if let Some(track) = self.queue.set_context_and_play(filtered, self.track_idx) {
                        self.start_track(&track);
                    }
                }
                View::Search => match self.search_tab {
                    SearchTab::Tracks => {
                        if let Some(track) = self
                            .queue
                            .set_context_and_play(self.search_results.tracks.clone(), self.search_idx)
                        {
                            self.start_track(&track);
                        }
                    }
                    SearchTab::Albums => {
                        let Some(album) = self.search_results.albums.get(self.search_idx).cloned() else {
                            return;
                        };
                        let spotify = self.spotify.clone();
                        let tx = self.msg_tx.clone();
                        self.set_status(format!("Loading album \"{}\"...", album.name));
                        tokio::spawn(async move {
                            match spotify
                                .album_tracks(&album.id, &album.name, album.cover_url.as_deref())
                                .await
                            {
                                Ok(tracks) => {
                                    let _ = tx.send(AppMessage::TracksLoaded {
                                        title: format!("Album: {}", album.name),
                                        tracks,
                                    });
                                }
                                Err(e) => {
                                    let _ = tx.send(AppMessage::Error(format!("Album error: {e}")));
                                }
                            }
                        });
                    }
                    SearchTab::Artists => {
                        let Some(artist) = self.search_results.artists.get(self.search_idx).cloned() else {
                            return;
                        };
                        let spotify = self.spotify.clone();
                        let tx = self.msg_tx.clone();
                        self.set_status(format!("Loading tracks for {}...", artist.name));
                        tokio::spawn(async move {
                            match spotify.artist_tracks(&artist.name).await {
                                Ok(tracks) => {
                                    let _ = tx.send(AppMessage::TracksLoaded {
                                        title: format!("Artist: {}", artist.name),
                                        tracks,
                                    });
                                }
                                Err(e) => {
                                    let _ = tx.send(AppMessage::Error(format!("Artist error: {e}")));
                                }
                            }
                        });
                    }
                },
                View::Queue => {
                    if let Some(t) = self.queue.jump_to_order_pos(self.track_idx) {
                        self.start_track(&t);
                    }
                }
                View::Devices => {
                    if let Some(cd) = self.connect_devices.get(self.device_idx).cloned() {
                        // Spotify's Connect API returns HTTP 500 when transferring to Soloist's device ID;
                        // activate locally over Soloist WS and load the synced track directly instead.
                        if cd.name == self.soloist_device_name {
                            let resume_track = self.displayed_track().cloned();
                            let resume_pos_ms = self.live_position_ms() as u32;
                            let play = self.is_playing;
                            self.active_connect_device = Some(ConnectDevice {
                                is_active: true,
                                ..cd.clone()
                            });
                            self.remote_track = None;
                            self.player.activate();
                            if let Some(track) = resume_track {
                                if let Err(e) =
                                    self.player.load_track(&track, play, resume_pos_ms)
                                {
                                    self.set_error(format!("Local transfer failed: {e}"));
                                } else {
                                    self.duration_ms = track.duration_ms as u64;
                                    self.set_status(format!(
                                        "Active device: {} (local)",
                                        self.soloist_device_name
                                    ));
                                }
                            } else {
                                self.set_status(format!(
                                    "Active device: {} (local)",
                                    self.soloist_device_name
                                ));
                            }
                            return;
                        }

                        let spotify = self.spotify.clone();
                        let tx = self.msg_tx.clone();
                        let play = self.is_playing;
                        let name = cd.name.clone();
                        let id = cd.id.clone();
                        self.set_status(format!("Transferring playback to {name}..."));
                        tokio::spawn(async move {
                            match spotify.transfer_playback(&id, play).await {
                                Ok(()) => {
                                    let _ = tx.send(AppMessage::Status(format!(
                                        "Active device: {name}"
                                    )));
                                    if let Ok(snap) = spotify.playback_state().await {
                                        let _ = tx.send(AppMessage::ConnectStateSynced(snap));
                                    }
                                    if let Ok(list) = spotify.devices().await {
                                        let _ = tx.send(AppMessage::ConnectDevicesLoaded(list));
                                    }
                                }
                                Err(e) => {
                                    let _ = tx.send(AppMessage::Error(format!(
                                        "Transfer failed: {e}"
                                    )));
                                }
                            }
                        });
                    } else if let Some(local_idx) =
                        self.device_idx.checked_sub(self.connect_devices.len())
                    {
                        if let Some(dev) = self.devices.get(local_idx).cloned() {
                            self.pending_device_switch = Some(dev.id);
                            self.set_status(format!(
                                "Switching audio output to {} ({})...",
                                dev.label, dev.backend
                            ));
                        }
                    }
                }
                View::Lyrics => {}
            },
        }
    }

    fn add_selected_to_queue(&mut self) {
        if self.focus != Focus::Main {
            return;
        }
        let maybe_track = match self.view {
            View::Tracks => self
                .filtered_track_indices()
                .get(self.track_idx)
                .and_then(|&i| self.tracks.get(i))
                .cloned(),
            View::Search if self.search_tab == SearchTab::Tracks => {
                self.search_results.tracks.get(self.search_idx).cloned()
            }
            _ => None,
        };
        if let Some(track) = maybe_track {
            let title = track.title.clone();
            self.queue.push(track);
            self.set_status(format!("Queued: {title}"));
        }
    }

    fn remove_selected_from_queue(&mut self) {
        self.queue.remove_at_order_pos(self.track_idx);
        self.track_idx = self.track_idx.min(self.queue.order.len().saturating_sub(1));
        self.set_status("Removed item from queue");
    }

    fn like_current_or_selected(&mut self) {
        let track = match (self.focus, self.view) {
            (Focus::Main, View::Tracks) => self
                .filtered_track_indices()
                .get(self.track_idx)
                .and_then(|&i| self.tracks.get(i))
                .cloned(),
            (Focus::Main, View::Search) if self.search_tab == SearchTab::Tracks => {
                self.search_results.tracks.get(self.search_idx).cloned()
            }
            _ => self.queue.current_track().cloned(),
        };
        let Some(track) = track else {
            return;
        };
        let spotify = self.spotify.clone();
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            match spotify.save_track(&track.uri).await {
                Ok(()) => {
                    let _ = tx.send(AppMessage::Status(format!("Saved ♥ {}", track.title)));
                }
                Err(e) => {
                    let _ = tx.send(AppMessage::Error(format!("Save failed: {e}")));
                }
            }
        });
    }
}

async fn handle_remote_result(
    spotify: &SpotifyClient,
    tx: &mpsc::UnboundedSender<AppMessage>,
    action: &str,
    device_id: &str,
    res: anyhow::Result<()>,
    resync_on_ok: bool,
) {
    match res {
        Ok(()) => {
            if resync_on_ok {
                if let Ok(snap) = spotify.playback_state().await {
                    let _ = tx.send(AppMessage::ConnectStateSynced(snap));
                }
            }
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("404") || msg.contains("403") {
                if let Ok(snap) = spotify.playback_state().await {
                    let message = if msg.contains("404") {
                        classify_remote_404(action, device_id, snap.as_ref(), &msg)
                    } else {
                        match classify_remote_403(action, snap.as_ref(), &msg) {
                            Ok(status) => {
                                let _ = tx.send(AppMessage::ConnectStateSynced(snap));
                                let _ = tx.send(AppMessage::Status(status));
                                return;
                            }
                            Err(err) => err,
                        }
                    };
                    let _ = tx.send(AppMessage::ConnectStateSynced(snap));
                    let _ = tx.send(AppMessage::Error(message));
                    return;
                }
            }
            let _ = tx.send(AppMessage::Error(format!("{action} failed: {msg}")));
        }
    }
}

/// Returns `Ok(status)` when a 403 "Restriction violated" merely meant the remote
/// device was already in the requested play/pause state (race between polls).
fn classify_remote_403(
    action: &str,
    snap: Option<&PlaybackSnapshot>,
    raw_err: &str,
) -> Result<String, String> {
    if raw_err.contains("Restriction violated") {
        if action == "Playback control" {
            if let Some(s) = snap {
                return Ok(if s.is_playing {
                    "Playing (synced)".to_string()
                } else {
                    "Paused (synced)".to_string()
                });
            }
        }
        return Err(format!("{action} not allowed right now (state synced)"));
    }
    Err(format!("{action} failed: {raw_err}"))
}

fn classify_remote_404(
    action: &str,
    device_id: &str,
    snap: Option<&PlaybackSnapshot>,
    raw_err: &str,
) -> String {
    match snap {
        None => format!("{action} failed: no active Spotify device"),
        Some(s) if s.device.as_ref().map(|d| d.id.as_str()) != Some(device_id) => {
            format!("{action} failed: active device changed, state synced")
        }
        Some(_) => format!("{action} failed: {raw_err}"),
    }
}

fn filter_track_indices(tracks: &[Track], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..tracks.len()).collect();
    }
    tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.title.to_lowercase().contains(&q)
                || t.artist.to_lowercase().contains(&q)
                || t.album.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

fn shift_idx(current: usize, delta: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let next = current as isize + delta;
    next.clamp(0, len as isize - 1) as usize
}

pub fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

/// Dampens network RTT jitter so synced lyrics never bounce backward/forward
/// during normal polling, while snapping immediately on seeks or large drift.
fn smooth_clock_sync(local_est_ms: u64, remote_ms: u64) -> u64 {
    let diff = remote_ms as i64 - local_est_ms as i64;
    if diff.abs() > 350 {
        remote_ms
    } else {
        (local_est_ms as i64 + diff / 4).max(0) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_clock_sync_dampens_jitter_and_snaps_on_seek() {
        // Small network jitter gets eased gently (no hard backward jump).
        assert_eq!(smooth_clock_sync(10_000, 9_800), 9_950);
        assert_eq!(smooth_clock_sync(10_000, 10_200), 10_050);
        // Real seek / large drift snaps immediately.
        assert_eq!(smooth_clock_sync(10_000, 15_000), 15_000);
        assert_eq!(smooth_clock_sync(10_000, 4_000), 4_000);
    }

    #[test]
    fn classify_remote_404_explains_stale_or_changed_device() {
        assert_eq!(
            classify_remote_404("Seek", "dev-1", None, "404 Not Found"),
            "Seek failed: no active Spotify device"
        );
        let other = PlaybackSnapshot {
            track: None,
            is_playing: true,
            progress_ms: 0,
            volume_percent: Some(50),
            shuffle_state: false,
            repeat_state: RepeatState::Off,
            device: Some(ConnectDevice {
                id: "dev-2".to_string(),
                name: "synthTUI".to_string(),
                device_type: "Computer".to_string(),
                is_active: true,
                volume_percent: Some(50),
                supports_volume: true,
            }),
        };
        assert_eq!(
            classify_remote_404("Seek", "dev-1", Some(&other), "404 Not Found"),
            "Seek failed: active device changed, state synced"
        );
        let mut same = other;
        same.device.as_mut().unwrap().id = "dev-1".to_string();
        assert_eq!(
            classify_remote_404("Seek", "dev-1", Some(&same), "Spotify API 404 Not Found: Not found."),
            "Seek failed: Spotify API 404 Not Found: Not found."
        );
    }

    #[test]
    fn classify_remote_403_syncs_restriction_violated() {
        let paused = PlaybackSnapshot {
            track: None,
            is_playing: false,
            progress_ms: 1000,
            volume_percent: None,
            shuffle_state: false,
            repeat_state: RepeatState::Off,
            device: None,
        };
        assert_eq!(
            classify_remote_403(
                "Playback control",
                Some(&paused),
                "Spotify API 403 Forbidden: Player command failed: Restriction violated (UNKNOWN)"
            ),
            Ok("Paused (synced)".to_string())
        );
        assert_eq!(
            classify_remote_403(
                "Prev",
                Some(&paused),
                "Spotify API 403 Forbidden: Player command failed: Restriction violated (UNKNOWN)"
            ),
            Err("Prev not allowed right now (state synced)".to_string())
        );
    }

    #[test]
    fn filter_track_indices_matches_title_artist_and_album_case_insensitively() {
        let mk = |id: &str, title: &str, artist: &str, album: &str| Track {
            id: id.to_string(),
            uri: format!("spotify:track:{id}"),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration_ms: 200_000,
            cover_url: None,
        };
        let tracks = vec![
            mk("1", "Midnight City", "M83", "Hurry Up, We're Dreaming"),
            mk("2", "Blinding Lights", "The Weeknd", "After Hours"),
            mk("3", "Sunset", "The Midnight", "Endless Summer"),
        ];

        assert_eq!(filter_track_indices(&tracks, ""), vec![0, 1, 2]);
        assert_eq!(filter_track_indices(&tracks, "   "), vec![0, 1, 2]);
        assert_eq!(filter_track_indices(&tracks, "MIDNIGHT"), vec![0, 2]);
        assert_eq!(filter_track_indices(&tracks, "weeknd"), vec![1]);
        assert_eq!(filter_track_indices(&tracks, "endless"), vec![2]);
        assert!(filter_track_indices(&tracks, "nonexistent").is_empty());
    }
}
