mod recycle_bin;

pub use recycle_bin::{TrashOutcome, trash_entry};

use crate::model::FileEntry;
use crate::path::{normalize_path, paths_equal};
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

/// Validation errors for user-entered file and folder names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileNameError {
    Empty,
    InvalidName,
    ContainsPathSeparator,
    InvalidCharacter(char),
    TrailingDot,
    ReservedName(String),
}

impl fmt::Display for FileNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "Name cannot be empty."),
            Self::InvalidName => write!(f, "Name cannot be '.' or '..'."),
            Self::ContainsPathSeparator => write!(f, "Name cannot contain '/' or '\\'."),
            Self::InvalidCharacter(ch) if ch.is_control() => {
                write!(f, "Name cannot contain control characters.")
            }
            Self::InvalidCharacter(ch) => write!(f, "Name cannot contain '{ch}'."),
            Self::TrailingDot => write!(f, "Name cannot end with a period."),
            Self::ReservedName(name) => {
                write!(f, "'{name}' is a reserved system name on Windows.")
            }
        }
    }
}

impl std::error::Error for FileNameError {}

/// Errors returned when performing filesystem operations (create, rename, copy, move, trash).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsOpError {
    InvalidName(FileNameError),
    AlreadyExists(String),
    NotFound(PathBuf),
    DestinationInsideSource(PathBuf),
    PermissionDenied(String),
    Unsupported(String),
    Io(String),
}

impl fmt::Display for FsOpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(err) => write!(f, "{err}"),
            Self::AlreadyExists(name) => write!(f, "An item named \"{name}\" already exists."),
            Self::NotFound(path) => write!(f, "Item not found: {}", path.display()),
            Self::DestinationInsideSource(path) => write!(
                f,
                "Cannot copy or move \"{}\" into itself or one of its subfolders.",
                subdir_label(path)
            ),
            Self::PermissionDenied(msg) => write!(f, "Permission denied: {msg}"),
            Self::Unsupported(msg) => write!(f, "{msg}"),
            Self::Io(msg) => write!(f, "Operation failed: {msg}"),
        }
    }
}

impl std::error::Error for FsOpError {}

/// Outcome of a move operation (`Ctrl+X` + `Ctrl+V`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveOutcome {
    /// Entry was moved to the returned destination path.
    Moved(PathBuf),
    /// Source was already inside the destination directory; no filesystem change was needed.
    NoOp(PathBuf),
}

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validates a single file or folder name against cross-platform and Windows naming rules.
///
/// Trims leading and trailing whitespace before validating. Rejects empty strings, `.` / `..`,
/// path separators, Windows-forbidden characters, ASCII control characters, trailing periods,
/// and Windows reserved device names (e.g., `CON`, `NUL`, `COM1`, including forms like `con.txt`).
pub fn validate_entry_name(raw: &str) -> Result<&str, FileNameError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FileNameError::Empty);
    }
    if trimmed == "." || trimmed == ".." {
        return Err(FileNameError::InvalidName);
    }
    for ch in trimmed.chars() {
        if ch == '/' || ch == '\\' {
            return Err(FileNameError::ContainsPathSeparator);
        }
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
            return Err(FileNameError::InvalidCharacter(ch));
        }
    }
    if trimmed.ends_with('.') {
        return Err(FileNameError::TrailingDot);
    }

    let device_stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches(' ');
    if WINDOWS_RESERVED_NAMES
        .iter()
        .any(|reserved| device_stem.eq_ignore_ascii_case(reserved))
    {
        return Err(FileNameError::ReservedName(device_stem.to_string()));
    }

    Ok(trimmed)
}

/// Creates a new subdirectory inside `parent_dir` after validating `raw_name`.
pub fn create_directory(parent_dir: &Path, raw_name: &str) -> Result<PathBuf, FsOpError> {
    let name = validate_entry_name(raw_name).map_err(FsOpError::InvalidName)?;
    let target = normalize_path(&parent_dir.join(name));
    fs::create_dir(&target).map_err(|err| map_fs_error(&err, name, &target))?;
    Ok(target)
}

/// Renames `source_path` in place to `raw_new_name`.
///
/// Returns `Ok(None)` when the validated name is identical to the existing entry name.
/// Rejects collisions with existing sibling entries without overwriting them, while still
/// allowing case-only renames on case-insensitive filesystems (e.g., Windows NTFS).
pub fn rename_entry(source_path: &Path, raw_new_name: &str) -> Result<Option<PathBuf>, FsOpError> {
    let new_name = validate_entry_name(raw_new_name).map_err(FsOpError::InvalidName)?;
    let normalized_source = normalize_path(source_path);
    let Some(parent) = normalized_source.parent() else {
        return Err(FsOpError::Io("Cannot rename a root path.".to_string()));
    };
    if normalized_source
        .file_name()
        .is_some_and(|old| old == new_name)
    {
        return Ok(None);
    }

    let target = normalize_path(&parent.join(new_name));
    if !paths_equal(&normalized_source, &target) && fs::symlink_metadata(&target).is_ok() {
        return Err(FsOpError::AlreadyExists(new_name.to_string()));
    }

    fs::rename(&normalized_source, &target)
        .map_err(|err| map_fs_error(&err, new_name, &normalized_source))?;
    Ok(Some(target))
}

