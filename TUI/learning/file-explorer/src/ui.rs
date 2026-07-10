use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Row, Table, Wrap},
};

use crate::app::{App, InputMode};
use crate::backend::SortDir;
use crate::theme::MonokaiPro;

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();

    // Header and footer heights are derived from the same content-sizing
    // functions that render_header/render_footer use, so the layout never
    // guesses a fixed height and then clips content.
    let header_height = header_content_lines(area.width, app) + 2; // +2 = top/bottom border
    let footer_height = footer_content_lines(area.width) + 2;

    let main_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_height), // Header / Path bar
            Constraint::Min(0),                // Main content (Table + Preview)
            Constraint::Length(footer_height),  // Status & Hints bar
        ])
        .split(area);

    render_header(frame, app, main_layout[0]);
    render_main_content(frame, app, main_layout[1]);
    render_footer(frame, app, main_layout[2]);

    if app.show_help {
        render_help_modal(frame, main_layout[1]);
    }
}

/// Shortens a path to at most `max` *characters* (not bytes), keeping the
/// tail and prefixing "...". Char-based to avoid panicking/splitting
/// mid-UTF8-codepoint on non-ASCII directory names.
fn shortend_path(path: &str, max: usize) -> String {
    let char_count = path.chars().count();

    if char_count <= max {
        return path.to_string();
    }

    if max <= 3 {
        // Not enough room even for the ellipsis; just take what we can.
        return path.chars().take(max.max(1)).collect();
    }

    let take = max - 3;
    let tail: String = {
        let mut rev: Vec<char> = path.chars().rev().take(take).collect();
        rev.reverse();
        rev.into_iter().collect()
    };
    format!("...{}", tail)
}

// ---------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------

