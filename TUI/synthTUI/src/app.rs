use crate::{
    audio::{AudioDevice, list_audio_devices},
    config::Config,
    cover::{CoverArt, fetch_cover_art},
    lyrics::{LyricsState, fetch_lyrics},
    player::{PlaybackQueue, PlayerEngine, PlayerEvent},
    spotify::{PlaylistSummary, SearchResults, SpotifyClient, Track},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{
    cell::RefCell,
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
    ProfileLoaded(String),
    PlaylistsLoaded(Vec<PlaylistSummary>),
    TracksLoaded { title: String, tracks: Vec<Track> },
    SearchLoaded(SearchResults),
    LyricsLoaded { track_id: String, state: LyricsState },
    CoverLoaded { url: String, art: CoverArt },
    Status(String),
    Error(String),
}

pub struct App {
    pub config: Config,
    pub spotify: SpotifyClient,
    pub player: PlayerEngine,
    pub msg_tx: mpsc::UnboundedSender<AppMessage>,

    pub user_name: String,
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

    // Cover art
    pub cover_art: Option<CoverArt>,
    pub cover_url: Option<String>,
    pub cover_cache: HashMap<String, CoverArt>,
    pub cover_resampled: RefCell<Option<(String, u32, u32, Vec<u8>)>>,

    // Local audio output devices
    pub devices: Vec<AudioDevice>,
    pub device_idx: usize,
    pub active_device_id: Option<String>,

    // Soloist state
    pub soloist_logged_in: bool,
    pub soloist_device_name: String,
    pub audio_quality: Option<String>,
    pub pending_device_switch: Option<Option<String>>,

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
        let volume = config.volume;
        let soloist_device_name = config.soloist_device_name.clone();

        Self {
            config,
            spotify,
            player,
            msg_tx,
            user_name: "Connecting...".to_string(),
            focus: Focus::Sidebar,
            view: View::Tracks,
            show_help: false,
            should_quit: false,
            playlists: Vec::new(),
            sidebar_idx: 0,
            tracks_title: "Library".to_string(),
            tracks: Vec::new(),
            track_idx: 0,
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
            cover_art: None,
            cover_url: None,
            cover_cache: HashMap::new(),
            cover_resampled: RefCell::new(None),
            devices,
            device_idx,
            active_device_id,
            soloist_logged_in: false,
            soloist_device_name,
            audio_quality: None,
            pending_device_switch: None,
            status: "Press ? for help • Enter to play • / to search".to_string(),
            status_is_error: false,
        }
    }

    pub fn kick_initial_load(&self) {
        let spotify = self.spotify.clone();
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            match spotify.me_display_name().await {
                Ok(name) => {
                    let _ = tx.send(AppMessage::ProfileLoaded(name));
                }
                Err(e) => {
                    let _ = tx.send(AppMessage::Error(format!("Profile error: {e}")));
                }
            }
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
            AppMessage::ProfileLoaded(name) => {
                self.user_name = name;
            }
            AppMessage::PlaylistsLoaded(list) => {
                self.playlists = list;
                self.sidebar_idx = self.sidebar_idx.min(self.playlists.len().saturating_sub(1));
            }
            AppMessage::TracksLoaded { title, tracks } => {
                self.tracks_title = title;
                let count = tracks.len();
                self.tracks = tracks;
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
                if self
                    .queue
                    .current_track()
                    .is_some_and(|t| t.id == track_id)
                {
                    self.lyrics = state;
                    self.lyrics_scroll = 0;
                }
            }
            AppMessage::CoverLoaded { url, art } => {
                self.cover_cache.insert(url.clone(), art.clone());
                if self.cover_url.as_deref() == Some(url.as_str()) {
                    self.cover_art = Some(art);
                    *self.cover_resampled.borrow_mut() = None;
                }
            }
            AppMessage::Status(s) => self.set_status(s),
            AppMessage::Error(e) => self.set_error(e),
        }
    }

    pub fn handle_player_event(&mut self, event: PlayerEvent) {
        match event {
            PlayerEvent::AuthState {
                logged_in,
                is_active: _,
                device_name,
            } => {
                let was_logged_in = self.soloist_logged_in;
                self.soloist_logged_in = logged_in;
                if !device_name.is_empty() {
                    self.soloist_device_name = device_name;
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
                self.position_ms = position_ms;
                if self.is_playing {
                    self.position_updated_at = Some(Instant::now());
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

    pub fn start_track(&mut self, track: &Track) {
        self.duration_ms = track.duration_ms as u64;
        self.position_ms = 0;
        self.position_updated_at = Some(Instant::now());
        self.is_loading_track = true;

        match self.player.load_track(track, true, 0) {
            Ok(()) => {
                self.is_playing = true;
                self.set_status(format!("Playing: {} — {}", track.title, track.artist));
                self.ensure_lyrics_for(track);
                self.ensure_cover_for(track);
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
        self.lyrics = LyricsState::Loading(track.title.clone());
        let track_clone = track.clone();
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            let state = match fetch_lyrics(&track_clone).await {
                Ok(s) => s,
                Err(e) => LyricsState::NotFound(format!("Lyrics error: {e}")),
            };
            let _ = tx.send(AppMessage::LyricsLoaded {
                track_id: track_clone.id,
                state,
            });
        });
    }

    fn ensure_cover_for(&mut self, track: &Track) {
        let Some(url) = track.cover_url.clone() else {
            self.cover_url = None;
            self.cover_art = None;
            *self.cover_resampled.borrow_mut() = None;
            return;
        };
        if self.cover_url.as_deref() == Some(url.as_str()) && self.cover_art.is_some() {
            return;
        }
        *self.cover_resampled.borrow_mut() = None;
        if let Some(cached) = self.cover_cache.get(&url).cloned() {
            self.cover_url = Some(url);
            self.cover_art = Some(cached);
            return;
        }
        self.cover_url = Some(url.clone());
        self.cover_art = None;
        let tx = self.msg_tx.clone();
        tokio::spawn(async move {
            if let Ok(art) = fetch_cover_art(&url).await {
                let _ = tx.send(AppMessage::CoverLoaded { url, art });
            }
        });
    }

    pub fn with_cover_pixels<R>(
        &self,
        url: &str,
        art: &CoverArt,
        target_w: u32,
        target_h: u32,
        f: impl FnOnce(&[u8]) -> R,
    ) -> R {
        let mut cache = self.cover_resampled.borrow_mut();
        let needs_resample = !matches!(
            cache.as_ref(),
            Some((u, w, h, _)) if u == url && *w == target_w && *h == target_h
        );
        if needs_resample {
            let pixels = art.resample(target_w, target_h);
            *cache = Some((url.to_string(), target_w, target_h, pixels));
        }
        f(&cache.as_ref().expect("cover cache populated").3)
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
                if let Some(cur) = self.queue.current_track().cloned() {
                    self.ensure_lyrics_for(&cur);
                }
            }
            KeyCode::Char('4') => {
                self.view = View::Queue;
                self.focus = Focus::Main;
            }
            KeyCode::Char('5') => {
                self.devices = list_audio_devices();
                self.device_idx = self
                    .devices
                    .iter()
                    .position(|d| d.id == self.active_device_id)
                    .unwrap_or(0);
                self.view = View::Devices;
                self.focus = Focus::Main;
            }
            KeyCode::Char('/') => {
                self.view = View::Search;
                self.focus = Focus::Main;
                self.editing_search = true;
            }
            KeyCode::Char(' ') => self.toggle_play_pause(),
            KeyCode::Char('n') | KeyCode::Char('>') => {
                if let Some(t) = self.queue.next(false) {
                    self.start_track(&t);
                }
            }
            KeyCode::Char('p') | KeyCode::Char('<') => {
                if self.live_position_ms() > 3_000 {
                    self.player.seek(0);
                    self.position_ms = 0;
                    self.position_updated_at = Some(Instant::now());
                } else if let Some(t) = self.queue.prev() {
                    self.start_track(&t);
                }
            }
            KeyCode::Char('s') => {
                self.queue.toggle_shuffle();
                let state = if self.queue.shuffle { "ON" } else { "OFF" };
                self.set_status(format!("Shuffle: {state}"));
            }
            KeyCode::Char('r') => {
                self.queue.repeat = self.queue.repeat.cycle();
                self.set_status(format!("Repeat: {}", self.queue.repeat.label()));
            }
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_volume(5),
            KeyCode::Char('-') => self.adjust_volume(-5),
            KeyCode::Char(']') => self.seek_relative(5_000),
            KeyCode::Char('[') => self.seek_relative(-5_000),
            KeyCode::Char('L') => self.like_current_or_selected(),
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

    fn toggle_play_pause(&mut self) {
        if self.queue.current_track().is_none() {
            if !self.tracks.is_empty() {
                if let Some(t) = self.queue.set_context_and_play(self.tracks.clone(), self.track_idx) {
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
        let next = (self.volume as i16 + delta).clamp(0, 100) as u8;
        self.volume = next;
        self.config.volume = next;
        self.player.set_volume(next);
        self.set_status(format!("Volume: {next}%"));
    }

    fn seek_relative(&mut self, delta_ms: i64) {
        if self.queue.current_track().is_none() {
            return;
        }
        let cur = self.live_position_ms() as i64;
        let max = self.duration_ms as i64;
        let target = (cur + delta_ms).clamp(0, max.max(0)) as u64;
        self.position_ms = target;
        if self.is_playing {
            self.position_updated_at = Some(Instant::now());
        }
        self.player.seek(target as u32);
    }

    fn move_cursor(&mut self, delta: isize) {
        match self.focus {
            Focus::Sidebar => {
                self.sidebar_idx = shift_idx(self.sidebar_idx, delta, self.playlists.len());
            }
            Focus::Main => match self.view {
                View::Tracks => {
                    self.track_idx = shift_idx(self.track_idx, delta, self.tracks.len());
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
                    self.device_idx = shift_idx(self.device_idx, delta, self.devices.len());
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
                    if let Some(track) = self
                        .queue
                        .set_context_and_play(self.tracks.clone(), self.track_idx)
                    {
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
                        self.set_status(format!("Loading top tracks for {}...", artist.name));
                        tokio::spawn(async move {
                            match spotify.artist_top_tracks(&artist.id).await {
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
                    if let Some(dev) = self.devices.get(self.device_idx).cloned() {
                        self.pending_device_switch = Some(dev.id);
                        self.set_status(format!(
                            "Switching audio output to {} ({})...",
                            dev.label, dev.backend
                        ));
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
            View::Tracks => self.tracks.get(self.track_idx).cloned(),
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
            (Focus::Main, View::Tracks) => self.tracks.get(self.track_idx).cloned(),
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
