mod app;
mod audio;
mod auth;
mod config;
mod lyrics;
mod palette;
mod player;
mod spotify;
mod ui;
mod visualizer;

use anyhow::{Context, Result};
use app::{App, AppMessage};
use auth::{StoredToken, login_web_api, refresh_web_token};
use config::Config;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{
        BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
        disable_raw_mode, enable_raw_mode,
    },
};
use player::{PlayerEngine, PlayerEvent};
use ratatui::{Terminal, backend::CrosstermBackend};
use spotify::SpotifyClient;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    sync::Mutex,
    time::Duration,
};
use tokio::sync::mpsc;

struct FileLogger {
    file: Mutex<fs::File>,
    echo_stderr: bool,
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("[{}] {}: {}\n", record.level(), record.target(), record.args());
        if self.echo_stderr {
            let _ = io::stderr().write_all(line.as_bytes());
        }
        if let Ok(mut f) = self.file.lock() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut f) = self.file.lock() {
            let _ = f.flush();
        }
    }
}

fn init_logger(echo_stderr: bool) {
    let dir = Config::cache_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("synthtui.log");
    if let Ok(file) = OpenOptions::new().create(true).write(true).truncate(true).open(path) {
        let _ = log::set_boxed_logger(Box::new(FileLogger {
            file: Mutex::new(file),
            echo_stderr,
        }));
        log::set_max_level(log::LevelFilter::Info);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let force_login = std::env::args().any(|a| a == "--login");
    let setup_soloist = std::env::args().any(|a| a == "--setup-soloist");
    let diag_mode = std::env::args().any(|a| a == "--diag");
    init_logger(diag_mode);
    let mut config = Config::load();

    if config.client_id.trim().is_empty() {
        prompt_for_client_id(&mut config)?;
    }

    let web_token = resolve_web_token(&config, force_login).await?;
    let spotify = SpotifyClient::new(config.client_id.clone(), web_token);

    if player::find_soloist_bin(&config).is_none() {
        eprintln!("Spotify Soloist binary not found.");
        eprintln!();
        eprintln!("Install Soloist (Linux x86_64) to ~/.local/bin/soloist:");
        eprintln!(
            "  curl --fail --location -o /tmp/soloist.tar.gz https://soloist-builds.spotifycdn.com/soloist_release_x86_64.tar.gz"
        );
        eprintln!("  tar -xzf /tmp/soloist.tar.gz -C /tmp");
        eprintln!("  mkdir -p ~/.local/bin && install -m 755 /tmp/soloist ~/.local/bin/soloist");
        eprintln!("  rm -f /tmp/soloist.tar.gz /tmp/soloist");
        eprintln!();
        eprintln!("Note: Soloist builds expire after 90 days. You can also set \"soloist_bin\" in:");
        eprintln!("  {}", Config::config_path().display());
        anyhow::bail!("Spotify Soloist binary not installed");
    }

    if setup_soloist || !player::has_api_key(&config) {
        prompt_for_soloist_api_key(&config)?;
    }

    let (player, mut player_events) = PlayerEngine::start(&config).await?;

    if diag_mode {
        return run_diag(&spotify, player, player_events).await;
    }

    let (msg_tx, mut msg_rx) = mpsc::unbounded_channel::<AppMessage>();
    let mut app = App::new(config, spotify, player, msg_tx);
    app.kick_initial_load();

    // Terminal setup
    enable_raw_mode().context("failed to enable raw mode")?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).context("failed to enter alternate screen")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("failed to initialize terminal")?;

    let result = run_loop(&mut terminal, &mut app, &mut player_events, &mut msg_rx).await;

    // Ensure Soloist and spectrum monitor stop cleanly and restore terminal state.
    app.spectrum.stop();
    app.player.stop();
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    result
}

fn prompt_for_soloist_api_key(config: &Config) -> Result<()> {
    println!("Spotify Soloist API key setup (Premium required)");
    println!();
    println!("1. Go to https://developer.spotify.com/dashboard/soloist");
    println!("2. Accept the terms and generate your personal Soloist API key.");
    println!("3. Paste your key below (stored via `soloist setup-api-key`).");
    println!();
    print!("Soloist API key: ");
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Soloist API key cannot be empty");
    }
    player::setup_api_key(config, trimmed)?;
    println!(
        "Saved Soloist API key under {}",
        Config::soloist_data_dir().display()
    );
    Ok(())
}

