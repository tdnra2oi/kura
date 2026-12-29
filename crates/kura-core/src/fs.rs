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
        let Ok(entry) = item else {
            continue;
        };

        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let metadata = fs::metadata(&entry_path).ok();
        let is_dir = metadata.as_ref().map_or_else(
            || entry.file_type().is_ok_and(|t| t.is_dir()),
            std::fs::Metadata::is_dir,
        );
        let size = if is_dir {
            0
        } else {
            metadata.as_ref().map_or(0, std::fs::Metadata::len)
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
        let Ok(entry) = item else {
            continue;
        };
        let entry_path = entry.path();
        let is_dir = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => true,
            Ok(file_type) if file_type.is_file() => false,
            _ => fs::metadata(&entry_path).is_ok_and(|m| m.is_dir()),
        };
        if is_dir {
            dirs.push(normalize_path(&entry_path));
        }
    }

    dirs.sort_by_cached_key(|dir| subdir_label(dir).to_lowercase());
    Ok(dirs)
}

/// Discovers available drive roots on Windows via `GetLogicalDrives`, or `/` on non-Windows platforms.
///
/// Queries the OS logical-drive bitmask directly instead of probing each root with `Path::exists()`,
/// preventing disconnected mapped network drives from blocking the caller with SMB timeouts.
pub fn available_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        #[expect(
            unsafe_code,
            reason = "Win32 GetLogicalDrives is a stateless FFI query returning a u32 drive bitmask"
        )]
        let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        if mask == 0 {
            let err = io::Error::last_os_error();
            tracing::warn!(error = %err, "GetLogicalDrives returned 0");
            return Vec::new();
        }
        drives_from_bitmask(mask)
    }

    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

#[cfg(any(windows, test))]
fn drives_from_bitmask(mask: u32) -> Vec<PathBuf> {
    (0u8..26)
        .filter(|&bit| (mask & (1u32 << bit)) != 0)
        .map(|bit| {
            let letter = char::from(b'A' + bit);
            PathBuf::from(format!("{letter}:\\"))
        })
        .collect()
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

    #[test]
    fn drives_from_bitmask_decodes_zero_sparse_all_and_ignores_reserved_high_bits() {
        assert_eq!(drives_from_bitmask(0), Vec::<PathBuf>::new());

        // Bits 2 ('C'), 3 ('D'), and 25 ('Z').
        let sparse_mask = (1u32 << 2) | (1u32 << 3) | (1u32 << 25);
        assert_eq!(
            drives_from_bitmask(sparse_mask),
            vec![
                PathBuf::from(r"C:\"),
                PathBuf::from(r"D:\"),
                PathBuf::from(r"Z:\"),
            ]
        );

        // Reserved upper bits (26..32) must be ignored.
        let high_bits_only = 0b1111_1100_0000_0000_0000_0000_0000_0000u32;
        assert_eq!(drives_from_bitmask(high_bits_only), Vec::<PathBuf>::new());

        // All 26 drive letters plus high bits set yields exactly A:\..=Z:\.
        let all_drives = drives_from_bitmask(u32::MAX);
        assert_eq!(all_drives.len(), 26);
        assert_eq!(all_drives.first(), Some(&PathBuf::from(r"A:\")));
        assert_eq!(all_drives.last(), Some(&PathBuf::from(r"Z:\")));
    }

    #[cfg(windows)]
    #[test]
    fn available_drives_returns_valid_windows_drive_roots() {
        let drives = available_drives();
        assert!(!drives.is_empty(), "expected at least one Windows drive");
        for drive in drives {
            let text = drive.to_string_lossy();
            let bytes = text.as_bytes();
            assert_eq!(bytes.len(), 3, "unexpected drive root format: {text}");
            assert!(bytes[0].is_ascii_uppercase());
            assert_eq!(bytes[1], b':');
            assert_eq!(bytes[2], b'\\');
        }
    }
}
