mod app;
mod backend;
mod theme;
mod ui;

use std::io;

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::DefaultTerminal;

use app::{App, InputMode};

fn main() -> io::Result<()> {
    let mut terminal: DefaultTerminal = ratatui::init();
    let mut app = App::new()?;
    let res = run_app(&mut terminal, &mut app);
    ratatui::restore();
    res
}

fn run_app(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|frame| ui::render(frame, app))?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                if app.show_help {
                    match key.code {
                        KeyCode::Char('?') | KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {
                            app.toggle_help();
                        }
                        _ => {}
                    }
                    continue;
                }

                match app.input_mode {
                    InputMode::EditingFilter => match key.code {
                        KeyCode::Enter | KeyCode::Esc => {
                            app.exit_filter_mode();
                        }
                        KeyCode::Backspace => {
                            app.pop_filter_char();
                        }
                        KeyCode::Char('u')
                            if key
                                .modifiers
                                .contains(crossterm::event::KeyModifiers::CONTROL) =>
                        {
                            app.clear_filter();
                        }
                        KeyCode::Char(c) => {
                            app.push_filter_char(c);
                        }
                        _ => {}
                    },
                    InputMode::Normal => match key.code {
                        KeyCode::Char('q') => return Ok(()),
                        KeyCode::Char('?') => app.toggle_help(),
                        KeyCode::Char('/') => app.enter_filter_mode(),

                        KeyCode::Char('j') => {
                            app.preview_scroll += 1;
                        }

                        KeyCode::Char('k') => {
                            app.preview_scroll = app.preview_scroll.saturating_sub(1);
                        }

                        KeyCode::Down => {
                            app.next_item();
                        }

                        KeyCode::Up => {
                            app.previous_item();
                        }

                        KeyCode::Char('l') | KeyCode::Right | KeyCode::Enter => {
                            let _ = app.enter_selected();
                        }

                        KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => {
                            let _ = app.go_parent();
                        }

                        KeyCode::Char('s') => {
                            let _ = app.cycle_sort();
                        }

                        KeyCode::Char('S') => {
                            let _ = app.toggle_sort_dir();
                        }

                        KeyCode::Char('.') | KeyCode::Char('H') => {
                            let _ = app.toggle_hidden();
                        }

                        KeyCode::PageDown => app.page_down(10),
                        KeyCode::PageUp => app.page_up(10),
                        KeyCode::Home => app.go_top(),
                        KeyCode::End => app.go_bottom(),

                        _ => {}
                    },
                }
            }
        }
    }
}
