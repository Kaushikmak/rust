mod app;
mod audio;
mod auth;
mod config;
mod lyrics;
mod player;
mod spotify;
mod ui;

use anyhow::{Context, Result};
use app::{App, AppMessage};
use auth::{StoredToken, connect_librespot, login_web_api, refresh_web_token};
use config::Config;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use player::PlayerEngine;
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
    let diag_mode = std::env::args().any(|a| a == "--diag");
    init_logger(diag_mode);
    let mut config = Config::load();

    if config.client_id.trim().is_empty() {
        prompt_for_client_id(&mut config)?;
    }

    let web_token = resolve_web_token(&config, force_login).await?;
    let spotify = SpotifyClient::new(config.client_id.clone(), web_token);

    let session = match connect_librespot(false).await {
        Ok(s) if !force_login => s,
        _ => connect_librespot(true).await?,
    };

    if diag_mode {
        return run_diag(&spotify, session, &config).await;
    }

    let (player, mut player_events) =
        PlayerEngine::new(session, config.volume, config.audio_device.clone())?;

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

    // Always restore terminal state cleanly.
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    result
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
            if !tok.is_expired() {
                return Ok(tok);
            }
            if let Some(refresh) = tok.refresh_token.as_deref() {
                if let Ok(new_tok) = refresh_web_token(&config.client_id, refresh).await {
                    return Ok(new_tok);
                }
            }
        }
    }
    login_web_api(config).await
}

async fn run_diag(
    spotify: &SpotifyClient,
    session: librespot_core::session::Session,
    config: &Config,
) -> Result<()> {
    eprintln!("=== diag: username = {} ===", session.username());
    let tracks = spotify.liked_tracks().await?;
    let Some(first) = tracks.first() else {
        eprintln!("No liked tracks found");
        return Ok(());
    };
    eprintln!("=== diag: testing track: {} — {} ({}) ===", first.title, first.artist, first.uri);
    let (player, mut events) = PlayerEngine::new(session, config.volume, config.audio_device.clone())?;
    player.load_track(first, true, 0)?;

    let deadline = tokio::time::sleep(Duration::from_secs(12));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            Some(ev) = events.recv() => {
                eprintln!("EVENT: {ev:?}");
                if matches!(ev, librespot_playback::player::PlayerEvent::Unavailable { .. }) {
                    break;
                }
                if matches!(ev, librespot_playback::player::PlayerEvent::Playing { .. }) {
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
    player_events: &mut librespot_playback::player::PlayerEventChannel,
    msg_rx: &mut mpsc::UnboundedReceiver<AppMessage>,
) -> Result<()> {
    let mut tick = tokio::time::interval(Duration::from_millis(120));

    while !app.should_quit {
        terminal.draw(|f| ui::render(f, app))?;

        tokio::select! {
            _ = tick.tick() => {
                while event::poll(Duration::from_millis(0))? {
                    if let Event::Key(key) = event::read()? {
                        app.handle_key(key);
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