/// Generates a non-colliding duplicate path inside `dir` for same-folder copy operations.
///
/// Produces `name - Copy.ext`, `name - Copy (2).ext`, etc. for files with extensions,
/// and `name - Copy`, `name - Copy (2)`, etc. for directories or extensionless/dotfile names.
pub fn next_duplicate_path(dir: &Path, original_name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = split_name_for_duplicate(original_name, is_dir);
    for index in 1u32.. {
        let candidate_name = if index == 1 {
            format!("{stem} - Copy{ext}")
        } else {
            format!("{stem} - Copy ({index}){ext}")
        };
        let candidate = normalize_path(&dir.join(&candidate_name));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    unreachable!("unbounded range exhausted")
}

/// Copies a file or directory `source` into `dest_dir`.
///
/// - When `dest_dir` is the same directory as `source`'s parent, automatically picks a unique
///   duplicate name via [`next_duplicate_path`].
/// - When pasting into a different directory where an item with the same name already exists,
///   returns [`FsOpError::AlreadyExists`] without overwriting.
/// - Rejects copying a directory into itself or any of its descendants.
pub fn copy_entry(source: &Path, dest_dir: &Path) -> Result<PathBuf, FsOpError> {
    copy_entry_with(source, dest_dir, |src, dst| fs::copy(src, dst))
}

/// Moves a file or directory `source` into `dest_dir`.
///
/// - Moving into `source`'s current parent directory returns [`MoveOutcome::NoOp`] without
///   touching the filesystem.
/// - Rejects collisions in `dest_dir` with [`FsOpError::AlreadyExists`] without overwriting,
///   and rejects moving a directory into itself or any of its descendants.
/// - Falls back to recursive copy + remove source when moving across volumes/drives.
pub fn move_entry(source: &Path, dest_dir: &Path) -> Result<MoveOutcome, FsOpError> {
    move_entry_with(
        source,
        dest_dir,
        |src, dst| fs::rename(src, dst),
        |src, dst| fs::copy(src, dst),
    )
}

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

struct PreparedTransfer {
    source: PathBuf,
    dest_dir: PathBuf,
    source_meta: fs::Metadata,
    file_name: std::ffi::OsString,
    name: String,
}

fn prepare_transfer(
    source: &Path,
    dest_dir: &Path,
    verb: &str,
) -> Result<PreparedTransfer, FsOpError> {
    let normalized_source = normalize_path(source);
    let normalized_dest_dir = normalize_path(dest_dir);

    let source_meta = fs::symlink_metadata(&normalized_source)
        .map_err(|err| map_fs_error(&err, &subdir_label(&normalized_source), &normalized_source))?;
    let Some(file_name) = normalized_source.file_name().map(ToOwned::to_owned) else {
        return Err(FsOpError::Io(format!("Cannot {verb} a root path.")));
    };
    let name = file_name.to_string_lossy().into_owned();

    let dest_meta = fs::metadata(&normalized_dest_dir)
        .map_err(|err| map_fs_error(&err, &name, &normalized_dest_dir))?;
    if !dest_meta.is_dir() {
        return Err(FsOpError::Io(format!(
            "Destination is not a folder: {}",
            normalized_dest_dir.display()
        )));
    }

    Ok(PreparedTransfer {
        source: normalized_source,
        dest_dir: normalized_dest_dir,
        source_meta,
        file_name,
        name,
    })
}

fn copy_entry_with<FCopy>(
    source: &Path,
    dest_dir: &Path,
    mut copy_file: FCopy,
) -> Result<PathBuf, FsOpError>
where
    FCopy: FnMut(&Path, &Path) -> io::Result<u64>,
{
    let transfer = prepare_transfer(source, dest_dir, "copy")?;

    if transfer.source_meta.file_type().is_symlink() {
        return Err(FsOpError::Unsupported(format!(
            "Copying symbolic links or junctions is not supported: \"{}\".",
            transfer.name
        )));
    }

    let is_dir = transfer.source_meta.is_dir();
    if is_dir && is_same_or_descendant(&transfer.source, &transfer.dest_dir) {
        return Err(FsOpError::DestinationInsideSource(transfer.source));
    }

    let same_parent = transfer
        .source
        .parent()
        .is_some_and(|parent| paths_equal(parent, &transfer.dest_dir));
    let target = if same_parent {
        next_duplicate_path(&transfer.dest_dir, &transfer.name, is_dir)
    } else {
        let candidate = normalize_path(&transfer.dest_dir.join(&transfer.file_name));
        if fs::symlink_metadata(&candidate).is_ok() {
            return Err(FsOpError::AlreadyExists(transfer.name));
        }
        candidate
    };

    if is_dir {
        if let Err(err) = copy_dir_recursive(&transfer.source, &target, &mut copy_file) {
            if let Err(cleanup_err) = fs::remove_dir_all(&target) {
                tracing::warn!(
                    path = %target.display(),
                    error = %cleanup_err,
                    "Failed to clean up partial copied directory"
                );
            }
            return Err(err);
        }
    } else {
        copy_file(&transfer.source, &target)
            .map_err(|err| map_fs_error(&err, &transfer.name, &target))?;
    }

    Ok(target)
}

fn move_entry_with<FRename, FCopy>(
    source: &Path,
    dest_dir: &Path,
    rename: FRename,
    mut copy_file: FCopy,
) -> Result<MoveOutcome, FsOpError>
where
    FRename: FnOnce(&Path, &Path) -> io::Result<()>,
    FCopy: FnMut(&Path, &Path) -> io::Result<u64>,
{
    let transfer = prepare_transfer(source, dest_dir, "move")?;

    if transfer
        .source
        .parent()
        .is_some_and(|parent| paths_equal(parent, &transfer.dest_dir))
    {
        return Ok(MoveOutcome::NoOp(transfer.source));
    }

    if transfer.source_meta.is_dir() && is_same_or_descendant(&transfer.source, &transfer.dest_dir)
    {
        return Err(FsOpError::DestinationInsideSource(transfer.source));
    }

    let target = normalize_path(&transfer.dest_dir.join(&transfer.file_name));
    if fs::symlink_metadata(&target).is_ok() {
        return Err(FsOpError::AlreadyExists(transfer.name));
    }

    match rename(&transfer.source, &target) {
        Ok(()) => Ok(MoveOutcome::Moved(target)),
        Err(err) if is_cross_device_error(&err) => {
            move_entry_via_copy_delete(
                &transfer.source,
                &target,
                &transfer.source_meta,
                &transfer.name,
                &mut copy_file,
            )?;
            Ok(MoveOutcome::Moved(target))
        }
        Err(err) => Err(map_fs_error(&err, &transfer.name, &transfer.source)),
    }
}

fn move_entry_via_copy_delete(
    source: &Path,
    target: &Path,
    source_meta: &fs::Metadata,
    name: &str,
    copy_file: &mut impl FnMut(&Path, &Path) -> io::Result<u64>,
) -> Result<(), FsOpError> {
    if source_meta.file_type().is_symlink() {
        return Err(FsOpError::Unsupported(format!(
            "Moving symbolic links or junctions across drives is not supported: \"{name}\"."
        )));
    }

    if source_meta.is_dir() {
        if let Err(err) = copy_dir_recursive(source, target, copy_file) {
            if let Err(cleanup_err) = fs::remove_dir_all(target) {
                tracing::warn!(
                    path = %target.display(),
                    error = %cleanup_err,
                    "Failed to clean up partial moved directory"
                );
            }
            return Err(err);
        }
        fs::remove_dir_all(source).map_err(|err| map_fs_error(&err, name, source))?;
    } else {
        if let Err(err) = copy_file(source, target) {
            if let Err(cleanup_err) = fs::remove_file(target)
                && cleanup_err.kind() != io::ErrorKind::NotFound
            {
                tracing::warn!(
                    path = %target.display(),
                    error = %cleanup_err,
                    "Failed to clean up partial moved file"
                );
            }
            return Err(map_fs_error(&err, name, target));
        }
        fs::remove_file(source).map_err(|err| map_fs_error(&err, name, source))?;
    }
    Ok(())
}

fn copy_dir_recursive(
    source: &Path,
    target: &Path,
    copy_file: &mut impl FnMut(&Path, &Path) -> io::Result<u64>,
) -> Result<(), FsOpError> {
    let target_name = subdir_label(target);
    fs::create_dir(target).map_err(|err| map_fs_error(&err, &target_name, target))?;

    let read_dir =
        fs::read_dir(source).map_err(|err| map_fs_error(&err, &subdir_label(source), source))?;
    for item in read_dir {
        let entry = item.map_err(|err| map_fs_error(&err, &subdir_label(source), source))?;
        let child_source = entry.path();
        let child_name = entry.file_name().to_string_lossy().into_owned();
        let child_target = target.join(entry.file_name());
        let child_meta = fs::symlink_metadata(&child_source)
            .map_err(|err| map_fs_error(&err, &child_name, &child_source))?;

        if child_meta.file_type().is_symlink() {
            return Err(FsOpError::Unsupported(format!(
                "Copying symbolic links or junctions is not supported: \"{child_name}\"."
            )));
        }

        if child_meta.is_dir() {
            copy_dir_recursive(&child_source, &child_target, copy_file)?;
        } else {
            copy_file(&child_source, &child_target)
                .map_err(|err| map_fs_error(&err, &child_name, &child_target))?;
        }
    }
    Ok(())
}

fn is_same_or_descendant(ancestor: &Path, candidate: &Path) -> bool {
    if paths_equal(ancestor, candidate) {
        return true;
    }
    candidate
        .ancestors()
        .skip(1)
        .any(|parent| paths_equal(ancestor, parent))
}

fn is_cross_device_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::CrossesDevices || err.raw_os_error() == Some(17)
}

