use std::io;

use crossterm::event::{self, Event, KeyCode};
use ratatui::{DefaultTerminal, Frame, widgets::Paragraph};

fn main() -> io::Result<()> {
    let mut term: DefaultTerminal = ratatui::init();
    let mut message = "Hello, World!";

    loop {
        term.draw(|frame| ui(frame, message))?;

        if let Event::Key(key) = event::read()? {
            if !key.is_press() {
                message = "press a key"
            }

            match key.code {
                KeyCode::Char('q') => break,
                KeyCode::Char('w') => message = "W",
                _ => {}
            }
        }
    }

    ratatui::restore();cd

    Ok(())
}

fn ui(frame: &mut Frame, message: &str) {
    let text = Paragraph::new(format!("{message}\n\nPress q to quit."));
    frame.render_widget(text, frame.area());
}
