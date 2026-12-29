use crate::{
    app::{App, Focus, SearchTab, View, format_ms},
    lyrics::{LyricsState, active_lyric_index},
    palette::Palette,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RootLayout {
    header: Rect,
    sidebar: Option<Rect>,
    main: Option<Rect>,
    now_playing: Rect,
}

fn compute_layout(area: Rect, soloist_logged_in: bool, focus: Focus) -> RootLayout {
    let wanted_np = if soloist_logged_in { 5 } else { 6 };
    let header_h = if area.height < 14 { 2 } else { 3 }.min(area.height);
    let remaining = area.height.saturating_sub(header_h);
    let body_min = if remaining >= 3 { 3 } else { 0 };
    let np_h = wanted_np.min(remaining.saturating_sub(body_min));

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_h),
            Constraint::Min(body_min),
            Constraint::Length(np_h),
        ])
        .split(area);

    let (sidebar, main) = if area.width < 72 {
        match focus {
            Focus::Sidebar => (Some(root[1]), None),
            Focus::Main => (None, Some(root[1])),
        }
    } else {
        let sidebar_w = ((area.width as u32 * 24) / 100).clamp(20, 32) as u16;
        let body = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(sidebar_w), Constraint::Min(10)])
            .split(root[1]);
        (Some(body[0]), Some(body[1]))
    };

    RootLayout {
        header: root[0],
        sidebar,
        main,
        now_playing: root[2],
    }
}

fn header_titles(width: u16) -> ([&'static str; 5], &'static str) {
    if width >= 58 {
        (
            ["1 Tracks", "2 Search", "3 Lyrics", "4 Queue", "5 Devices"],
            " │ ",
        )
    } else if width >= 34 {
        (["1 Trk", "2 Srch", "3 Lyr", "4 Que", "5 Dev"], " │ ")
    } else {
        (["1", "2", "3", "4", "5"], "│")
    }
}

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(Block::default().style(Style::default().bg(BG)), area);

    let layout = compute_layout(area, app.soloist_logged_in, app.focus);

    // Paint the dreamy pastel crayon aurora & equalizer across the entire app behind all panes.
    render_full_visualizer(frame.buffer_mut(), area, app, layout.now_playing.y);

    render_header_into(frame, app.view, layout.header);

    if let Some(sidebar_area) = layout.sidebar {
        render_sidebar(frame, app, sidebar_area);
    }
    if let Some(main_area) = layout.main {
        render_main(frame, app, main_area);
    }
    render_now_playing(frame, app, layout.now_playing);

    if app.show_help {
        render_help_modal(frame, area);
    }
}

fn render_header_into(frame: &mut Frame, view: View, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let (titles, divider) = header_titles(area.width);
    let selected = match view {
        View::Tracks => 0,
        View::Search => 1,
        View::Lyrics => 2,
        View::Queue => 3,
        View::Devices => 4,
    };

    let mut tabs = Tabs::new(titles)
        .select(selected)
        .style(Style::default().fg(MUTED))
        .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
        .divider(divider);
    if area.height >= 3 {
        tabs = tabs.block(panel_block("Views", false));
    }
    frame.render_widget(tabs, area);
}

