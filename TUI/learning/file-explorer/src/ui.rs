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
    let main_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Header / Path bar
            Constraint::Min(0),    // Main content (Table + Preview)
            Constraint::Length(3), // Status & Hints bar
        ])
        .split(frame.area());

    render_header(frame, app, main_layout[0]);
    render_main_content(frame, app, main_layout[1]);
    render_footer(frame, app, main_layout[2]);

    if app.show_help {
        render_help_modal(frame, main_layout[1]);
    }
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let mut header_spans = vec![
        Span::styled(" DIR: ", MonokaiPro::header_style()),
        Span::styled(
            app.current_dir.display().to_string(),
            Style::default()
                .fg(MonokaiPro::FG)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    if !app.filter_text.is_empty() || app.input_mode == InputMode::EditingFilter {
        header_spans.push(Span::raw(" | "));
        header_spans.push(Span::styled(" Filter: ", MonokaiPro::dir_style()));
        header_spans.push(Span::styled(
            format!("{} ", app.filter_text),
            if app.input_mode == InputMode::EditingFilter {
                MonokaiPro::search_style().add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(MonokaiPro::YELLOW)
            },
        ));
        if app.input_mode == InputMode::EditingFilter {
            header_spans.push(Span::styled("█", Style::default().fg(MonokaiPro::PINK)));
        }
    }

    let sort_arrow = match app.sort_dir {
        SortDir::Ascending => "▲",
        SortDir::Descending => "▼",
    };
    let sort_str = format!(" | Sort: {:?} {} ", app.sort_by, sort_arrow);
    header_spans.push(Span::styled(sort_str, Style::default().fg(MonokaiPro::DIM)));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(if app.input_mode == InputMode::EditingFilter {
            MonokaiPro::active_border_style()
        } else {
            MonokaiPro::border_style()
        })
        .title(Line::from("Xenon").alignment(Alignment::Center))
        .title_style(MonokaiPro::header_style());

    let paragraph = Paragraph::new(Line::from(header_spans)).block(block);
    frame.render_widget(paragraph, area);
}

fn render_main_content(frame: &mut Frame, app: &mut App, area: Rect) {
    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(55), // Left: Files Table
            Constraint::Percentage(45), // Right: Preview
        ])
        .split(area);

    render_file_table(frame, app, panes[0]);
    render_preview_pane(frame, app, panes[1]);
}

fn render_file_table(frame: &mut Frame, app: &mut App, area: Rect) {
    let header_cells = ["Name", "Size", "Modified"]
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

            let cells = vec![
                Span::styled(format!("{}{}", icon, item.name), name_style),
                Span::styled(item.format_size(), Style::default().fg(MonokaiPro::CYAN)),
                Span::styled(item.format_modified(), Style::default().fg(MonokaiPro::DIM)),
            ];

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

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(55),
            Constraint::Percentage(22),
            Constraint::Percentage(23),
        ],
    )
    .header(header)
    .block(table_block)
    .row_highlight_style(MonokaiPro::selected_style())
    .highlight_symbol(">> ");

    frame.render_stateful_widget(table, area, &mut app.table_state);
}

fn render_preview_pane(frame: &mut Frame, app: &App, area: Rect) {
    let title = if let Some(selected) = app.table_state.selected() {
        if let Some(item) = app.items.get(selected) {
            format!("{}", item.name)
        } else {
            "".to_string()
        }
    } else {
        "".to_string()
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

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let status_str = app.status_msg.as_deref().unwrap_or("Ready");
    let hints_str = "[q] Quit | [?] Help | [/] Filter | [s] Sort | [.] Hidden | [Enter] Open | [Backspace] cd ..";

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
    .block(status_block);

    let hints_block = Block::default()
        .borders(Borders::ALL)
        .border_style(MonokaiPro::border_style())
        .style(MonokaiPro::status_bar_style());
    let hints_para = Paragraph::new(Span::styled(
        format!(" {} ", hints_str),
        MonokaiPro::key_hint_style(),
    ))
    .block(hints_block)
    .alignment(ratatui::layout::Alignment::Right);

    frame.render_widget(status_para, footer_layout[0]);
    frame.render_widget(hints_para, footer_layout[1]);
}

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