fn split_name_for_duplicate(original_name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (original_name, "");
    }
    match original_name.rfind('.') {
        Some(dot_idx) if dot_idx > 0 => (&original_name[..dot_idx], &original_name[dot_idx..]),
        _ => (original_name, ""),
    }
}

fn map_fs_error(err: &io::Error, name: &str, path: &Path) -> FsOpError {
    match err.kind() {
        io::ErrorKind::AlreadyExists => FsOpError::AlreadyExists(name.to_string()),
        io::ErrorKind::NotFound => FsOpError::NotFound(path.to_path_buf()),
        io::ErrorKind::PermissionDenied => FsOpError::PermissionDenied(err.to_string()),
        _ => FsOpError::Io(err.to_string()),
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

    #[test]
    fn validate_entry_name_accepts_valid_and_rejects_invalid_or_reserved_names() {
        assert_eq!(validate_entry_name("Documents"), Ok("Documents"));
        assert_eq!(validate_entry_name("  議事録_2026  "), Ok("議事録_2026"));
        assert_eq!(validate_entry_name(".gitignore"), Ok(".gitignore"));
        assert_eq!(validate_entry_name("report.v1.pdf"), Ok("report.v1.pdf"));
        assert_eq!(validate_entry_name("console.txt"), Ok("console.txt"));

        assert_eq!(validate_entry_name(""), Err(FileNameError::Empty));
        assert_eq!(validate_entry_name("   \t  "), Err(FileNameError::Empty));
        assert_eq!(validate_entry_name("."), Err(FileNameError::InvalidName));
        assert_eq!(validate_entry_name(".."), Err(FileNameError::InvalidName));
        assert_eq!(
            validate_entry_name("a/b"),
            Err(FileNameError::ContainsPathSeparator)
        );
        assert_eq!(
            validate_entry_name(r"a\b"),
            Err(FileNameError::ContainsPathSeparator)
        );
        for bad in ['<', '>', ':', '"', '|', '?', '*'] {
            assert_eq!(
                validate_entry_name(&format!("bad{bad}name")),
                Err(FileNameError::InvalidCharacter(bad))
            );
        }
        assert_eq!(
            validate_entry_name("bad\x01name"),
            Err(FileNameError::InvalidCharacter('\x01'))
        );
        assert_eq!(
            validate_entry_name("trailing."),
            Err(FileNameError::TrailingDot)
        );
        assert_eq!(
            validate_entry_name("CON"),
            Err(FileNameError::ReservedName("CON".to_string()))
        );
        assert_eq!(
            validate_entry_name("nul.txt"),
            Err(FileNameError::ReservedName("nul".to_string()))
        );
        assert_eq!(
            validate_entry_name("com1.log"),
            Err(FileNameError::ReservedName("com1".to_string()))
        );
        assert_eq!(
            validate_entry_name("LPT9 .txt"),
            Err(FileNameError::ReservedName("LPT9".to_string()))
        );
    }

    #[test]
    fn create_directory_creates_folder_and_reports_duplicates_and_errors() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let created = create_directory(temp.path(), "  新しいフォルダ  ")
            .expect("create_directory should succeed");
        assert!(created.is_dir());
        assert_eq!(
            created.file_name().and_then(|n| n.to_str()),
            Some("新しいフォルダ")
        );

        let dup = create_directory(temp.path(), "新しいフォルダ")
            .expect_err("duplicate directory must fail");
        assert_eq!(dup, FsOpError::AlreadyExists("新しいフォルダ".to_string()));
        assert!(dup.to_string().contains("already exists"));

        let invalid = create_directory(temp.path(), "bad:name").expect_err("invalid name");
        assert_eq!(
            invalid,
            FsOpError::InvalidName(FileNameError::InvalidCharacter(':'))
        );

        let missing_parent = create_directory(&temp.path().join("no_such_parent"), "child")
            .expect_err("missing parent must fail");
        assert!(matches!(missing_parent, FsOpError::NotFound(_)));
    }

    #[test]
    fn rename_entry_renames_entries_protects_duplicates_and_supports_case_only_rename() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let file_a = temp.path().join("alpha.txt");
        let file_b = temp.path().join("beta.txt");
        let folder = temp.path().join("old_dir");
        fs::write(&file_a, b"aaa").expect("write alpha.txt");
        fs::write(&file_b, b"bbb").expect("write beta.txt");
        fs::create_dir(&folder).expect("create old_dir");

        // Unchanged name is a no-op returning Ok(None).
        assert_eq!(rename_entry(&file_a, "alpha.txt"), Ok(None));

        // Duplicate target must fail WITHOUT overwriting beta.txt.
        let dup = rename_entry(&file_a, "beta.txt").expect_err("duplicate rename must fail");
        assert_eq!(dup, FsOpError::AlreadyExists("beta.txt".to_string()));
        assert_eq!(fs::read(&file_a).expect("alpha intact"), b"aaa");
        assert_eq!(fs::read(&file_b).expect("beta intact"), b"bbb");

        // Standard file rename succeeds.
        let renamed_file = rename_entry(&file_a, "gamma.txt")
            .expect("rename file")
            .expect("new path");
        assert!(renamed_file.is_file());
        assert!(!file_a.exists());
        assert_eq!(fs::read(&renamed_file).expect("read gamma"), b"aaa");

        // Standard folder rename succeeds.
        let renamed_dir = rename_entry(&folder, "new_dir")
            .expect("rename folder")
            .expect("new dir path");
        assert!(renamed_dir.is_dir());
        assert!(!folder.exists());

        // Case-only rename succeeds on Windows (and POSIX).
        let case_renamed = rename_entry(&renamed_file, "GAMMA.txt")
            .expect("case-only rename should succeed")
            .expect("case-only new path");
        assert_eq!(
            case_renamed.file_name().and_then(|n| n.to_str()),
            Some("GAMMA.txt")
        );
        assert_eq!(fs::read(&case_renamed).expect("read GAMMA"), b"aaa");

        // Missing source fails with NotFound.
        let missing = rename_entry(&temp.path().join("ghost.txt"), "renamed.txt")
            .expect_err("missing source must fail");
        assert!(matches!(missing, FsOpError::NotFound(_)));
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

    #[test]
    fn next_duplicate_path_increments_suffix_for_files_dotfiles_and_dirs() {
        let temp = TempDir::new().expect("temp dir");
        fs::write(temp.path().join("report.pdf"), b"v1").expect("write report");

        let copy1 = next_duplicate_path(temp.path(), "report.pdf", false);
        assert_eq!(
            copy1,
            normalize_path(&temp.path().join("report - Copy.pdf"))
        );
        fs::write(&copy1, b"v2").expect("write copy1");

        let copy2 = next_duplicate_path(temp.path(), "report.pdf", false);
        assert_eq!(
            copy2,
            normalize_path(&temp.path().join("report - Copy (2).pdf"))
        );

        // Dotfile and directory preserve full name as stem.
        let dot_copy = next_duplicate_path(temp.path(), ".gitignore", false);
        assert_eq!(
            dot_copy,
            normalize_path(&temp.path().join(".gitignore - Copy"))
        );
        let dir_copy = next_duplicate_path(temp.path(), "v1.0", true);
        assert_eq!(dir_copy, normalize_path(&temp.path().join("v1.0 - Copy")));
    }

    #[test]
    fn copy_entry_copies_file_directory_and_auto_duplicates_in_same_folder() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        // Single file copy to another folder.
        let file = src_dir.join("notes.txt");
        fs::write(&file, b"hello").expect("write notes");
        let copied = copy_entry(&file, &dst_dir).expect("copy to dst");
        assert_eq!(copied, normalize_path(&dst_dir.join("notes.txt")));
        assert_eq!(fs::read(&copied).expect("read copied"), b"hello");
        assert!(file.exists(), "source must remain after copy");

        // Same-folder copy generates unique duplicate name.
        let dup1 = copy_entry(&file, &src_dir).expect("same-folder copy 1");
        assert_eq!(dup1, normalize_path(&src_dir.join("notes - Copy.txt")));
        let dup2 = copy_entry(&file, &src_dir).expect("same-folder copy 2");
        assert_eq!(dup2, normalize_path(&src_dir.join("notes - Copy (2).txt")));

        // Recursive directory copy.
        let nested_src = src_dir.join("project");
        fs::create_dir_all(nested_src.join("sub")).expect("create nested");
        fs::write(nested_src.join("sub").join("data.bin"), b"12345").expect("write data");
        let copied_dir = copy_entry(&nested_src, &dst_dir).expect("copy dir");
        assert_eq!(copied_dir, normalize_path(&dst_dir.join("project")));
        assert_eq!(
            fs::read(copied_dir.join("sub").join("data.bin")).expect("read nested"),
            b"12345"
        );
    }

    #[test]
    fn copy_entry_rejects_cross_folder_collision_missing_source_and_self_descendant() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        let src_file = src_dir.join("doc.txt");
        let dst_file = dst_dir.join("doc.txt");
        fs::write(&src_file, b"new").expect("write src");
        fs::write(&dst_file, b"existing").expect("write dst");

        let collision = copy_entry(&src_file, &dst_dir).expect_err("must reject collision");
        assert!(matches!(collision, FsOpError::AlreadyExists(ref n) if n == "doc.txt"));
        assert_eq!(
            fs::read(&dst_file).expect("read existing"),
            b"existing",
            "existing destination must not be overwritten"
        );

        let missing = copy_entry(&src_dir.join("missing.txt"), &dst_dir).expect_err("missing");
        assert!(matches!(missing, FsOpError::NotFound(_)));

        let folder = src_dir.join("tree");
        let child = folder.join("child");
        fs::create_dir_all(&child).expect("create child");
        let self_copy = copy_entry(&folder, &folder).expect_err("copy into self");
        assert!(matches!(self_copy, FsOpError::DestinationInsideSource(_)));
        let desc_copy = copy_entry(&folder, &child).expect_err("copy into descendant");
        assert!(matches!(desc_copy, FsOpError::DestinationInsideSource(_)));
    }

    #[test]
    fn move_entry_moves_handles_noop_and_collision() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        let file = src_dir.join("item.txt");
        fs::write(&file, b"payload").expect("write file");

        // Moving into same parent is a no-op.
        let noop = move_entry(&file, &src_dir).expect("same-folder move");
        assert_eq!(noop, MoveOutcome::NoOp(normalize_path(&file)));
        assert!(file.exists());

        // Moving to another folder succeeds and removes source.
        let moved = move_entry(&file, &dst_dir).expect("move to dst");
        assert_eq!(
            moved,
            MoveOutcome::Moved(normalize_path(&dst_dir.join("item.txt")))
        );
        assert!(!file.exists());
        assert_eq!(
            fs::read(dst_dir.join("item.txt")).expect("read moved"),
            b"payload"
        );

        // Collision rejects without overwriting.
        let another = src_dir.join("item.txt");
        fs::write(&another, b"other").expect("write another");
        let collision = move_entry(&another, &dst_dir).expect_err("collision");
        assert!(matches!(collision, FsOpError::AlreadyExists(ref n) if n == "item.txt"));
        assert!(another.exists());
        assert_eq!(
            fs::read(dst_dir.join("item.txt")).expect("read dst"),
            b"payload"
        );
    }

    #[test]
    fn trash_entry_returns_not_found_for_missing_path() {
        let temp = TempDir::new().expect("temp dir");
        let err = trash_entry(&temp.path().join("does_not_exist.txt")).expect_err("not found");
        assert!(matches!(err, FsOpError::NotFound(_)));
    }

    #[test]
    fn copy_and_move_reject_invalid_destinations_self_descendants_roots_and_missing_sources() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        let file = src_dir.join("a.txt");
        let not_a_dir = dst_dir.join("file_dest.txt");
        fs::write(&file, b"hello").expect("write a.txt");
        fs::write(&not_a_dir, b"dest").expect("write file_dest.txt");

        // Destination must be an existing directory.
        let copy_not_dir = copy_entry(&file, &not_a_dir).expect_err("dest is file");
        assert!(copy_not_dir.to_string().contains("not a folder"));
        let move_not_dir = move_entry(&file, &not_a_dir).expect_err("dest is file");
        assert!(move_not_dir.to_string().contains("not a folder"));

        // Moving directory into itself or a descendant is rejected with a clear message.
        let folder = src_dir.join("nested");
        let child = folder.join("child");
        fs::create_dir_all(&child).expect("create nested");
        let move_self = move_entry(&folder, &folder).expect_err("move into self");
        assert_eq!(
            move_self,
            FsOpError::DestinationInsideSource(normalize_path(&folder))
        );
        assert_eq!(
            move_self.to_string(),
            "Cannot copy or move \"nested\" into itself or one of its subfolders."
        );
        let move_desc = move_entry(&folder, &child).expect_err("move into child");
        assert_eq!(
            move_desc,
            FsOpError::DestinationInsideSource(normalize_path(&folder))
        );

        // Root paths cannot be copied, moved, or renamed.
        let root_path = if cfg!(windows) {
            Path::new(r"C:\")
        } else {
            Path::new("/")
        };
        let copy_root = copy_entry(root_path, &dst_dir).expect_err("copy root");
        assert_eq!(
            copy_root,
            FsOpError::Io("Cannot copy a root path.".to_string())
        );
        let move_root = move_entry(root_path, &dst_dir).expect_err("move root");
        assert_eq!(
            move_root,
            FsOpError::Io("Cannot move a root path.".to_string())
        );
        let rename_root = rename_entry(root_path, "new_name").expect_err("rename root");
        assert_eq!(
            rename_root,
            FsOpError::Io("Cannot rename a root path.".to_string())
        );

        // Missing source on move returns NotFound with the normalized path.
        let missing_src = src_dir.join("missing_move.txt");
        let move_missing = move_entry(&missing_src, &dst_dir).expect_err("move missing");
        assert_eq!(
            move_missing,
            FsOpError::NotFound(normalize_path(&missing_src))
        );
        assert!(move_missing.to_string().contains("Item not found:"));
    }

    #[test]
    fn copy_entry_cleans_up_partial_directory_on_copy_failure() {
        let temp = TempDir::new().expect("temp dir");
        let src_tree = temp.path().join("src").join("project");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(src_tree.join("sub")).expect("create src tree");
        fs::create_dir_all(&dst_dir).expect("create dst");
        fs::write(src_tree.join("ok.txt"), b"copied first").expect("write ok.txt");
        fs::write(src_tree.join("sub").join("fail.txt"), b"boom").expect("write fail.txt");

        let err = copy_entry_with(&src_tree, &dst_dir, |src, dst| {
            if src.file_name().is_some_and(|name| name == "fail.txt") {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "simulated read error",
                ))
            } else {
                fs::copy(src, dst)
            }
        })
        .expect_err("partial directory copy failure must return Err");

        assert!(matches!(err, FsOpError::PermissionDenied(_)));
        assert!(err.to_string().contains("Permission denied:"));
        assert!(
            !dst_dir.join("project").exists(),
            "partial copied directory must be cleaned up on failure"
        );
        assert!(
            src_tree.join("ok.txt").is_file() && src_tree.join("sub").join("fail.txt").is_file(),
            "source directory must remain intact"
        );
    }

    #[test]
    fn move_entry_falls_back_to_copy_delete_on_cross_device_rename() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        // Directory cross-device move via CrossesDevices.
        let folder = src_dir.join("moved_dir");
        fs::create_dir_all(folder.join("inner")).expect("create folder");
        fs::write(folder.join("inner").join("a.txt"), b"ok").expect("write a.txt");
        let moved_dir = move_entry_with(
            &folder,
            &dst_dir,
            |_, _| Err(io::Error::from(io::ErrorKind::CrossesDevices)),
            |src, dst| fs::copy(src, dst),
        )
        .expect("cross-device directory move should succeed");
        assert_eq!(
            moved_dir,
            MoveOutcome::Moved(normalize_path(&dst_dir.join("moved_dir")))
        );
        assert!(!folder.exists());
        assert_eq!(
            fs::read(dst_dir.join("moved_dir").join("inner").join("a.txt")).expect("read moved"),
            b"ok"
        );

        // Single-file cross-device move via Windows ERROR_NOT_SAME_DEVICE (17).
        let file = src_dir.join("single.bin");
        fs::write(&file, b"xyz").expect("write single.bin");
        let moved_file = move_entry_with(
            &file,
            &dst_dir,
            |_, _| Err(io::Error::from_raw_os_error(17)),
            |src, dst| fs::copy(src, dst),
        )
        .expect("cross-device file move should succeed");
        assert_eq!(
            moved_file,
            MoveOutcome::Moved(normalize_path(&dst_dir.join("single.bin")))
        );
        assert!(!file.exists());
        assert_eq!(
            fs::read(dst_dir.join("single.bin")).expect("read moved file"),
            b"xyz"
        );

        // Non-cross-device rename error does not fall back to copy+delete.
        let locked = src_dir.join("locked.txt");
        fs::write(&locked, b"keep").expect("write locked.txt");
        let mut copy_called = false;
        let denied = move_entry_with(
            &locked,
            &dst_dir,
            |_, _| Err(io::Error::new(io::ErrorKind::PermissionDenied, "in use")),
            |_, _| {
                copy_called = true;
                Ok(0)
            },
        )
        .expect_err("non-cross-device rename error must fail");
        assert!(matches!(denied, FsOpError::PermissionDenied(_)));
        assert!(!copy_called);
        assert!(locked.is_file());
        assert!(!dst_dir.join("locked.txt").exists());
    }

    #[test]
    fn move_entry_cross_device_cleans_up_partial_target_and_keeps_source_on_failure() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        // Directory partial copy failure cleans up target and keeps source intact.
        let src_tree = src_dir.join("tree");
        fs::create_dir_all(src_tree.join("sub")).expect("create tree");
        fs::write(src_tree.join("first.txt"), b"1").expect("write first.txt");
        fs::write(src_tree.join("sub").join("second.txt"), b"2").expect("write second.txt");
        let dir_err = move_entry_with(
            &src_tree,
            &dst_dir,
            |_, _| Err(io::Error::from(io::ErrorKind::CrossesDevices)),
            |src, dst| {
                if src.file_name().is_some_and(|name| name == "second.txt") {
                    Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
                } else {
                    fs::copy(src, dst)
                }
            },
        )
        .expect_err("cross-device partial dir copy failure must return Err");
        assert!(matches!(dir_err, FsOpError::PermissionDenied(_)));
        assert!(!dst_dir.join("tree").exists());
        assert!(src_tree.join("first.txt").is_file());
        assert!(src_tree.join("sub").join("second.txt").is_file());

        // Single-file partial copy failure cleans up partial target file and keeps source intact.
        let src_file = src_dir.join("partial.bin");
        fs::write(&src_file, b"full-content").expect("write partial.bin");
        let file_err = move_entry_with(
            &src_file,
            &dst_dir,
            |_, _| Err(io::Error::from(io::ErrorKind::CrossesDevices)),
            |_, dst| {
                fs::write(dst, b"half")?;
                Err(io::Error::other("disk full"))
            },
        )
        .expect_err("cross-device partial file copy failure must return Err");
        assert!(matches!(file_err, FsOpError::Io(ref msg) if msg.contains("disk full")));
        assert!(!dst_dir.join("partial.bin").exists());
        assert_eq!(fs::read(&src_file).expect("source intact"), b"full-content");
    }

    #[test]
    fn copy_and_move_handle_directory_move_empty_subdirs_extensionless_and_unnormalized_paths() {
        let temp = TempDir::new().expect("temp dir");
        let src_dir = temp.path().join("src");
        let dst_dir = temp.path().join("dst");
        fs::create_dir_all(&src_dir).expect("create src");
        fs::create_dir_all(&dst_dir).expect("create dst");

        // Extensionless file duplicate naming.
        let makefile = src_dir.join("Makefile");
        fs::write(&makefile, b"all:").expect("write Makefile");
        assert_eq!(
            next_duplicate_path(&src_dir, "Makefile", false),
            normalize_path(&src_dir.join("Makefile - Copy"))
        );

        // Unnormalized `..` source path resolves to same parent (copy duplicates, move is NoOp).
        let dummy_sub = src_dir.join("sub");
        fs::create_dir(&dummy_sub).expect("create sub");
        let unnormalized = dummy_sub.join("..").join("Makefile");
        let dup = copy_entry(&unnormalized, &src_dir).expect("unnormalized same-parent copy");
        assert_eq!(dup, normalize_path(&src_dir.join("Makefile - Copy")));
        let noop = move_entry(&unnormalized, &src_dir).expect("unnormalized same-parent move");
        assert_eq!(noop, MoveOutcome::NoOp(normalize_path(&makefile)));

        // Recursive copy preserves empty subdirectories.
        let tree = src_dir.join("tree");
        let empty_child = tree.join("empty_dir");
        fs::create_dir_all(&empty_child).expect("create empty_dir");
        let copied_tree = copy_entry(&tree, &dst_dir).expect("copy tree with empty subdir");
        assert!(copied_tree.join("empty_dir").is_dir());

        // Public `move_entry` on a directory succeeds and rejects collision on existing dir.
        let move_collision = move_entry(&tree, &dst_dir).expect_err("dir collision");
        assert!(matches!(move_collision, FsOpError::AlreadyExists(ref n) if n == "tree"));
        assert!(tree.is_dir(), "source dir must remain on collision");

        let movable_dir = src_dir.join("move_me");
        fs::create_dir_all(movable_dir.join("inner")).expect("create move_me");
        fs::write(movable_dir.join("inner").join("k.txt"), b"v").expect("write k.txt");
        let moved = move_entry(&movable_dir, &dst_dir).expect("move directory");
        assert_eq!(
            moved,
            MoveOutcome::Moved(normalize_path(&dst_dir.join("move_me")))
        );
        assert!(!movable_dir.exists());
        assert_eq!(
            fs::read(dst_dir.join("move_me").join("inner").join("k.txt")).expect("read moved"),
            b"v"
        );

        // Windows NTFS case-insensitive collision must reject without overwriting.
        #[cfg(windows)]
        {
            let upper = src_dir.join("Report.txt");
            let lower = dst_dir.join("report.txt");
            fs::write(&upper, b"upper").expect("write Report.txt");
            fs::write(&lower, b"lower").expect("write report.txt");
            let copy_ci = copy_entry(&upper, &dst_dir).expect_err("case-insensitive copy conflict");
            assert!(matches!(copy_ci, FsOpError::AlreadyExists(_)));
            let move_ci = move_entry(&upper, &dst_dir).expect_err("case-insensitive move conflict");
            assert!(matches!(move_ci, FsOpError::AlreadyExists(_)));
            assert_eq!(
                fs::read(&lower).expect("read lower"),
                b"lower",
                "existing case-differing file must not be overwritten"
            );
        }
    }
}
