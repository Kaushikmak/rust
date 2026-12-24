use crate::{
    app::{App, Focus, SearchTab, View, format_ms},
    cover::CoverArt,
    lyrics::{LyricsState, active_lyric_index},
    player::RepeatMode,
};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Row, Table, TableState, Tabs, Wrap},
};

const GREEN: Color = Color::Rgb(29, 185, 84);
const AMBER: Color = Color::Rgb(245, 179, 66);
const BG_RGB: (u8, u8, u8) = (18, 18, 18);
const BG: Color = Color::Rgb(BG_RGB.0, BG_RGB.1, BG_RGB.2);
const SURFACE: Color = Color::Rgb(26, 26, 26);
const BORDER_DIM: Color = Color::Rgb(64, 64, 64);
const MUTED: Color = Color::Rgb(160, 160, 160);
const TEXT: Color = Color::Rgb(240, 240, 240);
const STATUS_TEXT: Color = Color::Rgb(215, 215, 215);

const CRAYON_PALETTE: [(u8, u8, u8); 6] = [
    (244, 178, 152), // peach
    (236, 156, 178), // blush
    (190, 166, 232), // lavender
    (148, 198, 235), // sky
    (148, 218, 184), // mint
    (238, 214, 146), // butter
];

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);

    let now_playing_height = if app.soloist_logged_in { 5 } else { 6 };
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(now_playing_height),
        ])
        .split(area);

    // Paint the dreamy pastel crayon aurora & equalizer across the entire app behind all panes.
    render_full_visualizer(frame.buffer_mut(), area, app, root[2].y);

    render_header(frame, app, root[0]);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(26), Constraint::Percentage(74)])
        .split(root[1]);

    render_sidebar(frame, app, body[0]);
    render_main(frame, app, body[1]);
    render_now_playing(frame, app, root[2]);

    if app.show_help {
        render_help_modal(frame, area);
    }
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let titles = [
        "1 Tracks",
        "2 Search",
        "3 Lyrics",
        "4 Queue",
        "5 Devices",
    ];
    let selected = match app.view {
        View::Tracks => 0,
        View::Search => 1,
        View::Lyrics => 2,
        View::Queue => 3,
        View::Devices => 4,
    };

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(22), Constraint::Min(30), Constraint::Length(24)])
        .split(area);

    let brand = Paragraph::new(Line::from(vec![
        Span::styled("● ", Style::default().fg(GREEN).add_modifier(Modifier::BOLD)),
        Span::styled("synthTUI", Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
    ]))
    .block(panel_block("Spotify Soloist", false));
    frame.render_widget(brand, chunks[0]);

    let tabs = Tabs::new(titles)
        .select(selected)
        .style(Style::default().fg(MUTED))
        .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
        .divider(" │ ")
        .block(panel_block("Views", false));
    frame.render_widget(tabs, chunks[1]);

    let user = Paragraph::new(Line::from(Span::styled(
        &app.user_name,
        Style::default().fg(TEXT),
    )))
    .alignment(Alignment::Right)
    .block(panel_block("Account", false));
    frame.render_widget(user, chunks[2]);
}

