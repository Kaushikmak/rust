use crate::{audio::SubprocessSink, spotify::Track};
use anyhow::{Context, Result};
use librespot_core::{SpotifyUri, session::Session};
use librespot_playback::{
    config::PlayerConfig,
    mixer::{Mixer, MixerConfig, softmixer::SoftMixer},
    player::{Player, PlayerEvent, PlayerEventChannel},
};
use rand::seq::SliceRandom;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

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
            Some(_) if self.repeat == RepeatMode::All || (!auto_advance && self.repeat == RepeatMode::One) => {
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

pub struct PlayerEngine {
    player: Arc<Player>,
    mixer: SoftMixer,
    target_device: Arc<Mutex<Option<String>>>,
}

impl PlayerEngine {
    pub fn new(session: Session, initial_volume: u8, device: Option<String>) -> Result<(Self, PlayerEventChannel)> {
        let mut mixer_cfg = MixerConfig::default();
        mixer_cfg.volume_range = librespot_playback::config::VolumeCtrl::default().db_range();
        let mixer = SoftMixer::open(mixer_cfg).context("failed to initialize SoftMixer")?;
        mixer.set_volume(pct_to_u16(initial_volume));

        let player_cfg = PlayerConfig {
            position_update_interval: Some(Duration::from_millis(250)),
            ..PlayerConfig::default()
        };

        let target_device = Arc::new(Mutex::new(device));
        let sink_device = target_device.clone();
        let volume_getter = mixer.get_soft_volume();
        let player = Player::new(player_cfg, session, volume_getter, move || {
            Box::new(SubprocessSink::new(sink_device))
        });

        let events = player.get_player_event_channel();
        Ok((
            Self {
                player,
                mixer,
                target_device,
            },
            events,
        ))
    }

    pub fn load_track(&self, track: &Track, start_playing: bool, position_ms: u32) -> Result<()> {
        let uri = SpotifyUri::from_uri(&track.uri)
            .with_context(|| format!("invalid Spotify URI: {}", track.uri))?;
        self.player.load(uri, start_playing, position_ms);
        Ok(())
    }

    pub fn play(&self) {
        self.player.play();
    }

    pub fn pause(&self) {
        self.player.pause();
    }

    pub fn stop(&self) {
        self.player.stop();
    }

    pub fn seek(&self, position_ms: u32) {
        self.player.seek(position_ms);
    }

    pub fn set_volume(&self, pct: u8) {
        self.mixer.set_volume(pct_to_u16(pct));
        self.player.emit_volume_changed_event(pct_to_u16(pct));
    }

    pub fn set_audio_device(&self, device: Option<String>) {
        if let Ok(mut guard) = self.target_device.lock() {
            *guard = device;
        }
    }
}

pub fn pct_to_u16(pct: u8) -> u16 {
    let clamped = pct.min(100) as u32;
    ((clamped * u16::MAX as u32) / 100) as u16
}

pub use PlayerEvent as LibrespotEvent;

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
}
