use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Ascending,
    Descending,
}

#[derive(Debug, Clone)]
pub struct FileItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub is_exec: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl FileItem {
    pub fn format_size(&self) -> String {
        if self.is_dir {
            return "<DIR>".to_string();
        }
        let size = self.size as f64;
        const KILOBYTE: f64 = 1024.0;
        const MEGABYTE: f64 = KILOBYTE * 1024.0;
        const GIGABYTE: f64 = MEGABYTE * 1024.0;

        if size >= GIGABYTE {
            format!("{:.1} GB", size / GIGABYTE)
        } else if size >= MEGABYTE {
            format!("{:.1} MB", size / MEGABYTE)
        } else if size >= KILOBYTE {
            format!("{:.1} KB", size / KILOBYTE)
        } else {
            format!("{} B", self.size)
        }
    }

    pub fn format_modified(&self) -> String {
        match self.modified {
            Some(time) => {
                match time.elapsed() {
                    Ok(elapsed) => {
                        let secs = elapsed.as_secs();
                        if secs < 60 {
                            "Just now".to_string()
                        } else if secs < 3600 {
                            format!("{}m ago", secs / 60)
                        } else if secs < 86400 {
                            format!("{}h ago", secs / 3600)
                        } else if secs < 86400 * 30 {
                            format!("{}d ago", secs / 86400)
                        } else {
                            // Convert to approximate date string or months/years
                            let days = secs / 86400;
                            if days < 365 {
                                format!("{}mo ago", days / 30)
                            } else {
                                format!("{}y ago", days / 365)
                            }
                        }
                    }
                    Err(_) => "Future".to_string(),
                }
            }
            None => "Unknown".to_string(),
        }
    }
}

pub fn read_directory(
    path: &Path,
    show_hidden: bool,
    sort_by: SortBy,
    sort_dir: SortDir,
) -> io::Result<Vec<FileItem>> {
    let mut items = Vec::new();

    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();

        let is_hidden = name.starts_with('.');
        if is_hidden && !show_hidden {
            continue;
        }

        let sym_meta = fs::symlink_metadata(&path);
        let is_symlink = sym_meta
            .as_ref()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);

        // Try to get target metadata if symlink, otherwise entry metadata
        let meta = fs::metadata(&path).or_else(|_| entry.metadata());

        let (is_dir, size, modified, is_exec) = match meta {
            Ok(m) => {
                #[cfg(unix)]
                let exec = !m.is_dir() && (m.permissions().mode() & 0o111 != 0);
                #[cfg(not(unix))]
                let exec = false;

                (m.is_dir(), m.len(), m.modified().ok(), exec)
            }
            Err(_) => (false, 0, None, false),
        };

        items.push(FileItem {
            name,
            path,
            is_dir,
            is_symlink,
            is_hidden,
            is_exec,
            size,
            modified,
        });
    }

    // Sort items: Directories always first, then by requested field
    items.sort_by(|a, b| {
        if a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir); // true (dir) before false (file)
        }

        let cmp = match sort_by {
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Modified => a.modified.cmp(&b.modified),
        };

        match sort_dir {
            SortDir::Ascending => cmp,
            SortDir::Descending => cmp.reverse(),
        }
    });

    Ok(items)
}

pub fn read_file_preview(path: &Path, max_lines: usize, max_bytes: usize) -> io::Result<String> {
    let meta = fs::metadata(path)?;
    if meta.is_dir() {
        return Ok(format!(
            "Directory: {}\n\nUse [Enter] or [Right] to navigate inside.\nUse [Backspace] or [Left] to go back.",
            path.display()
        ));
    }

    let mut file = File::open(path)?;
    let mut buffer = vec![0; max_bytes.min(meta.len() as usize)];
    let bytes_read = file.read(&mut buffer)?;
    buffer.truncate(bytes_read);

    // Check for null bytes or invalid UTF-8 (binary file indication)
    if buffer.contains(&0) {
        return Ok(format!(
            "Binary File (Size: {})\n\n[Cannot preview binary contents directly]",
            FileItem {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                path: path.to_path_buf(),
                is_dir: false,
                is_symlink: false,
                is_hidden: false,
                is_exec: false,
                size: meta.len(),
                modified: meta.modified().ok(),
            }
            .format_size()
        ));
    }

    match String::from_utf8(buffer) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().take(max_lines).collect();
            let mut preview = lines.join("\n");
            if text.lines().count() > max_lines || meta.len() as usize > max_bytes {
                preview.push_str("\n\n... [Preview truncated] ...");
            }
            if preview.is_empty() {
                preview = "[Empty File]".to_string();
            }
            Ok(preview)
        }
        Err(_) => Ok(format!(
            "Non-UTF8 File (Size: {})\n\n[Cannot preview non-UTF8 contents]",
            meta.len()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn test_format_size() {
        let mut item = FileItem {
            name: "test.txt".to_string(),
            path: PathBuf::from("test.txt"),
            is_dir: false,
            is_symlink: false,
            is_hidden: false,
            is_exec: false,
            size: 500,
            modified: None,
        };
        assert_eq!(item.format_size(), "500 B");

        item.size = 1024;
        assert_eq!(item.format_size(), "1.0 KB");

        item.size = 1536;
        assert_eq!(item.format_size(), "1.5 KB");

        item.size = 1024 * 1024;
        assert_eq!(item.format_size(), "1.0 MB");

        item.is_dir = true;
        assert_eq!(item.format_size(), "<DIR>");
    }

    #[test]
    fn test_format_modified() {
        let item = FileItem {
            name: "test.txt".to_string(),
            path: PathBuf::from("test.txt"),
            is_dir: false,
            is_symlink: false,
            is_hidden: false,
            is_exec: false,
            size: 0,
            modified: Some(SystemTime::now() - Duration::from_secs(10)),
        };
        assert_eq!(item.format_modified(), "Just now");
    }
}