fn render_sidebar(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Sidebar;
    let (list_area, cover_slot) = match (app.cover_art.as_ref(), cover_box_dims(area.width, area.height)) {
        (Some(art), Some((art_w, art_h))) => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(5), Constraint::Length(art_h + 2)])
                .split(area);
            (chunks[0], Some((art, art_w, art_h, chunks[1])))
        }
        _ => (area, None),
    };

    let items: Vec<ListItem> = app
        .playlists
        .iter()
        .map(|p| {
            let line = Line::from(Span::styled(&p.name, Style::default().fg(TEXT)));
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items)
        .block(panel_block("Library", focused))
        .highlight_style(
            Style::default()
                .bg(SURFACE)
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut state = ListState::default();
    if !app.playlists.is_empty() {
        state.select(Some(app.sidebar_idx));
    }
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some((art, art_w, art_h, cover_area)) = cover_slot {
        let title = app
            .queue
            .current_track()
            .map(|t| t.album.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Cover");
        let url = app.cover_url.as_deref().unwrap_or("");
        render_cover_art(frame, app, url, art, title, art_w, art_h, cover_area);
    }
}

fn cover_box_dims(area_w: u16, area_h: u16) -> Option<(u16, u16)> {
    if area_h < 14 || area_w < 10 {
        return None;
    }
    let inner_h = ((area_w.saturating_sub(2)) / 2).clamp(4, 6).min(area_h / 3);
    let inner_w = (inner_h * 2).min(area_w.saturating_sub(2));
    if inner_w == 0 || inner_h == 0 {
        return None;
    }
    Some((inner_w, inner_h))
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars == 1 {
        "…".to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

fn render_cover_art(
    frame: &mut Frame,
    app: &App,
    url: &str,
    art: &CoverArt,
    title: &str,
    art_w: u16,
    art_h: u16,
    area: Rect,
) {
    let label = truncate_chars(title, area.width.saturating_sub(4) as usize);
    let block = panel_block(&label, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let draw_w = art_w.min(inner.width);
    let draw_h = art_h.min(inner.height);
    if draw_w == 0 || draw_h == 0 {
        return;
    }
    let ox = inner.x + (inner.width - draw_w) / 2;
    let oy = inner.y + (inner.height - draw_h) / 2;
    let target_w = draw_w as u32;
    let target_h = (draw_h as u32) * 2;
    app.with_cover_pixels(url, art, target_w, target_h, |pixels| {
        let buf = frame.buffer_mut();
        for dy in 0..draw_h {
            let top_py = (dy as u32) * 2;
            let bot_py = top_py + 1;
            for dx in 0..draw_w {
                let top_i = ((top_py * target_w + dx as u32) * 3) as usize;
                let bot_i = ((bot_py * target_w + dx as u32) * 3) as usize;
                let Some(top) = pixels.get(top_i..top_i + 3) else {
                    continue;
                };
                let Some(bot) = pixels.get(bot_i..bot_i + 3) else {
                    continue;
                };
                let cell = &mut buf[(ox + dx, oy + dy)];
                cell.set_char('▀');
                cell.set_fg(Color::Rgb(top[0], top[1], top[2]));
                cell.set_bg(Color::Rgb(bot[0], bot[1], bot[2]));
            }
        }
    });
}

fn render_main(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Main;
    match app.view {
        View::Tracks => render_tracks(frame, app, area, focused),
        View::Search => render_search(frame, app, area, focused),
        View::Lyrics => render_lyrics(frame, app, area, focused),
        View::Queue => render_queue(frame, app, area, focused),
        View::Devices => render_devices(frame, app, area, focused),
    }
}

fn render_tracks(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let current_id = app.queue.current_track().map(|t| t.id.as_str());
    let rows: Vec<Row> = app
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let is_current = current_id == Some(t.id.as_str());
            let num = if is_current {
                "♪".to_string()
            } else {
                (i + 1).to_string()
            };
            let title_style = if is_current {
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };
            Row::new(vec![
                num,
                t.title.clone(),
                t.artist.clone(),
                t.album.clone(),
                format_ms(t.duration_ms as u64),
            ])
            .style(title_style)
        })
        .collect();

    let header = Row::new(vec!["#", "Title", "Artist", "Album", "Time"]).style(
        Style::default()
            .fg(MUTED)
            .add_modifier(Modifier::BOLD),
    );

    let table = Table::new(
        rows,
        [
            Constraint::Length(4),
            Constraint::Percentage(34),
            Constraint::Percentage(26),
            Constraint::Percentage(26),
            Constraint::Length(6),
        ],
    )
    .header(header)
    .block(panel_block(&app.tracks_title, focused))
    .row_highlight_style(
        Style::default()
            .bg(SURFACE)
            .fg(GREEN)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▸ ");

    let mut state = TableState::default();
    if !app.tracks.is_empty() {
        state.select(Some(app.track_idx));
    }
    frame.render_stateful_widget(table, area, &mut state);
}

fn render_search(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(2), Constraint::Min(4)])
        .split(area);

    let input_title = if app.editing_search {
        "Search (typing — Enter to search, Esc to cancel)"
    } else {
        "Search (press / to type, t to switch tab)"
    };
    let cursor = if app.editing_search { "▌" } else { "" };
    let input = Paragraph::new(format!("{}{cursor}", app.search_input))
        .style(Style::default().fg(if app.editing_search { GREEN } else { TEXT }))
        .block(panel_block(input_title, app.editing_search || focused));
    frame.render_widget(input, chunks[0]);

    let tab_idx = match app.search_tab {
        SearchTab::Tracks => 0,
        SearchTab::Albums => 1,
        SearchTab::Artists => 2,
    };
    let tabs = Tabs::new([
        format!("Tracks ({})", app.search_results.tracks.len()),
        format!("Albums ({})", app.search_results.albums.len()),
        format!("Artists ({})", app.search_results.artists.len()),
    ])
    .select(tab_idx)
    .style(Style::default().fg(MUTED))
    .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
    .divider(" │ ");
    frame.render_widget(tabs, chunks[1]);

    let items: Vec<ListItem> = match app.search_tab {
        SearchTab::Tracks => app
            .search_results
            .tracks
            .iter()
            .map(|t| {
                ListItem::new(format!(
                    "{} — {}  [{}]",
                    t.title,
                    t.artist,
                    format_ms(t.duration_ms as u64)
                ))
            })
            .collect(),
        SearchTab::Albums => app
            .search_results
            .albums
            .iter()
            .map(|a| ListItem::new(format!("{} — {} ({})", a.name, a.artist, a.year)))
            .collect(),
        SearchTab::Artists => app
            .search_results
            .artists
            .iter()
            .map(|a| ListItem::new(format!("{}  ({} followers)", a.name, a.followers)))
            .collect(),
    };

    let list = List::new(items)
        .block(panel_block("Results", focused && !app.editing_search))
        .highlight_style(
            Style::default()
                .bg(SURFACE)
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    let mut state = ListState::default();
    let len = match app.search_tab {
        SearchTab::Tracks => app.search_results.tracks.len(),
        SearchTab::Albums => app.search_results.albums.len(),
        SearchTab::Artists => app.search_results.artists.len(),
    };
    if len > 0 {
        state.select(Some(app.search_idx));
    }
    frame.render_stateful_widget(list, chunks[2], &mut state);
}

fn render_lyrics(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let block = panel_block("Synced Lyrics (LRCLIB)", focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let pos_ms = app.live_position_ms();
    match &app.lyrics {
        LyricsState::Idle => {
            let p = Paragraph::new("Start playing a track to load synced lyrics.")
                .style(Style::default().fg(MUTED))
                .alignment(Alignment::Center);
            frame.render_widget(p, inner);
        }
        LyricsState::Loading(title) => {
            let p = Paragraph::new(format!("Loading lyrics for \"{title}\"..."))
                .style(Style::default().fg(MUTED))
                .alignment(Alignment::Center);
            frame.render_widget(p, inner);
        }
        LyricsState::Instrumental => {
            let p = Paragraph::new("♫ Instrumental Track ♫")
                .style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center);
            frame.render_widget(p, inner);
        }
        LyricsState::NotFound(msg) => {
            let p = Paragraph::new(msg.as_str())
                .style(Style::default().fg(MUTED))
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true });
            frame.render_widget(p, inner);
        }
        LyricsState::Plain(lines) => {
            let rendered: Vec<Line> = lines
                .iter()
                .skip(app.lyrics_scroll)
                .map(|l| Line::from(Span::styled(l, Style::default().fg(TEXT))))
                .collect();
            frame.render_widget(Paragraph::new(rendered).wrap(Wrap { trim: false }), inner);
        }
        LyricsState::Synced(lines) => {
            let active = active_lyric_index(lines, pos_ms);
            let height = inner.height as usize;
            let focus_line = active.unwrap_or(app.lyrics_scroll);
            let start = focus_line.saturating_sub(height / 2);

            let rendered: Vec<Line> = lines
                .iter()
                .enumerate()
                .skip(start)
                .take(height)
                .map(|(i, l)| {
                    let style = if active == Some(i) {
                        Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
                    } else if active.is_some_and(|a| i < a) {
                        Style::default().fg(MUTED)
                    } else {
                        Style::default().fg(TEXT)
                    };
                    Line::from(Span::styled(
                        if l.text.is_empty() { "···" } else { &l.text },
                        style,
                    ))
                })
                .collect();

            let p = Paragraph::new(rendered).alignment(Alignment::Center);
            frame.render_widget(p, inner);
        }
    }
}

fn render_queue(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let cur = app.queue.current_pos;
    let items: Vec<ListItem> = app
        .queue
        .ordered_tracks()
        .into_iter()
        .map(|(pos, t)| {
            let is_cur = cur == Some(pos);
            let prefix = if is_cur { "♪ " } else { "  " };
            let style = if is_cur {
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };
            ListItem::new(Line::from(Span::styled(
                format!(
                    "{prefix}{} — {}  [{}]",
                    t.title,
                    t.artist,
                    format_ms(t.duration_ms as u64)
                ),
                style,
            )))
        })
        .collect();

    let list = List::new(items)
        .block(panel_block("Queue (Enter to play, d to remove)", focused))
        .highlight_style(
            Style::default()
                .bg(SURFACE)
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    let mut state = ListState::default();
    if !app.queue.order.is_empty() {
        state.select(Some(app.track_idx.min(app.queue.order.len() - 1)));
    }
    frame.render_stateful_widget(list, area, &mut state);
}

fn render_devices(frame: &mut Frame, app: &App, area: Rect, focused: bool) {
    let items: Vec<ListItem> = app
        .devices
        .iter()
        .map(|d| {
            let active = d.id == app.active_device_id;
            let marker = if active { "● " } else { "○ " };
            let style = if active {
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };
            ListItem::new(Line::from(Span::styled(
                format!("{marker}{}  [{}]", d.label, d.backend),
                style,
            )))
        })
        .collect();

    let list = List::new(items)
        .block(panel_block(
            "Local PipeWire Output Devices (restarts Soloist)",
            focused,
        ))
        .highlight_style(
            Style::default()
                .bg(SURFACE)
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    let mut state = ListState::default();
    if !app.devices.is_empty() {
        state.select(Some(app.device_idx));
    }
    frame.render_stateful_widget(list, area, &mut state);
}

fn render_now_playing(frame: &mut Frame, app: &App, area: Rect) {
    let block = panel_block("Now Playing", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let (top_row, banner_row, gauge_row, status_row) = if app.soloist_logged_in {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(inner);
        (rows[0], None, rows[1], rows[2])
    } else {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .split(inner);
        (rows[0], Some(rows[1]), rows[2], rows[3])
    };

    let (title, artist) = match app.queue.current_track() {
        Some(t) => (t.title.as_str(), t.artist.as_str()),
        None => ("Nothing playing", "Select a track and press Enter"),
    };
    let play_icon = if app.is_loading_track {
        "◌"
    } else if app.is_playing {
        "▶"
    } else {
        "⏸"
    };
    let shuffle = if app.queue.shuffle { "SHF" } else { "shf" };
    let repeat = match app.queue.repeat {
        RepeatMode::Off => "rpt",
        RepeatMode::All => "RPT",
        RepeatMode::One => "RPT1",
    };

    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(20), Constraint::Length(42)])
        .split(top_row);

    let info = Paragraph::new(Line::from(vec![
        Span::styled(format!("{play_icon} "), Style::default().fg(GREEN).add_modifier(Modifier::BOLD)),
        Span::styled(title, Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
        Span::styled(format!("  —  {artist}"), Style::default().fg(MUTED)),
    ]));
    frame.render_widget(info, top[0]);

    let mut badge_spans = Vec::new();
    if !app.soloist_logged_in {
        badge_spans.push(Span::styled(
            "PAIR NEEDED  ",
            Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
        ));
    } else if let Some(q) = &app.audio_quality {
        badge_spans.push(Span::styled(
            format!("{}  ", q.replace('_', " ").to_uppercase()),
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        ));
    }
    badge_spans.push(Span::styled(
        format!("{shuffle} "),
        Style::default().fg(if app.queue.shuffle { GREEN } else { MUTED }),
    ));
    badge_spans.push(Span::styled(
        format!("{repeat}  "),
        Style::default().fg(if app.queue.repeat != RepeatMode::Off {
            GREEN
        } else {
            MUTED
        }),
    ));
    badge_spans.push(Span::styled(
        format!("VOL {:>3}%", app.volume),
        Style::default().fg(TEXT),
    ));

    let badges = Paragraph::new(Line::from(badge_spans)).alignment(Alignment::Right);
    frame.render_widget(badges, top[1]);

    if let Some(banner_area) = banner_row {
        let banner = Paragraph::new(Line::from(vec![
            Span::styled("⚠ Pair once: ", Style::default().fg(AMBER).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!(
                    "open Spotify app on same LAN → Connect → '{}'",
                    app.soloist_device_name
                ),
                Style::default().fg(AMBER),
            ),
        ]));
        frame.render_widget(banner, banner_area);
    }

    let pos = app.live_position_ms();
    render_progress_line(frame.buffer_mut(), gauge_row, pos, app.duration_ms);

    let status_color = if app.status_is_error {
        Color::LightRed
    } else {
        STATUS_TEXT
    };
    let status = Paragraph::new(Line::from(vec![
        Span::styled(&app.status, Style::default().fg(status_color)),
        Span::styled(
            "   │  Space:Play  n/p:Skip  s:Shuffle  r:Repeat  ?:Help  q:Quit",
            Style::default().fg(MUTED),
        ),
    ]));
    frame.render_widget(status, status_row);
}

fn render_full_visualizer(buf: &mut Buffer, area: Rect, app: &App, now_playing_top: u16) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let playing = app.is_playing && !app.is_loading_track;
    let pos_ms = app.live_position_ms();
    let t = pos_ms as f32 / 1000.0;
    let seed = app
        .queue
        .current_track()
        .map(|tr| track_seed(&tr.id, &tr.title))
        .unwrap_or(0);
    let heights = visualizer_heights(area.width as usize, pos_ms, seed, app.volume, playing);

    let bottom_y = area.y + area.height;
    let np_top = now_playing_top.clamp(area.y, bottom_y);
    let np_inner_top = np_top.saturating_add(1);
    let np_inner_bottom = bottom_y.saturating_sub(1);
    let np_inner_rows = np_inner_bottom.saturating_sub(np_inner_top).max(1) as f32;
    let full_rows = area.height as f32;
    let color_drift = if playing { t * 0.035 } else { 0.0 };
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    const COOL_MIST: (u8, u8, u8) = (176, 202, 234);

    for (dx, h) in heights.into_iter().enumerate() {
        let u = if area.width > 1 {
            dx as f32 / (area.width - 1) as f32
        } else {
            0.5
        };
        let base_crayon = sample_crayon(u + color_drift);
        let fill_full = (h * full_rows).clamp(0.0, full_rows);
        let fill_np = (h * np_inner_rows).clamp(0.0, np_inner_rows);

        for dy in 0..area.height {
            let y = area.y + dy;
            let v = if area.height > 1 {
                dy as f32 / (area.height - 1) as f32
            } else {
                1.0
            };
            // Subtle vertical warmth shift: cooler/airier near the top, richer near the bottom.
            let cool_mix = 0.22 * (1.0 - v);
            let crayon = lerp_rgb(base_crayon, COOL_MIST, cool_mix);
            let cell = &mut buf[(area.x + dx as u16, y)];

            if y < np_top {
                // Upper app canvas: whisper-soft aurora wash + faint rising equalizer glow (never touches char).
                let row_from_bottom = (np_top - 1 - y) as f32;
                let wave = 0.5 + 0.5 * (u * 5.0 - t * 0.45 + v * 3.5).sin();
                let alpha = upper_zone_alpha(fill_full, row_from_bottom, wave, playing);
                cell.set_bg(blend_rgb(BG_RGB, crayon, alpha));
            } else if y < np_inner_top || y >= np_inner_bottom {
                // Now Playing border rows: soft pastel bg only so border lines remain crisp.
                let border_alpha = if playing { 0.14 } else { 0.03 };
                cell.set_bg(blend_rgb(BG_RGB, crayon, border_alpha));
            } else {
                // Now Playing interior: richer cozy crayon equalizer with halo mist and fractional crests.
                let row_from_bottom = (np_inner_bottom - 1 - y) as f32;
                if !playing {
                    if row_from_bottom < 0.5 {
                        cell.set_char('▁');
                        cell.set_fg(blend_rgb(BG_RGB, crayon, 0.20));
                        cell.set_bg(blend_rgb(BG_RGB, crayon, 0.05));
                    } else {
                        cell.set_bg(blend_rgb(BG_RGB, crayon, 0.03));
                    }
                } else if fill_np >= row_from_bottom + 1.0 {
                    let is_top = fill_np < row_from_bottom + 1.35;
                    cell.set_bg(blend_rgb(BG_RGB, crayon, if is_top { 0.36 } else { 0.24 }));
                } else if fill_np > row_from_bottom {
                    let frac = fill_np - row_from_bottom;
                    let idx = ((frac * BLOCKS.len() as f32).floor() as usize).min(BLOCKS.len() - 1);
                    cell.set_char(BLOCKS[idx]);
                    cell.set_fg(blend_rgb(BG_RGB, crayon, 0.42));
                    cell.set_bg(blend_rgb(BG_RGB, crayon, 0.12));
                } else if row_from_bottom < fill_np + 0.85 {
                    // Soft halo mist row just above each bar crest.
                    cell.set_bg(blend_rgb(BG_RGB, crayon, 0.14));
                } else {
                    cell.set_bg(blend_rgb(BG_RGB, crayon, 0.07));
                }
            }
        }
    }
}

fn upper_zone_alpha(fill_full: f32, row_from_bottom: f32, ambient_wave: f32, playing: bool) -> f32 {
    if !playing {
        return 0.03;
    }
    let ambient = 0.04 + 0.045 * ambient_wave.clamp(0.0, 1.0);
    let glow = if fill_full >= row_from_bottom {
        let closeness = (1.0 - (fill_full - row_from_bottom) / (fill_full + 1.0)).clamp(0.0, 1.0);
        0.035 + 0.04 * closeness
    } else if row_from_bottom < fill_full + 2.0 {
        // Soft crest mist fading upward
        let fade = 1.0 - (row_from_bottom - fill_full) / 2.0;
        0.055 * fade.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (ambient + glow).clamp(0.0, 0.16)
}

fn render_progress_line(buf: &mut Buffer, area: Rect, pos_ms: u64, duration_ms: u64) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let dur = duration_ms.max(1);
    let ratio = (pos_ms as f64 / dur as f64).clamp(0.0, 1.0);
    let filled = (ratio * area.width as f64).round() as u16;
    let label = format!(" {} / {} ", format_ms(pos_ms), format_ms(duration_ms));
    let label_len = label.chars().count() as u16;
    let label_start = area.width.saturating_sub(label_len) / 2;

    // Only touch char/fg/modifier so the visualizer's painted cell bg stays visible.
    for dx in 0..area.width {
        let cell = &mut buf[(area.x + dx, area.y)];
        if dx < filled {
            cell.set_char('━');
            cell.set_fg(GREEN);
        } else {
            cell.set_char('─');
            cell.set_fg(MUTED);
        }
    }
    for (i, ch) in label.chars().enumerate() {
        let dx = label_start + i as u16;
        if dx < area.width {
            let cell = &mut buf[(area.x + dx, area.y)];
            cell.set_char(ch);
            cell.set_fg(TEXT);
            cell.modifier.insert(Modifier::BOLD);
        }
    }
}

fn lerp_rgb(c0: (u8, u8, u8), c1: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let a = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * a).round() as u8 };
    (lerp(c0.0, c1.0), lerp(c0.1, c1.1), lerp(c0.2, c1.2))
}