fn prompt_for_client_id(config: &mut Config) -> Result<()> {
    println!("Welcome to synthTUI — local Spotify TUI player (Premium required)");
    println!();
    println!("1. Go to https://developer.spotify.com/dashboard and create an app.");
    println!("2. Add this EXACT Redirect URI (Spotify requires 127.0.0.1, not localhost):");
    println!("   {}", config.redirect_uri());
    println!("3. Copy your Client ID and paste it below.");
    println!();
    print!("Spotify Client ID: ");
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Spotify Client ID cannot be empty");
    }
    config.client_id = trimmed.to_string();
    config.save()?;
    println!("Saved config to {}", Config::config_path().display());
    Ok(())
}

async fn resolve_web_token(config: &Config, force_login: bool) -> Result<StoredToken> {
    if !force_login {
        if let Some(tok) = StoredToken::load() {
            if tok.has_connect_scopes() {
                if !tok.is_expired() {
                    return Ok(tok);
                }
                if let Some(refresh) = tok.refresh_token.as_deref() {
                    if let Ok(new_tok) = refresh_web_token(&config.client_id, refresh).await {
                        if new_tok.has_connect_scopes() {
                            return Ok(new_tok);
                        }
                    }
                }
            } else {
                println!(
                    "Updating Spotify authorization to enable cross-device playback sync..."
                );
            }
        }
    }
    login_web_api(config).await
}