/// How many *content* lines (not counting the border) the header needs
/// at a given width. Kept in sync with render_header by construction --
/// render_header calls this same function rather than re-deriving the
/// branching independently.
fn header_content_lines(width: u16, app: &App) -> u16 {
    const WIDE: u16 = 120;
    const MEDIUM: u16 = 80;

    let is_filtering =
        !app.filter_text.is_empty() || app.input_mode == InputMode::EditingFilter;

    if width > WIDE {
        1
    } else if width > MEDIUM {
        2
    } else if is_filtering {
        2
    } else {
        1
    }
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let width = area.width;
    const WIDE: u16 = 120;
    const MEDIUM: u16 = 80;

    let path_len = if width > WIDE {
        60
    } else if width > MEDIUM {
        35
    } else {
        20
    };

    let path_spans = vec![
        Span::styled(" DIR: ", MonokaiPro::header_style()),
        Span::styled(
            shortend_path(&app.current_dir.display().to_string(), path_len as usize),
            Style::default()
                .fg(MonokaiPro::FG)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    let is_filtering =
        !app.filter_text.is_empty() || app.input_mode == InputMode::EditingFilter;

    let mut filter_spans = Vec::new();
    if is_filtering {
        filter_spans.push(Span::styled(" Filter: ", MonokaiPro::dir_style()));
        filter_spans.push(Span::styled(
            app.filter_text.as_str(),
            if app.input_mode == InputMode::EditingFilter {
                MonokaiPro::search_style().add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(MonokaiPro::YELLOW)
            },
        ));
        if app.input_mode == InputMode::EditingFilter {
            filter_spans.push(Span::styled("█", Style::default().fg(MonokaiPro::PINK)));
        }
    }

    let sort_arrow = match app.sort_dir {
        SortDir::Ascending => "▲",
        SortDir::Descending => "▼",
    };
    let sort_spans = vec![Span::styled(
        format!("Sort: {:?} {}", app.sort_by, sort_arrow),
        Style::default().fg(MonokaiPro::DIM),
    )];

    let content_lines = header_content_lines(width, app);

    let lines: Vec<Line> = if content_lines == 1 {
        // Single line: path, plus filter/sort inline if there's room (WIDE tier).
        let mut spans = path_spans;
        if width > WIDE {
            if is_filtering {
                spans.push(Span::raw(" | "));
                spans.extend(filter_spans);
            }
            spans.push(Span::raw(" | "));
            spans.extend(sort_spans);
        }
        // Below WIDE with 1 content line, filter is inactive and sort is
        // simply omitted rather than hidden information -- it's always
        // visible again the moment width grows past MEDIUM.
        vec![Line::from(spans)]
    } else {
        // Two lines: path on top, filter/sort (whatever fits) on the second.
        let mut status_spans = Vec::new();
        if width > MEDIUM {
            if is_filtering {
                status_spans.extend(filter_spans);
                status_spans.push(Span::raw(" | "));
            }
            status_spans.extend(sort_spans);
        } else {
            // Narrow: second line is dedicated to the filter (only shown
            // when active/editing, per header_content_lines).
            status_spans.extend(filter_spans);
        }
        vec![Line::from(path_spans), Line::from(status_spans)]
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(if app.input_mode == InputMode::EditingFilter {
            MonokaiPro::active_border_style()
        } else {
            MonokaiPro::border_style()
        })
        .title(Line::from("Xenon").alignment(Alignment::Center))
        .title_style(MonokaiPro::header_style());

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

// ---------------------------------------------------------------------
// Footer
// ---------------------------------------------------------------------

/// Individual hint segments. Never dropped -- only reflowed across more
/// lines as space shrinks, so every keybinding stays visible/discoverable
/// regardless of terminal width.
const HINTS: &[&str] = &[
    "[q] Quit",
    "[?] Help",
    "[/] Filter",
    "[s] Sort",
    "[.] Hidden",
    "[Enter] Open",
    "[Backspace] cd ..",
];

/// Greedily packs hint segments into lines that fit `max_width` columns.
/// A segment is never dropped -- worst case it gets its own (possibly
/// overflowing) line rather than disappearing.
fn wrap_hints(segments: &[&str], max_width: usize) -> Vec<String> {
    let sep = " | ";
    let mut lines = Vec::new();
    let mut current = String::new();

    for seg in segments {
        let candidate_len = if current.is_empty() {
            seg.len()
        } else {
            current.len() + sep.len() + seg.len()
        };

        if candidate_len <= max_width || current.is_empty() {
            if !current.is_empty() {
                current.push_str(sep);
            }
            current.push_str(seg);
        } else {
            lines.push(current);
            current = seg.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Computes the wrapped hint lines and whether the footer should lay out
/// status/hints side-by-side (wide) or stacked (narrow). Shared by both
/// footer_content_lines (sizing) and render_footer (drawing) so they can
/// never disagree about how many lines are needed.
fn footer_layout(width: u16) -> (Vec<String>, bool) {
    const SIDE_BY_SIDE_MIN: u16 = 70;

    if width > SIDE_BY_SIDE_MIN {
        // Status ~40%, hints ~60%. Wrap hints to that column budget
        // (minus a little padding for the border/margins).
        let hints_width = ((width as f32 * 0.6) as usize).saturating_sub(2);
        let hint_lines = wrap_hints(HINTS, hints_width.max(10));
        (hint_lines, true)
    } else {
        // Too tight to split columns without wrecking readability --
        // stack status above hints, hints get the full width to wrap into.
        let hints_width = (width as usize).saturating_sub(2);
        let hint_lines = wrap_hints(HINTS, hints_width.max(10));
        (hint_lines, false)
    }
}

fn footer_content_lines(width: u16) -> u16 {
    let (hint_lines, side_by_side) = footer_layout(width);
    if side_by_side {
        hint_lines.len().max(1) as u16
    } else {
        // +1 for the status line stacked above the hints.
        hint_lines.len().max(1) as u16 + 1
    }
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let width = area.width;
    let status_str = app.status_msg.as_deref().unwrap_or("Ready");
    let (hint_lines, side_by_side) = footer_layout(width);

    if side_by_side {
        let footer_layout = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
            .split(area);

        let status_block = Block::default()
            .borders(Borders::ALL)
            .border_style(MonokaiPro::border_style())
            .style(MonokaiPro::status_bar_style());
        let status_para = Paragraph::new(Span::styled(
            format!(" {} ", status_str),
            Style::default().fg(MonokaiPro::YELLOW),
        ))
        .block(status_block)
        .wrap(Wrap { trim: true });

        let hints_block = Block::default()
            .borders(Borders::ALL)
            .border_style(MonokaiPro::border_style())
            .style(MonokaiPro::status_bar_style());
        let hints_text: Vec<Line> = hint_lines
            .iter()
            .map(|l| Line::from(Span::styled(format!(" {} ", l), MonokaiPro::key_hint_style())))
            .collect();
        let hints_para = Paragraph::new(hints_text)
            .block(hints_block)
            .alignment(Alignment::Right);

        frame.render_widget(status_para, footer_layout[0]);
        frame.render_widget(hints_para, footer_layout[1]);
    } else {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(MonokaiPro::border_style())
            .style(MonokaiPro::status_bar_style());

        let mut lines = vec![Line::from(Span::styled(
            format!(" {} ", status_str),
            Style::default().fg(MonokaiPro::YELLOW),
        ))];
        lines.extend(
            hint_lines
                .iter()
                .map(|l| Line::from(Span::styled(format!(" {} ", l), MonokaiPro::key_hint_style()))),
        );

        frame.render_widget(
            Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
            area,
        );
    }
}

// ---------------------------------------------------------------------
// Main content (table + preview)
// ---------------------------------------------------------------------

fn render_main_content(frame: &mut Frame, app: &mut App, area: Rect) {
    let panes = if area.width >= 140 {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(area)
    } else if area.width >= 100 {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(area)
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(area)
    };

    render_file_table(frame, app, panes[0]);
    render_preview_pane(frame, app, panes[1]);
}

fn render_file_table(frame: &mut Frame, app: &mut App, area: Rect) {
    // Drop the "Modified" column below a width where three columns would
    // squeeze into unreadable slivers, rather than shrinking it into
    // garbled text. Name/Size always stay visible.
    let show_modified = area.width > 50;

    let (header_labels, widths): (Vec<&str>, Vec<Constraint>) = if show_modified {
        (
            vec!["Name", "Size", "Modified"],
            vec![
                Constraint::Percentage(55),
                Constraint::Percentage(22),
                Constraint::Percentage(23),
            ],
        )
    } else {
        (
            vec!["Name", "Size"],
            vec![Constraint::Percentage(70), Constraint::Percentage(30)],
        )
    };

    let header_cells = header_labels
        .iter()
        .map(|&h| Span::styled(h, MonokaiPro::header_style()));
    let header = Row::new(header_cells)
        .style(Style::default().bg(MonokaiPro::DARK_BG))
        .height(1);

    let rows: Vec<Row> = app
        .items
        .iter()
        .map(|item| {
            let icon = if item.is_dir {
                "📁 "
            } else if item.is_symlink {
                "🔗 "
            } else if item.is_exec {
                "⚙ "
            } else {
                "📄 "
            };

            let name_style = if item.is_hidden {
                MonokaiPro::hidden_style()
            } else if item.is_dir {
                MonokaiPro::dir_style()
            } else if item.is_symlink {
                MonokaiPro::symlink_style()
            } else if item.is_exec {
                MonokaiPro::exec_style()
            } else {
                MonokaiPro::file_style()
            };

            let mut cells = vec![
                Span::styled(format!("{}{}", icon, item.name), name_style),
                Span::styled(item.format_size(), Style::default().fg(MonokaiPro::CYAN)),
            ];

            if show_modified {
                cells.push(Span::styled(
                    item.format_modified(),
                    Style::default().fg(MonokaiPro::DIM),
                ));
            }

            Row::new(cells).height(1)
        })
        .collect();

    let title = format!(" Files ({}) ", app.items.len());
    let table_block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .title_style(MonokaiPro::header_style())
        .border_style(if app.input_mode == InputMode::Normal {
            MonokaiPro::active_border_style()
        } else {
            MonokaiPro::border_style()
        });

    let table = Table::new(rows, widths)
        .header(header)
        .block(table_block)
        .row_highlight_style(MonokaiPro::selected_style())
        .highlight_symbol(">> ");

    frame.render_stateful_widget(table, area, &mut app.table_state);
}

fn render_preview_pane(frame: &mut Frame, app: &App, area: Rect) {
    let title = if let Some(selected) = app.table_state.selected() {
        if let Some(item) = app.items.get(selected) {
            item.name.clone()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .title_style(MonokaiPro::header_style())
        .border_style(MonokaiPro::border_style())
        .style(Style::default().bg(MonokaiPro::BG));

    let preview_text = Paragraph::new(app.preview_content.as_str())
        .block(block)
        .style(MonokaiPro::base_style())
        .wrap(Wrap { trim: false })
        .scroll((app.preview_scroll, 0));

    frame.render_widget(preview_text, area);
}

// ---------------------------------------------------------------------
// Help modal
// ---------------------------------------------------------------------

fn render_help_modal(frame: &mut Frame, area: Rect) {
    let modal_area = centered_rect(60, 70, area);
    frame.render_widget(Clear, modal_area);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Help - Xenon File Explorer ")
        .title_style(
            Style::default()
                .fg(MonokaiPro::PINK)
                .add_modifier(Modifier::BOLD),
        )
        .border_style(Style::default().fg(MonokaiPro::PINK))
        .style(Style::default().bg(MonokaiPro::PANEL_BG));

    let help_text = vec![
        Line::from(Span::styled(
            "Navigation & Actions",
            MonokaiPro::header_style(),
        )),
        Line::from("  [j]                : Scroll selected file down in preview"),
        Line::from("  [k]                : Scroll selected file up in preview"),
        Line::from("  [Down]             : Move down in file list"),
        Line::from("  [Up]               : Move up in file list"),
        Line::from("  [l] / [Right]      : Enter directory / Open item"),
        Line::from("  [h] / [Left]       : Go to parent directory"),
        Line::from("  [Enter]            : Enter directory / Open item"),
        Line::from("  [Backspace]        : Go to parent directory"),
        Line::from("  [PageDown]/[PageUp]: Page scroll"),
        Line::from("  [Home] / [End]     : Jump to top / bottom"),
        Line::from(""),
        Line::from(Span::styled(
            "Filtering & Sorting",
            MonokaiPro::header_style(),
        )),
        Line::from("  [/]                : Enter filter search mode"),
        Line::from("  [Esc] / [Enter]    : Exit filter search mode"),
        Line::from("  [s]                : Cycle sort (Name -> Size -> Modified)"),
        Line::from("  [S]                : Toggle sort direction (Asc <-> Desc)"),
        Line::from("  [.] / [H]          : Toggle showing hidden dotfiles"),
        Line::from(""),
        Line::from(Span::styled("General", MonokaiPro::header_style())),
        Line::from("  [?]                : Toggle this Help popup"),
        Line::from("  [q]                : Quit File Explorer"),
    ];

    let paragraph = Paragraph::new(help_text)
        .block(block)
        .style(Style::default().fg(MonokaiPro::FG))
        .wrap(Wrap { trim: false });

    frame.render_widget(paragraph, modal_area);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}