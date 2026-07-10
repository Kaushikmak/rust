use ratatui::widgets::TableState;
use std::env;
use std::io;
use std::path::PathBuf;

use crate::backend::{FileItem, SortBy, SortDir, read_directory, read_file_preview};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    EditingFilter,
}

pub struct App {
    pub current_dir: PathBuf,
    pub all_items: Vec<FileItem>,
    pub items: Vec<FileItem>,
    pub table_state: TableState,
    pub preview_content: String,
    pub show_hidden: bool,
    pub sort_by: SortBy,
    pub sort_dir: SortDir,
    pub filter_text: String,
    pub input_mode: InputMode,
    pub show_help: bool,
    pub status_msg: Option<String>,
    pub preview_scroll: u16,
}

impl App {
    pub fn new() -> io::Result<Self> {
        let current_dir = env::current_dir()?;
        let mut app = Self {
            current_dir,
            all_items: Vec::new(),
            items: Vec::new(),
            table_state: TableState::default(),
            preview_content: String::new(),
            show_hidden: false,
            sort_by: SortBy::Name,
            sort_dir: SortDir::Ascending,
            filter_text: String::new(),
            input_mode: InputMode::Normal,
            show_help: false,
            status_msg: Some("Welcome to File Explorer! Press '?' for Help.".to_string()),
            preview_scroll: 0,
        };
        app.refresh()?;
        Ok(app)
    }

    pub fn refresh(&mut self) -> io::Result<()> {
        match read_directory(
            &self.current_dir,
            self.show_hidden,
            self.sort_by,
            self.sort_dir,
        ) {
            Ok(items) => {
                self.all_items = items;
                self.apply_filter();
                if self.items.is_empty() {
                    self.table_state.select(None);
                } else if let Some(selected) = self.table_state.selected() {
                    if selected >= self.items.len() {
                        self.table_state.select(Some(self.items.len() - 1));
                    }
                } else {
                    self.table_state.select(Some(0));
                }
                self.update_preview();
            }
            Err(e) => {
                self.set_status(format!("Error reading directory: {}", e));
            }
        }
        Ok(())
    }

    pub fn apply_filter(&mut self) {
        if self.filter_text.is_empty() {
            self.items = self.all_items.clone();
        } else {
            let filter_lower = self.filter_text.to_lowercase();
            self.items = self
                .all_items
                .iter()
                .filter(|item| item.name.to_lowercase().contains(&filter_lower))
                .cloned()
                .collect();
        }
    }

    pub fn update_preview(&mut self) {
        if let Some(selected) = self.table_state.selected() {
            if let Some(item) = self.items.get(selected) {
                match read_file_preview(&item.path, 32768) {
                    Ok(content) => self.preview_content = content,
                    Err(e) => self.preview_content = format!("Error previewing file: {}", e),
                }
                return;
            }
        }
        self.preview_content = "[No file selected]".to_string();
    }