fn blend_rgb(base: (u8, u8, u8), tint: (u8, u8, u8), alpha: f32) -> Color {
    let (r, g, b) = lerp_rgb(base, tint, alpha);
    Color::Rgb(r, g, b)
}

fn sample_crayon(t: f32) -> (u8, u8, u8) {
    let len = CRAYON_PALETTE.len();
    let wrapped = t.rem_euclid(1.0) * len as f32;
    let i0 = wrapped.floor() as usize % len;
    let i1 = (i0 + 1) % len;
    let frac = wrapped - wrapped.floor();
    lerp_rgb(CRAYON_PALETTE[i0], CRAYON_PALETTE[i1], frac)
}

fn track_seed(id: &str, title: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in id.bytes().chain(std::iter::once(b':')).chain(title.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

// ponytail: playback-synced harmonic visualizer; swap in a PipeWire monitor FFT later for live audio-reactive bars.
fn visualizer_heights(
    cols: usize,
    position_ms: u64,
    seed: u64,
    volume: u8,
    playing: bool,
) -> Vec<f32> {
    if cols == 0 {
        return Vec::new();
    }
    if !playing {
        return vec![0.045; cols];
    }
    let vol_scale = 0.45 + 0.55 * (volume.min(100) as f32 / 100.0);
    let t = position_ms as f32 / 1000.0;
    let s1 = ((seed & 0xFF) as f32) * 0.031;
    let s2 = (((seed >> 8) & 0xFF) as f32) * 0.047;
    let s3 = (((seed >> 16) & 0xFF) as f32) * 0.019;

    let raw: Vec<f32> = (0..cols)
        .map(|i| {
            let x = if cols > 1 {
                i as f32 / (cols - 1) as f32
            } else {
                0.5
            };
            // Multi-lobe bass/mid/treble spectrum envelope for a musical silhouette.
            let bass = 0.28 * (-((x - 0.18) / 0.18).powi(2)).exp();
            let mid = 0.36 * (-((x - 0.50) / 0.24).powi(2)).exp();
            let treble = 0.26 * (-((x - 0.82) / 0.18).powi(2)).exp();
            let env = (0.52 + 0.48 * (bass + mid + treble) / 0.40).clamp(0.52, 1.0);
            let w1 = (x * 9.0 + t * 2.8 + s1).sin() * 0.5 + 0.5;
            let w2 = (x * 19.0 - t * 4.1 + s2).sin() * 0.5 + 0.5;
            let w3 = (x * 5.5 + t * 1.6 + s3).cos() * 0.5 + 0.5;
            let beat = (t * 2.0 + s1).sin().abs().powf(1.5);
            let val = 0.16 + (0.44 * w1 + 0.26 * w2 + 0.18 * w3) * (0.64 + 0.36 * beat);
            (val * env * vol_scale).clamp(0.0, 1.0)
        })
        .collect();

    smooth_heights(&raw)
}

fn smooth_heights(raw: &[f32]) -> Vec<f32> {
    let n = raw.len();
    if n < 2 {
        return raw.to_vec();
    }
    (0..n)
        .map(|i| {
            let val = if i == 0 {
                0.75 * raw[0] + 0.25 * raw[1]
            } else if i == n - 1 {
                0.25 * raw[n - 2] + 0.75 * raw[n - 1]
            } else {
                0.25 * raw[i - 1] + 0.5 * raw[i] + 0.25 * raw[i + 1]
            };
            val.clamp(0.0, 1.0)
        })
        .collect()
}

fn render_help_modal(frame: &mut Frame, area: Rect) {
    let w = 58.min(area.width.saturating_sub(4));
    let h = 18.min(area.height.saturating_sub(4));
    let rect = Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    );
    frame.render_widget(Clear, rect);

    let text = vec![
        Line::from(Span::styled("Navigation", Style::default().fg(GREEN).add_modifier(Modifier::BOLD))),
        Line::from("  h / l / Tab        Switch sidebar / main pane"),
        Line::from("  j / k / ↑ / ↓      Move selection"),
        Line::from("  Enter              Open playlist / play track / pick device"),
        Line::from("  1..5               Tracks / Search / Lyrics / Queue / Devices"),
        Line::from("  /                  Search (press t to switch tab)"),
        Line::from(""),
        Line::from(Span::styled("Playback", Style::default().fg(GREEN).add_modifier(Modifier::BOLD))),
        Line::from("  Space              Play / Pause"),
        Line::from("  n / p              Next / Previous track"),
        Line::from("  [ / ]              Seek -5s / +5s"),
        Line::from("  - / +              Volume -5% / +5%"),
        Line::from("  s / r              Toggle Shuffle / Cycle Repeat"),
        Line::from("  a / d              Queue track / Remove from queue"),
        Line::from("  L                  Save track to Liked Songs"),
        Line::from("  ? / Esc / q        Close help / Quit"),
    ];
    let p = Paragraph::new(text)
        .block(panel_block("synthTUI Keybindings", true).style(Style::default().bg(SURFACE)))
        .style(Style::default().fg(TEXT).bg(SURFACE));
    frame.render_widget(p, rect);
}

fn panel_block<'a>(title: &'a str, focused: bool) -> Block<'a> {
    Block::default()
        .title(format!(" {title} "))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused { GREEN } else { BORDER_DIM }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visualizer_heights_bounds_paused_and_variation() {
        let paused = visualizer_heights(48, 12_345, 42, 80, false);
        assert_eq!(paused.len(), 48);
        assert!(paused.iter().all(|&h| (0.0..=0.06).contains(&h)));

        let playing = visualizer_heights(48, 12_345, 42, 80, true);
        assert_eq!(playing.len(), 48);
        assert!(playing.iter().all(|&h| (0.0..=1.0).contains(&h)));
        let min = playing.iter().copied().fold(f32::INFINITY, f32::min);
        let max = playing.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(max - min > 0.12, "expected bar variation, got {min}..{max}");
    }

    #[test]
    fn visualizer_smoothing_and_upper_alpha_ceiling() {
        let spiky = [0.0, 1.0, 0.0, 1.0, 0.0];
        let smoothed = smooth_heights(&spiky);
        assert_eq!(smoothed.len(), spiky.len());
        let max_delta = smoothed.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0_f32, f32::max);
        assert!(max_delta < 0.6, "expected smoothing to dampen spikes, got {max_delta}");

        for playing in [false, true] {
            for fill in [0.0, 3.0, 12.0, 24.0] {
                for row in [0.0, 2.0, 5.0, 13.0, 25.0] {
                    let a = upper_zone_alpha(fill, row, 1.0, playing);
                    assert!(
                        (0.0..=0.20).contains(&a),
                        "upper alpha {a} exceeded ceiling for playing={playing}, fill={fill}, row={row}"
                    );
                }
            }
        }
        assert_eq!(sample_crayon(0.0), sample_crayon(1.0));
    }

    #[test]
    fn cover_box_dims_square_and_bounded() {
        assert_eq!(cover_box_dims(9, 24), None);
        assert_eq!(cover_box_dims(24, 13), None);
        for (w, h) in [(10, 14), (14, 16), (20, 20), (30, 18), (40, 40)] {
            let (cw, ch) = cover_box_dims(w, h).expect("expected valid cover dims");
            assert_eq!(cw, ch * 2, "expected 2:1 cell aspect for ({w}, {h})");
            assert!(ch <= 6, "compact cover height {ch} exceeded 6 for ({w}, {h})");
            assert!(cw <= w - 2, "width {cw} exceeded inner width {}", w - 2);
            assert!(ch + 2 <= h - 5, "cover height {} left too few library rows for {h}", ch + 2);
        }
    }
}