fn render_sidebar(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Sidebar;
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
    frame.render_stateful_widget(list, area, &mut state);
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
    let current_id = app.displayed_track().map(|t| t.id.as_str());
    let wide = area.width >= 82;
    let medium = !wide && area.width >= 52;
    let filtered_indices = app.filtered_track_indices();

    let rows: Vec<Row> = filtered_indices
        .iter()
        .map(|&i| {
            let t = &app.tracks[i];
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
            let dur = format_ms(t.duration_ms as u64);
            let cells = if wide {
                vec![num, t.title.clone(), t.artist.clone(), t.album.clone(), dur]
            } else if medium {
                vec![num, t.title.clone(), t.artist.clone(), dur]
            } else {
                vec![t.title.clone(), dur]
            };
            Row::new(cells).style(title_style)
        })
        .collect();

    let header_style = Style::default().fg(MUTED).add_modifier(Modifier::BOLD);
    let (header, widths): (Row, Vec<Constraint>) = if wide {
        (
            Row::new(vec!["#", "Title", "Artist", "Album", "Time"]).style(header_style),
            vec![
                Constraint::Length(4),
                Constraint::Percentage(34),
                Constraint::Percentage(26),
                Constraint::Percentage(26),
                Constraint::Length(6),
            ],
        )
    } else if medium {
        (
            Row::new(vec!["#", "Title", "Artist", "Time"]).style(header_style),
            vec![
                Constraint::Length(4),
                Constraint::Percentage(52),
                Constraint::Percentage(34),
                Constraint::Length(6),
            ],
        )
    } else {
        (
            Row::new(vec!["Title", "Time"]).style(header_style),
            vec![Constraint::Min(10), Constraint::Length(6)],
        )
    };

    let title = if app.editing_filter {
        format!("{} [filter: {}▌]", app.tracks_title, app.tracks_filter)
    } else if !app.tracks_filter.is_empty() {
        format!("{} [filter: {}]", app.tracks_title, app.tracks_filter)
    } else {
        app.tracks_title.clone()
    };

    let table = Table::new(rows, widths)
        .header(header)
        .block(panel_block(&title, focused))
        .row_highlight_style(
            Style::default()
                .bg(SURFACE)
                .fg(GREEN)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut state = TableState::default();
    if !filtered_indices.is_empty() {
        state.select(Some(app.track_idx.min(filtered_indices.len() - 1)));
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
            .map(|a| ListItem::new(a.name.clone()))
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
    let title = match &app.lyrics {
        LyricsState::Synced(_) => "Synced Lyrics",
        LyricsState::Plain(_) => "Lyrics (unsynced · j/k scroll)",
        _ => "Lyrics",
    };
    let block = panel_block(title, focused);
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
            let height = inner.height as usize;
            let width = inner.width.max(1) as usize;
            let spacer = if height >= 14 { 1usize } else { 0usize };
            // Estimate position gently when user hasn't manually scrolled, so plain lyrics
            // progress along with playback instead of sitting frozen on line 0.
            let focus = if app.lyrics_scroll > 0 {
                app.lyrics_scroll.min(lines.len().saturating_sub(1))
            } else if app.duration_ms > 0 && !lines.is_empty() {
                let frac = (pos_ms as f64 / app.duration_ms as f64).clamp(0.0, 0.999);
                (frac * lines.len() as f64).floor() as usize
            } else {
                0
            };
            let visible = (height / (1 + spacer)).max(1);
            let start = focus.saturating_sub(visible / 2);

            let mut rendered: Vec<Line> = Vec::with_capacity(height);
            let mut used = 0usize;
            for (i, l) in lines.iter().enumerate().skip(start) {
                let cost = (if i > start { spacer } else { 0 })
                    + Line::from(l.as_str()).width().max(1).div_ceil(width);
                if used + cost > height && !rendered.is_empty() {
                    break;
                }
                if i > start && spacer == 1 {
                    rendered.push(Line::from(""));
                }
                let style = if i == focus {
                    Style::default().fg(TEXT).add_modifier(Modifier::BOLD)
                } else if i < focus {
                    Style::default().fg(MUTED)
                } else {
                    Style::default().fg(TEXT)
                };
                rendered.push(Line::from(Span::styled(l, style)));
                used += cost;
            }
            frame.render_widget(
                Paragraph::new(rendered)
                    .alignment(Alignment::Center)
                    .wrap(Wrap { trim: false }),
                inner,
            );
        }
        LyricsState::Synced(lines) => {
            let active = active_lyric_index(lines, pos_ms);
            let height = inner.height as usize;
            let width = inner.width.max(1) as usize;
            let focus_line = active.unwrap_or(app.lyrics_scroll);
            let spacer = if height >= 14 { 1usize } else { 0usize };

            // Expand outward from `focus_line` counting wrapped row heights so the full
            // pane fills cleanly without cutting off upcoming/bottom lines.
            let row_cost = |i: usize| -> usize {
                let raw = if lines[i].text.is_empty() {
                    Line::from("···").width()
                } else {
                    Line::from(lines[i].text.as_str()).width()
                };
                let extra = if active == Some(i) { 10 } else { 0 };
                (raw + extra).div_ceil(width).max(1)
            };

            let mut start = focus_line.min(lines.len().saturating_sub(1));
            let mut end = start + 1;
            let mut used = row_cost(start);
            let mut grow_down = true;
            loop {
                let mut grew = false;
                if grow_down && end < lines.len() {
                    let cost = spacer + row_cost(end);
                    if used + cost <= height {
                        used += cost;
                        end += 1;
                        grew = true;
                    }
                } else if !grow_down && start > 0 {
                    let cost = spacer + row_cost(start - 1);
                    if used + cost <= height {
                        start -= 1;
                        used += cost;
                        grew = true;
                    }
                }
                grow_down = !grow_down;
                if !grew {
                    // Try the opposite side once before stopping.
                    let opp_grew = if grow_down && end < lines.len() {
                        let cost = spacer + row_cost(end);
                        if used + cost <= height {
                            used += cost;
                            end += 1;
                            true
                        } else {
                            false
                        }
                    } else if !grow_down && start > 0 {
                        let cost = spacer + row_cost(start - 1);
                        if used + cost <= height {
                            start -= 1;
                            used += cost;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if !opp_grew {
                        break;
                    }
                }
            }

            let mut rendered: Vec<Line> = Vec::with_capacity(height);
            for (i, l) in lines.iter().enumerate().take(end).skip(start) {
                if i > start && spacer == 1 {
                    rendered.push(Line::from(""));
                }
                let text = if l.text.is_empty() { "···" } else { &l.text };
                if active == Some(i) {
                    let display = if text.is_ascii() {
                        text.to_uppercase()
                    } else {
                        text.to_string()
                    };
                    rendered.push(Line::from(Span::styled(
                        format!("  ▸  {display}  ◂  "),
                        Style::default()
                            .fg(GREEN)
                            .bg(SURFACE)
                            .add_modifier(Modifier::BOLD),
                    )));
                } else {
                    let style = if active.is_some_and(|a| i < a) {
                        Style::default().fg(MUTED)
                    } else {
                        Style::default().fg(TEXT)
                    };
                    rendered.push(Line::from(Span::styled(text, style)));
                }
            }

            let p = Paragraph::new(rendered)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true });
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
    let mut items: Vec<ListItem> = app
        .connect_devices
        .iter()
        .map(|d| {
            let marker = if d.is_active { "● " } else { "○ " };
            let style = if d.is_active {
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT)
            };
            ListItem::new(Line::from(Span::styled(
                format!("{marker}{}  [Connect · {}]", d.name, d.device_type),
                style,
            )))
        })
        .collect();

    items.extend(app.devices.iter().map(|d| {
        let active = d.id == app.active_device_id;
        let marker = if active { "● " } else { "○ " };
        let style = if active {
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT)
        };
        ListItem::new(Line::from(Span::styled(
            format!("{marker}{}  [Local · {}]", d.label, d.backend),
            style,
        )))
    }));

    let list = List::new(items)
        .block(panel_block(
            "Devices (Spotify Connect & Local PipeWire Output)",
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
    if app.total_device_rows() > 0 {
        state.select(Some(app.device_idx.min(app.total_device_rows() - 1)));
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

    let (title, artist) = match app.displayed_track() {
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

    let info_spans = if inner.width >= 50 {
        vec![
            Span::styled(
                format!("{play_icon} "),
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(title, Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
            Span::styled(format!("  —  {artist}"), Style::default().fg(MUTED)),
        ]
    } else {
        vec![
            Span::styled(
                format!("{play_icon} "),
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(title, Style::default().fg(TEXT).add_modifier(Modifier::BOLD)),
        ]
    };

    let (badge_w, show_status_badges, show_quality) = if inner.width >= 74 {
        (42.min(inner.width / 2), true, true)
    } else if inner.width >= 50 {
        (20, true, false)
    } else if inner.width >= 34 {
        (9, false, false)
    } else {
        (0, false, false)
    };

    if badge_w > 0 {
        let top = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(10), Constraint::Length(badge_w)])
            .split(top_row);
        frame.render_widget(Paragraph::new(Line::from(info_spans)), top[0]);

        let mut badge_spans = Vec::new();
        if show_quality {
            if let Some(dev_name) = app.active_device_label() {
                badge_spans.push(Span::styled(
                    format!("ON {dev_name}  "),
                    Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
                ));
            } else if !app.soloist_logged_in {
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
        }
        if show_status_badges {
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
        }
        let vol_locked = app
            .active_connect_device
            .as_ref()
            .is_some_and(|d| d.name != app.soloist_device_name && !d.supports_volume);
        let vol_label = if vol_locked {
            "VOL ---".to_string()
        } else {
            format!("VOL {:>3}%", app.volume)
        };
        badge_spans.push(Span::styled(
            vol_label,
            Style::default().fg(if vol_locked { MUTED } else { TEXT }),
        ));

        let badges = Paragraph::new(Line::from(badge_spans)).alignment(Alignment::Right);
        frame.render_widget(badges, top[1]);
    } else {
        frame.render_widget(Paragraph::new(Line::from(info_spans)), top_row);
    }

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
    let mut status_spans = vec![Span::styled(&app.status, Style::default().fg(status_color))];
    if inner.width >= 100 {
        status_spans.push(Span::styled(
            "   │  Space:Play  n/p:Skip  s:Shuffle  r:Repeat  ?:Help  q:Quit",
            Style::default().fg(MUTED),
        ));
    } else if inner.width >= 66 {
        status_spans.push(Span::styled(
            "  │ Space n/p ? q",
            Style::default().fg(MUTED),
        ));
    }
    let status = Paragraph::new(Line::from(status_spans));
    frame.render_widget(status, status_row);
}

fn render_full_visualizer(buf: &mut Buffer, area: Rect, app: &App, now_playing_top: u16) {
    if area.width == 0 || area.height == 0 || app.visualizer_theme == crate::palette::VisualizerTheme::Off {
        return;
    }
    // Local playback uses strictly real PipeWire FFT audio (flat when silent).
    // Remote playback on another device has no local PCM stream, so show a calm ambient pulse.
    let live_bands = app.spectrum.live_bands();
    let remote_playing = app.is_remote_active() && app.is_playing;
    let has_audio = live_bands.is_some() || remote_playing;
    let pos_ms = app.live_position_ms();
    let t = pos_ms as f32 / 1000.0;
    let heights = match live_bands {
        Some(bands) => interpolate_spectrum_bands(&bands, area.width as usize),
        None if remote_playing => remote_ambient_wave(area.width as usize, t),
        None => vec![0.0; area.width as usize],
    };
    let palette = app.active_palette();

    let bottom_y = area.y + area.height;
    let np_top = now_playing_top.clamp(area.y, bottom_y);
    let np_inner_top = np_top.saturating_add(1);
    let np_inner_bottom = bottom_y.saturating_sub(1);
    let np_inner_rows = np_inner_bottom.saturating_sub(np_inner_top).max(1) as f32;
    let full_rows = area.height as f32;
    let color_drift = if has_audio { t * 0.03 } else { 0.0 };
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    const COOL_MIST: (u8, u8, u8) = (176, 202, 234);

    for (dx, h) in heights.into_iter().enumerate() {
        let u = if area.width > 1 {
            dx as f32 / (area.width - 1) as f32
        } else {
            0.5
        };
        let base_crayon = sample_crayon(u + color_drift, &palette);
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
                // Upper app canvas: whisper-soft aurora wash + faint rising FFT glow (never touches char).
                let row_from_bottom = (np_top - 1 - y) as f32;
                let wave = 0.5 + 0.5 * (u * 5.0 - t * 0.35 + v * 3.5).sin();
                let alpha = upper_zone_alpha(fill_full, row_from_bottom, wave, has_audio);
                cell.set_bg(blend_rgb(BG_RGB, crayon, alpha));
            } else if y < np_inner_top || y >= np_inner_bottom {
                // Now Playing border rows: soft pastel bg only so border lines remain crisp.
                let border_alpha = if has_audio { 0.14 } else { 0.03 };
                cell.set_bg(blend_rgb(BG_RGB, crayon, border_alpha));
            } else {
                // Now Playing interior: richer cozy FFT equalizer with halo mist and fractional crests.
                let row_from_bottom = (np_inner_bottom - 1 - y) as f32;
                if !has_audio {
                    if row_from_bottom < 0.5 {
                        cell.set_char('▁');
                        cell.set_fg(blend_rgb(BG_RGB, crayon, 0.16));
                        cell.set_bg(blend_rgb(BG_RGB, crayon, 0.04));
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

fn sample_crayon(t: f32, palette: &Palette) -> (u8, u8, u8) {
    let len = palette.len();
    let wrapped = t.rem_euclid(1.0) * len as f32;
    let i0 = wrapped.floor() as usize % len;
    let i1 = (i0 + 1) % len;
    let frac = wrapped - wrapped.floor();
    lerp_rgb(palette[i0], palette[i1], frac)
}

/// Calm breathing wave used ONLY when music is playing on a remote Spotify Connect
/// device (where this PC has no local PipeWire PCM stream to analyze via FFT).
fn remote_ambient_wave(cols: usize, t: f32) -> Vec<f32> {
    if cols == 0 {
        return Vec::new();
    }
    let raw: Vec<f32> = (0..cols)
        .map(|i| {
            let x = if cols > 1 {
                i as f32 / (cols - 1) as f32
            } else {
                0.5
            };
            let arch = (x * std::f32::consts::PI).sin().powf(0.7);
            let swell = 0.5 + 0.5 * (x * 4.5 - t * 1.4).sin();
            let ripple = 0.5 + 0.5 * (x * 9.0 + t * 0.9).cos();
            ((0.12 + 0.42 * swell * 0.7 + 0.16 * ripple) * (0.45 + 0.55 * arch)).clamp(0.0, 0.75)
        })
        .collect();
    smooth_heights(&raw)
}

fn interpolate_spectrum_bands(bands: &[f32], cols: usize) -> Vec<f32> {
    if cols == 0 || bands.is_empty() {
        return Vec::new();
    }
    let last = (bands.len() - 1) as f32;
    let raw: Vec<f32> = (0..cols)
        .map(|i| {
            let pos = if cols > 1 {
                i as f32 / (cols - 1) as f32 * last
            } else {
                0.0
            };
            let lo = (pos.floor() as usize).min(bands.len() - 1);
            let hi = (lo + 1).min(bands.len() - 1);
            let frac = pos - lo as f32;
            (bands[lo] + (bands[hi] - bands[lo]) * frac).clamp(0.0, 1.0)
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
    let w = 62.min(area.width.saturating_sub(4));
    let h = 18.min(area.height.saturating_sub(6).max(1));
    if w == 0 || h == 0 {
        return;
    }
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
        Line::from(Span::styled("Playback", Style::default().fg(GREEN).add_modifier(Modifier::BOLD))),
        Line::from("  Space              Play / Pause"),
        Line::from("  n / p              Next / Previous track"),
        Line::from("  [ / ]              Seek -5s / +5s"),
        Line::from("  Ctrl+← / Ctrl+→    Prev / Next visualizer theme"),
        Line::from("  - / +              Volume -5% / +5%"),
        Line::from("  s / r              Toggle Shuffle / Cycle Repeat"),
        Line::from("  a / d              Queue track / Remove from queue"),
        Line::from("  L                  Save track to Liked Songs"),
        Line::from("  ? / Esc / q        Close help / Quit"),
    ];
    let p = Paragraph::new(text)
        .block(panel_block("Keybindings", true).style(Style::default().bg(SURFACE)))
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
    fn interpolated_spectrum_bounds_and_silence() {
        let silent = [0.0; 32];
        let out_silent = interpolate_spectrum_bands(&silent, 48);
        assert_eq!(out_silent.len(), 48);
        assert!(out_silent.iter().all(|&h| h == 0.0));

        let mut active = [0.0; 32];
        active[4] = 1.0;
        active[20] = 0.7;
        let out_active = interpolate_spectrum_bands(&active, 64);
        assert_eq!(out_active.len(), 64);
        assert!(out_active.iter().all(|&h| (0.0..=1.0).contains(&h)));
        let max = out_active.iter().copied().fold(0.0f32, f32::max);
        assert!(max > 0.5, "expected interpolated peak from FFT band, got {max}");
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
        assert_eq!(
            sample_crayon(0.0, &crate::palette::AURORA_PALETTE),
            sample_crayon(1.0, &crate::palette::AURORA_PALETTE)
        );
    }

    #[test]
    fn responsive_layout_and_clean_header() {
        use ratatui::{Terminal, backend::TestBackend};

        assert_eq!(header_titles(80).0[0], "1 Tracks");
        assert_eq!(header_titles(48).0[0], "1 Trk");
        assert_eq!(header_titles(28).0[0], "1");

        for (w, h) in [(36, 12), (64, 24), (96, 28), (180, 45)] {
            let area = Rect::new(0, 0, w, h);
            for logged_in in [false, true] {
                for focus in [Focus::Sidebar, Focus::Main] {
                    let layout = compute_layout(area, logged_in, focus);
                    if w < 72 {
                        assert_ne!(layout.sidebar.is_some(), layout.main.is_some());
                    } else {
                        let sb = layout.sidebar.expect("sidebar shown on wide screens");
                        let mn = layout.main.expect("main shown on wide screens");
                        assert!((20..=32).contains(&sb.width), "sidebar width {} out of range", sb.width);
                        assert_eq!(sb.width + mn.width, w);
                    }
                    assert!(layout.header.height <= h);
                    assert!(layout.header.height + layout.now_playing.height <= h);

                    let mut term = Terminal::new(TestBackend::new(w, h)).expect("test terminal");
                    term.draw(|f| {
                        render_header_into(f, View::Tracks, layout.header);
                        render_help_modal(f, area);
                    })
                    .expect("render header & modal");
                    let buf = term.backend().buffer();
                    let top_text: String = (0..layout.header.height)
                        .flat_map(|y| (0..w).map(move |x| buf[(x, y)].symbol()))
                        .collect();
                    assert!(!top_text.contains("Account"), "Account leaked into header at {w}x{h}");
                    assert!(!top_text.contains("synthTUI"), "synthTUI leaked into header at {w}x{h}");
                    assert!(!top_text.contains("Spotify Soloist"), "Spotify Soloist leaked into header at {w}x{h}");
                }
            }
        }
    }
}
