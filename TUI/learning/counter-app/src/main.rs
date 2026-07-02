use std::io;

use crossterm::event::{self, Event, KeyCode};
use ratatui::{
    DefaultTerminal, Frame, layout::Alignment, text::Line, widgets::{Block, Borders, Paragraph},
};

struct App {
    counter: i32,
}

fn main() -> io::Result<()> {
    let mut terminal: DefaultTerminal = ratatui::init();

    let mut app = App { counter: 0 };

    loop {
        terminal.draw(|frame| draw(frame, &app))?;
        if let Event::Key(key) = event::read()? {
            match key.code {
                KeyCode::Up => app.counter += 1,
                KeyCode::Down if app.counter > 0 => app.counter -= 1,
                KeyCode::Char('q') => break,
                _ => {}
            }
        }
    }

    ratatui::restore();

    Ok(())
}

fn draw(frame: &mut Frame, app: &App) {
    let text: Paragraph<'_> = Paragraph::new(format!("counter {}", app.counter)).alignment(Alignment::Center).block(
        Block::default()
            .title_bottom(Line::from("press q to quit").centered())
            .borders(Borders::ALL),
    );
    frame.render_widget(text, frame.area());
}