async fn run_diag(
    spotify: &SpotifyClient,
    player: PlayerEngine,
    mut events: mpsc::UnboundedReceiver<PlayerEvent>,
) -> Result<()> {
    let auth_deadline = tokio::time::sleep(Duration::from_secs(10));
    tokio::pin!(auth_deadline);
    let mut auth_state: Option<(bool, bool, String)> = None;

    while auth_state.is_none() {
        tokio::select! {
            Some(ev) = events.recv() => {
                eprintln!("EVENT: {ev:?}");
                if let PlayerEvent::AuthState { logged_in, is_active, device_name } = ev {
                    auth_state = Some((logged_in, is_active, device_name));
                }
            }
            _ = &mut auth_deadline => {
                eprintln!("=== diag: timed out waiting for auth_state ===");
                player.stop();
                return Ok(());
            }
        }
    }

    let Some((logged_in, is_active, device_name)) = auth_state else {
        player.stop();
        return Ok(());
    };
    eprintln!(
        "=== diag: auth_state logged_in={logged_in} is_active={is_active} device_name=\"{device_name}\" ==="
    );
    if !logged_in {
        eprintln!(
            "Not paired yet. Open the official Spotify app on the same LAN → Connect → '{device_name}'."
        );
        player.stop();
        return Ok(());
    }

    let tracks = spotify.liked_tracks().await?;
    let Some(first) = tracks.first() else {
        eprintln!("No liked tracks found");
        player.stop();
        return Ok(());
    };
    eprintln!(
        "=== diag: testing track: {} — {} ({}) ===",
        first.title, first.artist, first.uri
    );
    player.load_track(first, true, 0)?;

    let deadline = tokio::time::sleep(Duration::from_secs(12));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            Some(ev) = events.recv() => {
                eprintln!("EVENT: {ev:?}");
                if matches!(ev, PlayerEvent::Unavailable { .. }) {
                    break;
                }
                if matches!(ev, PlayerEvent::Playing { .. }) {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    break;
                }
            }
            _ = &mut deadline => {
                eprintln!("=== diag: timed out ===");
                break;
            }
        }
    }
    player.stop();
    Ok(())
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    player_events: &mut mpsc::UnboundedReceiver<PlayerEvent>,
    msg_rx: &mut mpsc::UnboundedReceiver<AppMessage>,
) -> Result<()> {
    let mut tick = tokio::time::interval(Duration::from_millis(80));
    let mut sync_tick = tokio::time::interval(Duration::from_millis(2500));
    sync_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    // Track UI transitions so we issue a full terminal clear whenever tabs, modals,
    // tracks, or complex-script (Indic/RTL/combining) lyric lines change — prevents
    // VTE/Ptyxis/GNOME Terminal from leaving orphaned combining-mark ghost cells (`◌ा`).
    let mut prev_view = app.view;
    let mut prev_focus = app.focus;
    let mut prev_help = app.show_help;
    let mut prev_track_id = app.displayed_track().map(|t| t.id.clone());
    let mut prev_lyric_sig: Option<(usize, bool)> = None;

    while !app.should_quit {
        let cur_track_id = app.displayed_track().map(|t| t.id.clone());
        let cur_lyric_sig = match &app.lyrics {
            lyrics::LyricsState::Synced(lines) if app.view == app::View::Lyrics => {
                let idx = lyrics::active_lyric_index(lines, app.live_position_ms()).unwrap_or(0);
                let has_combining = lines.iter().any(|l| lyrics::has_combining_marks(&l.text));
                Some((idx, has_combining))
            }
            lyrics::LyricsState::Plain(lines) if app.view == app::View::Lyrics => {
                let has_combining = lines.iter().any(|l| lyrics::has_combining_marks(l));
                Some((app.lyrics_scroll, has_combining))
            }
            _ => None,
        };
        let lyric_redraw_needs_clear = cur_lyric_sig != prev_lyric_sig
            && (cur_lyric_sig.is_some_and(|(_, has_combining)| has_combining)
                || prev_lyric_sig.is_some_and(|(_, has_combining)| has_combining));
        let needs_clear = app.view != prev_view
            || app.focus != prev_focus
            || app.show_help != prev_help
            || cur_track_id != prev_track_id
            || lyric_redraw_needs_clear;
        if needs_clear {
            let _ = execute!(terminal.backend_mut(), BeginSynchronizedUpdate);
            terminal.clear()?;
            prev_view = app.view;
            prev_focus = app.focus;
            prev_help = app.show_help;
            prev_track_id = cur_track_id;
            prev_lyric_sig = cur_lyric_sig;
        }
        let draw_err = terminal.draw(|f| ui::render(f, app)).err();
        if needs_clear {
            let _ = execute!(terminal.backend_mut(), EndSynchronizedUpdate);
        }
        if let Some(e) = draw_err {
            return Err(e.into());
        }

        tokio::select! {
            _ = sync_tick.tick() => {
                let spotify = app.spotify.clone();
                let tx = app.msg_tx.clone();
                tokio::spawn(async move {
                    let started = std::time::Instant::now();
                    if let Ok(mut snap) = spotify.playback_state().await {
                        if let Some(s) = snap.as_mut() {
                            if s.is_playing {
                                let half_rtt = (started.elapsed().as_millis() as u64 / 2).min(600);
                                s.progress_ms = s.progress_ms.saturating_add(half_rtt);
                            }
                        }
                        let _ = tx.send(AppMessage::ConnectStateSynced(snap));
                    }
                });
            }
            _ = tick.tick() => {
                while event::poll(Duration::from_millis(0))? {
                    if let Event::Key(key) = event::read()? {
                        app.handle_key(key);
                    }
                }
                if let Some(dev) = app.pending_device_switch.take() {
                    let was_playing = app.is_playing && !app.is_remote_active();
                    let resume_pos_ms = app.live_position_ms() as u32;
                    let cur_track = app.queue.current_track().cloned();
                    terminal.draw(|f| ui::render(f, app))?;
                    match app.player.set_audio_device(dev.clone()).await {
                        Ok(()) => {
                            app.active_device_id = dev.clone();
                            app.config.audio_device = dev.clone();
                            app.spectrum.stop();
                            app.spectrum = visualizer::AudioSpectrum::start(dev);
                            let _ = app.config.save();
                            let label = app
                                .devices
                                .iter()
                                .find(|d| d.id == app.active_device_id)
                                .map(|d| format!("{} ({})", d.label, d.backend))
                                .unwrap_or_else(|| "default".to_string());
                            app.set_status(format!("Audio output: {label}"));
                            if was_playing {
                                if let Some(track) = cur_track {
                                    if let Err(e) =
                                        app.player.load_track(&track, true, resume_pos_ms)
                                    {
                                        app.set_error(format!("Failed to resume track: {e}"));
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            app.set_error(format!("Device switch failed: {e}"));
                        }
                    }
                }
            }
            Some(ev) = player_events.recv() => {
                app.handle_player_event(ev);
            }
            Some(msg) = msg_rx.recv() => {
                app.handle_app_message(msg);
            }
        }
    }

    Ok(())
}
