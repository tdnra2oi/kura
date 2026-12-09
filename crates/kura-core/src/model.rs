use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// Unique identifier for a tab within a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// Represents a single explorer tab (either pinned or regular).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub current_path: PathBuf,
    pub home_path: Option<PathBuf>,
    pub pinned: bool,
    pub back_stack: Vec<PathBuf>,
    pub forward_stack: Vec<PathBuf>,
}

impl Tab {
    /// Returns `true` when a pinned tab has navigated away from its fixed home folder.
    pub fn is_away_from_home(&self) -> bool {
        if !self.pinned {
            return false;
        }
        match &self.home_path {
            Some(home) => !paths_equal(&self.current_path, home),
            None => false,
        }
    }
}

/// Metadata for a single file or directory entry shown in the explorer list.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Returns a concise display name for a path, handling drive roots such as `C:\`.
pub fn display_name_for_path(path: &Path) -> String {
    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
        if !name.is_empty() {
            return name.to_string();
        }
    }

    let raw = path.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        raw.into_owned()
    } else {
        trimmed.to_string()
    }
}

/// Best-effort normalization for path comparisons without requiring the path to exist.
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push(comp.as_os_str());
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    if normalized.as_os_str().is_empty() {
        path.to_path_buf()
    } else {
        normalized
    }
}

/// Compares two paths for equality (case-insensitive on Windows).
pub fn paths_equal(a: &Path, b: &Path) -> bool {
    let norm_a = normalize_path(a);
    let norm_b = normalize_path(b);

    let str_a = norm_a
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_string();
    let str_b = norm_b
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_string();

    #[cfg(windows)]
    {
        str_a.eq_ignore_ascii_case(&str_b)
    }

    #[cfg(not(windows))]
    {
        str_a == str_b
    }
}

/// Reads a directory and returns entries sorted with directories first, then case-insensitive name.
pub fn read_directory(path: &Path) -> Result<Vec<FileEntry>, String> {
    let read_dir = fs::read_dir(path)
        .map_err(|err| format!("Failed to read '{}': {}", path.display(), err))?;

    let mut entries = Vec::new();
    for item in read_dir {
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => continue,
        };

        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let metadata = fs::metadata(&entry_path).ok();
        let is_dir = metadata
            .as_ref()
            .map(|m| m.is_dir())
            .unwrap_or_else(|| entry.file_type().map(|t| t.is_dir()).unwrap_or(false));
        let size = if is_dir {
            0
        } else {
            metadata.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let modified = metadata.and_then(|m| m.modified().ok());

        entries.push(FileEntry {
            name,
            path: entry_path,
            is_dir,
            size,
            modified,
        });
    }

    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    Ok(entries)
}

/// Formats a file size into human-readable units.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Formats an optional modification timestamp in local time.
pub fn format_modified(time: Option<SystemTime>) -> String {
    match time {
        Some(t) => {
            let dt: DateTime<Local> = t.into();
            dt.format("%Y-%m-%d %H:%M").to_string()
        }
        None => "-".to_string(),
    }
}

/// Discovers available drive roots on Windows, or `/` on non-Windows platforms.
pub fn available_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        ('A'..='Z')
            .map(|letter| PathBuf::from(format!("{}:\\", letter)))
            .filter(|drive| drive.exists())
            .collect()
    }

    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

/// Returns breadcrumb segments `(label, full_path)` from root down to `path`.
pub fn path_breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let mut segments = Vec::new();
    let mut current = PathBuf::new();

    for component in path.components() {
        current.push(component.as_os_str());
        match component {
            Component::Prefix(prefix) => {
                let label = prefix.as_os_str().to_string_lossy().into_owned();
                segments.push((label, current.clone()));
            }
            Component::RootDir => {
                if let Some((label, root_path)) = segments.last_mut() {
                    if !label.ends_with('\\') && !label.ends_with('/') {
                        label.push('\\');
                    }
                    *root_path = current.clone();
                } else {
                    segments.push(("/".to_string(), current.clone()));
                }
            }
            Component::Normal(part) => {
                segments.push((part.to_string_lossy().into_owned(), current.clone()));
            }
            Component::CurDir | Component::ParentDir => {}
        }
    }

    segments
}
