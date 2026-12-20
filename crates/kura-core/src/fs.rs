use crate::model::FileEntry;
use std::fs;
use std::path::{Path, PathBuf};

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

    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));

    Ok(entries)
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn read_directory_sorts_dirs_first_then_case_insensitive_name() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        for dir in ["z_dir", "B_dir", "a_dir"] {
            fs::create_dir(temp.path().join(dir)).expect("failed to create test dir");
        }
        fs::write(temp.path().join("Z_file.txt"), b"hello").expect("failed to write Z_file.txt");
        fs::write(temp.path().join("b_file.txt"), b"hi").expect("failed to write b_file.txt");
        fs::write(temp.path().join("A_file.txt"), b"").expect("failed to write A_file.txt");
        fs::write(temp.path().join("m_file.txt"), b"hello world")
            .expect("failed to write m_file.txt");

        let entries = read_directory(temp.path()).expect("read_directory should succeed");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        let is_dirs: Vec<bool> = entries.iter().map(|e| e.is_dir).collect();
        let sizes: Vec<u64> = entries.iter().map(|e| e.size).collect();

        assert_eq!(
            names,
            vec![
                "a_dir",
                "B_dir",
                "z_dir",
                "A_file.txt",
                "b_file.txt",
                "m_file.txt",
                "Z_file.txt",
            ]
        );
        assert_eq!(is_dirs, vec![true, true, true, false, false, false, false]);
        assert_eq!(sizes, vec![0, 0, 0, 0, 2, 11, 5]);
    }

    #[test]
    fn read_directory_sorts_unicode_mixed_case_consistently() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        for dir in ["Ä_dir", "b_dir"] {
            fs::create_dir(temp.path().join(dir)).expect("failed to create unicode test dir");
        }
        fs::write(temp.path().join("ä_file.txt"), b"a").expect("failed to write ä_file.txt");
        fs::write(temp.path().join("b_file.txt"), b"b").expect("failed to write b_file.txt");

        let entries = read_directory(temp.path()).expect("read_directory should succeed");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();

        assert_eq!(names, vec!["b_dir", "Ä_dir", "b_file.txt", "ä_file.txt"]);
    }

    #[test]
    fn read_directory_handles_empty_and_missing_directories() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let empty = read_directory(temp.path()).expect("empty dir should succeed");
        assert!(empty.is_empty());

        let missing = read_directory(&temp.path().join("does_not_exist"));
        assert!(missing.is_err());
        assert!(missing.unwrap_err().contains("Failed to read"));
    }
}
