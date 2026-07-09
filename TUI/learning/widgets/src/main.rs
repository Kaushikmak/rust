use std::io;

use crossterm::event::{read, Event, KeyCode};
use ratatui::{
    widgets::Paragraph,
    DefaultTerminal, Frame,
};

fn main() -> io::Result<()> {
    let mut terminal: DefaultTerminal = ratatui::init();

    loop {
        terminal.draw(drawfn)?;

        if let Event::Key(key) = read()? {
            if key.code == KeyCode::Char('q') {
                break;
            }
        }
    }

    ratatui::restore();
    Ok(())
}

fn drawfn(frame: &mut Frame) {
    let text = Paragraph::new("hello");
    frame.render_widget(text, frame.area());
}