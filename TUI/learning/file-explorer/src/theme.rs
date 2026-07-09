use ratatui::style::{Color, Modifier, Style};

pub struct MonokaiPro;

impl MonokaiPro {
    // Monokai Pro (Filter Spectrum / Classic) RGB palette
    pub const BG: Color = Color::Rgb(45, 42, 46); // #2D2A2E
    pub const FG: Color = Color::Rgb(252, 252, 250); // #FCFCFA
    pub const PINK: Color = Color::Rgb(255, 97, 136); // #FF6188
    pub const GREEN: Color = Color::Rgb(169, 220, 118); // #A9DC76
    pub const YELLOW: Color = Color::Rgb(255, 216, 102); // #FFD866
    pub const ORANGE: Color = Color::Rgb(253, 151, 31); // #FD971F
    pub const PURPLE: Color = Color::Rgb(171, 157, 242); // #AB9DF2
    pub const CYAN: Color = Color::Rgb(120, 220, 232); // #78DCE8
    pub const DIM: Color = Color::Rgb(114, 112, 114); // #727072
    pub const DARK_BG: Color = Color::Rgb(34, 31, 34); // #221F22
    pub const PANEL_BG: Color = Color::Rgb(55, 51, 56); // #373338

    pub fn base_style() -> Style {
        Style::default().bg(Self::BG).fg(Self::FG)
    }

    pub fn border_style() -> Style {
        Style::default().fg(Self::CYAN)
    }

    pub fn active_border_style() -> Style {
        Style::default().fg(Self::PINK).add_modifier(Modifier::BOLD)
    }

    pub fn header_style() -> Style {
        Style::default()
            .fg(Self::ORANGE)
            .add_modifier(Modifier::BOLD)
    }

    pub fn selected_style() -> Style {
        Style::default()
            .bg(Self::PINK)
            .fg(Color::Rgb(30, 28, 30))
            .add_modifier(Modifier::BOLD)
    }

    pub fn dir_style() -> Style {
        Style::default()
            .fg(Self::YELLOW)
            .add_modifier(Modifier::BOLD)
    }

    pub fn file_style() -> Style {
        Style::default().fg(Self::FG)
    }

    pub fn symlink_style() -> Style {
        Style::default().fg(Self::PURPLE)
    }

    pub fn exec_style() -> Style {
        Style::default().fg(Self::GREEN)
    }

    pub fn hidden_style() -> Style {
        Style::default().fg(Self::DIM)
    }

    pub fn status_bar_style() -> Style {
        Style::default().bg(Self::DARK_BG).fg(Self::FG)
    }

    pub fn key_hint_style() -> Style {
        Style::default().fg(Self::CYAN).add_modifier(Modifier::BOLD)
    }

    pub fn search_style() -> Style {
        Style::default().fg(Self::YELLOW).bg(Self::PANEL_BG)
    }
}