    pub fn next_item(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let i = match self.table_state.selected() {
            Some(i) => {
                if i >= self.items.len() - 1 {
                    0
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
        self.update_preview();
    }

    pub fn previous_item(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let i = match self.table_state.selected() {
            Some(i) => {
                if i == 0 {
                    self.items.len() - 1
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.table_state.select(Some(i));
        self.update_preview();
    }

    pub fn page_down(&mut self, page_size: usize) {
        if self.items.is_empty() {
            return;
        }
        let i = match self.table_state.selected() {
            Some(i) => (i + page_size).min(self.items.len() - 1),
            None => 0,
        };
        self.table_state.select(Some(i));
        self.update_preview();
    }

    pub fn page_up(&mut self, page_size: usize) {
        if self.items.is_empty() {
            return;
        }
        let i = match self.table_state.selected() {
            Some(i) => i.saturating_sub(page_size),
            None => 0,
        };
        self.table_state.select(Some(i));
        self.update_preview();
    }

    pub fn go_top(&mut self) {
        if !self.items.is_empty() {
            self.table_state.select(Some(0));
            self.update_preview();
        }
    }

    pub fn go_bottom(&mut self) {
        if !self.items.is_empty() {
            self.table_state.select(Some(self.items.len() - 1));
            self.update_preview();
        }
    }

    pub fn enter_selected(&mut self) -> io::Result<()> {
        if let Some(selected) = self.table_state.selected() {
            if let Some(item) = self.items.get(selected) {
                if item.is_dir {
                    let new_dir = item.path.clone();
                    self.current_dir = new_dir;
                    self.filter_text.clear();
                    self.input_mode = InputMode::Normal;
                    self.refresh()?;
                    self.table_state.select(Some(0));
                    self.update_preview();
                } else {
                    self.set_status(format!("File selected: {}", item.name));
                }
            }
        }
        Ok(())
    }

    pub fn go_parent(&mut self) -> io::Result<()> {
        if let Some(parent) = self.current_dir.parent() {
            let parent_buf = parent.to_path_buf();
            // Optional: try to select the directory we just came from
            let old_name = self
                .current_dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string());

            self.current_dir = parent_buf;
            self.filter_text.clear();
            self.input_mode = InputMode::Normal;
            self.refresh()?;

            if let Some(old) = old_name {
                if let Some(idx) = self.items.iter().position(|it| it.name == old) {
                    self.table_state.select(Some(idx));
                } else {
                    self.table_state.select(Some(0));
                }
            } else {
                self.table_state.select(Some(0));
            }
            self.update_preview();
        } else {
            self.set_status("Already at root directory.");
        }
        Ok(())
    }

    pub fn toggle_hidden(&mut self) -> io::Result<()> {
        self.show_hidden = !self.show_hidden;
        let msg = if self.show_hidden {
            "Showing hidden files"
        } else {
            "Hiding hidden files"
        };
        self.set_status(msg);
        self.refresh()
    }

    pub fn cycle_sort(&mut self) -> io::Result<()> {
        self.sort_by = match self.sort_by {
            SortBy::Name => SortBy::Size,
            SortBy::Size => SortBy::Modified,
            SortBy::Modified => SortBy::Name,
        };
        let msg = match self.sort_by {
            SortBy::Name => "Sorted by: Name",
            SortBy::Size => "Sorted by: Size",
            SortBy::Modified => "Sorted by: Modified Date",
        };
        self.set_status(msg);
        self.refresh()
    }

    pub fn toggle_sort_dir(&mut self) -> io::Result<()> {
        self.sort_dir = match self.sort_dir {
            SortDir::Ascending => SortDir::Descending,
            SortDir::Descending => SortDir::Ascending,
        };
        let msg = match self.sort_dir {
            SortDir::Ascending => "Sort Direction: Ascending",
            SortDir::Descending => "Sort Direction: Descending",
        };
        self.set_status(msg);
        self.refresh()
    }

    pub fn toggle_help(&mut self) {
        self.show_help = !self.show_help;
    }

    pub fn enter_filter_mode(&mut self) {
        self.input_mode = InputMode::EditingFilter;
        self.set_status("Type filter query. [Enter]/[Esc] to exit filter mode.");
    }

    pub fn exit_filter_mode(&mut self) {
        self.input_mode = InputMode::Normal;
        self.set_status("Exited filter mode.");
    }

    pub fn push_filter_char(&mut self, c: char) {
        self.filter_text.push(c);
        self.apply_filter();
        if !self.items.is_empty() {
            self.table_state.select(Some(0));
        } else {
            self.table_state.select(None);
        }
        self.update_preview();
    }

    pub fn pop_filter_char(&mut self) {
        self.filter_text.pop();
        self.apply_filter();
        if !self.items.is_empty() {
            self.table_state.select(Some(0));
        } else {
            self.table_state.select(None);
        }
        self.update_preview();
    }

    pub fn clear_filter(&mut self) {
        self.filter_text.clear();
        self.apply_filter();
        if !self.items.is_empty() {
            self.table_state.select(Some(0));
        } else {
            self.table_state.select(None);
        }
        self.update_preview();
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = Some(msg.into());
    }
}
