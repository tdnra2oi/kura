use crate::model::FileEntry;
use crate::path::normalize_path;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Failure reasons returned when validating an address bar navigation target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressTargetError {
    NotFound(PathBuf),
    NotADirectory(PathBuf),
    Io { path: PathBuf, message: String },
}

impl fmt::Display for AddressTargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "Folder not found: {}", path.display()),
            Self::NotADirectory(path) => write!(f, "Path is not a folder: {}", path.display()),
            Self::Io { path, message } => {
                write!(f, "Cannot access '{}': {}", path.display(), message)
            }
        }
    }
}

impl std::error::Error for AddressTargetError {}

/// Validates that `path` exists and refers to a directory, returning its
/// lexically normalized form on success.
pub fn validate_directory_path(path: &Path) -> Result<PathBuf, AddressTargetError> {
    let normalized = normalize_path(path);
    match fs::metadata(&normalized) {
        Ok(meta) if meta.is_dir() => Ok(normalized),
        Ok(_) => Err(AddressTargetError::NotADirectory(normalized)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            Err(AddressTargetError::NotFound(normalized))
        }
        Err(err) => Err(AddressTargetError::Io {
            path: normalized,
            message: err.to_string(),
        }),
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

    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));

    Ok(entries)
}

/// Reads immediate subdirectories of `path`, excluding files and sorting case-insensitively.
pub fn read_subdirectories(path: &Path) -> Result<Vec<PathBuf>, String> {
    let read_dir = fs::read_dir(path)
        .map_err(|err| format!("Failed to read '{}': {}", path.display(), err))?;

    let mut dirs = Vec::new();
    for item in read_dir {
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let entry_path = entry.path();
        let is_dir = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => true,
            Ok(file_type) if file_type.is_file() => false,
            _ => fs::metadata(&entry_path)
                .map(|m| m.is_dir())
                .unwrap_or(false),
        };
        if is_dir {
            dirs.push(normalize_path(&entry_path));
        }
    }

    dirs.sort_by_cached_key(|dir| subdir_label(dir).to_lowercase());
    Ok(dirs)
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

fn subdir_label(normalized: &Path) -> String {
    if let Some(name) = normalized.file_name() {
        let name = name.to_string_lossy();
        if !name.is_empty() {
            return name.into_owned();
        }
    }
    normalized.to_string_lossy().into_owned()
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

    #[test]
    fn validate_directory_path_accepts_existing_dir_and_rejects_missing_or_file() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let sub = temp.path().join("sub");
        fs::create_dir(&sub).expect("create sub");
        let file = temp.path().join("note.txt");
        fs::write(&file, b"hello").expect("write note.txt");
        let missing = temp.path().join("missing_dir");

        let unnormalized = temp.path().join("sub").join("..").join("sub");
        assert_eq!(
            validate_directory_path(&unnormalized),
            Ok(normalize_path(&sub))
        );

        let missing_err =
            validate_directory_path(&missing).expect_err("missing directory must fail");
        assert_eq!(
            missing_err,
            AddressTargetError::NotFound(normalize_path(&missing))
        );
        assert!(missing_err.to_string().contains("Folder not found:"));

        let file_err = validate_directory_path(&file).expect_err("regular file must fail");
        assert_eq!(
            file_err,
            AddressTargetError::NotADirectory(normalize_path(&file))
        );
        assert!(file_err.to_string().contains("Path is not a folder:"));
    }

    #[test]
    fn read_subdirectories_excludes_files_and_sorts_case_insensitively() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        fs::create_dir(temp.path().join("z_dir")).expect("create z_dir");
        fs::create_dir(temp.path().join("B_dir")).expect("create B_dir");
        fs::create_dir(temp.path().join("a_dir")).expect("create a_dir");
        fs::write(temp.path().join("file.txt"), b"ignore me").expect("write file.txt");

        let dirs = read_subdirectories(temp.path()).expect("read_subdirectories should succeed");
        let names: Vec<String> = dirs.iter().map(|p| subdir_label(p)).collect();
        assert_eq!(names, vec!["a_dir", "B_dir", "z_dir"]);

        let missing = read_subdirectories(&temp.path().join("does_not_exist"));
        assert!(missing.is_err());
    }
}
