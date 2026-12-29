use crate::path::normalize_path;
use std::path::PathBuf;
use std::sync::Mutex;

/// Whether clipboard files are intended to be copied or moved (cut) on paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardOperation {
    Copy,
    Cut,
}

/// File paths and intended drop effect stored in a file clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileClipboardPayload {
    pub operation: ClipboardOperation,
    pub paths: Vec<PathBuf>,
}

/// Abstraction over OS and in-memory file clipboards (`CF_HDROP` + `Preferred DropEffect`).
pub trait FileClipboard: Send + Sync {
    /// Writes `payload` (paths and Copy/Cut intent) to the clipboard.
    fn set_files(&self, payload: &FileClipboardPayload) -> Result<(), String>;

    /// Reads file paths and Copy/Cut intent from the clipboard, returning `None` if no files are present.
    fn get_files(&self) -> Result<Option<FileClipboardPayload>, String>;

    /// Clears the clipboard contents.
    fn clear(&self) -> Result<(), String>;

    /// Returns `true` when the clipboard currently contains at least one file path.
    fn has_files(&self) -> bool;

    /// Returns a monotonic change counter when supported by the backing clipboard.
    fn sequence_number(&self) -> Option<u32>;
}

/// In-memory [`FileClipboard`] implementation for deterministic unit and UI tests.
#[derive(Debug, Default)]
pub struct InMemoryClipboard {
    state: Mutex<(Option<FileClipboardPayload>, u32)>,
}

impl InMemoryClipboard {
    /// Creates an empty in-memory file clipboard.
    pub fn new() -> Self {
        Self::default()
    }
}

impl FileClipboard for InMemoryClipboard {
    fn set_files(&self, payload: &FileClipboardPayload) -> Result<(), String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "In-memory clipboard lock poisoned".to_string())?;
        guard.0 = Some(payload.clone());
        guard.1 = guard.1.wrapping_add(1);
        Ok(())
    }

    fn get_files(&self) -> Result<Option<FileClipboardPayload>, String> {
        let guard = self
            .state
            .lock()
            .map_err(|_| "In-memory clipboard lock poisoned".to_string())?;
        Ok(guard.0.clone())
    }

    fn clear(&self) -> Result<(), String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "In-memory clipboard lock poisoned".to_string())?;
        guard.0 = None;
        guard.1 = guard.1.wrapping_add(1);
        Ok(())
    }

    fn has_files(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|guard| guard.0.as_ref().is_some_and(|p| !p.paths.is_empty()))
    }

    fn sequence_number(&self) -> Option<u32> {
        self.state.lock().ok().map(|guard| guard.1)
    }
}

/// Windows OS clipboard (`CF_HDROP` + `Preferred DropEffect`) implementation.
///
/// On non-Windows platforms, falls back to an in-memory clipboard so unit tests and
/// cross-platform checks compile without platform-specific FFI.
#[derive(Debug, Default)]
pub struct OsFileClipboard {
    #[cfg(not(windows))]
    fallback: InMemoryClipboard,
}

impl OsFileClipboard {
    /// Creates a new OS-backed file clipboard handle.
    pub fn new() -> Self {
        Self::default()
    }
}

/// Size in bytes of the Win32 `DROPFILES` header (`pFiles: u32, pt: [i32; 2], fNC: i32, fWide: i32`).
const DROPFILES_HEADER_SIZE: usize = 20;

/// Encodes `paths` into a Win32 `CF_HDROP` UTF-16 `DROPFILES` payload.
///
/// Layout: 20-byte `DROPFILES` header (`pFiles = 20`, `fWide = 1`) followed by
/// NUL-terminated UTF-16LE paths and a final terminating NUL (`u16`).
pub fn encode_dropfiles_utf16(paths: &[PathBuf]) -> Vec<u8> {
    let mut wide_units: Vec<u16> = Vec::new();
    for path in paths {
        let normalized = normalize_path(path);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt as _;
            wide_units.extend(normalized.as_os_str().encode_wide());
        }
        #[cfg(not(windows))]
        {
            wide_units.extend(normalized.to_string_lossy().encode_utf16());
        }
        wide_units.push(0);
    }
    // Double-NUL terminator (even when `paths` is empty, emit at least two NUL units).
    if wide_units.is_empty() {
        wide_units.push(0);
    }
    wide_units.push(0);

    let mut bytes = Vec::with_capacity(DROPFILES_HEADER_SIZE + wide_units.len() * 2);
    bytes.extend_from_slice(&(DROPFILES_HEADER_SIZE as u32).to_le_bytes()); // pFiles
    bytes.extend_from_slice(&0i32.to_le_bytes()); // pt.x
    bytes.extend_from_slice(&0i32.to_le_bytes()); // pt.y
    bytes.extend_from_slice(&0i32.to_le_bytes()); // fNC
    bytes.extend_from_slice(&1i32.to_le_bytes()); // fWide = TRUE (UTF-16)
    for unit in wide_units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// Decodes a Win32 `CF_HDROP` `DROPFILES` payload (UTF-16 or ANSI) into normalized paths.
pub fn decode_dropfiles_bytes(bytes: &[u8]) -> Option<Vec<PathBuf>> {
    if bytes.len() < DROPFILES_HEADER_SIZE {
        return None;
    }

    let p_files = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let f_wide = i32::from_le_bytes(bytes[16..20].try_into().ok()?);
    if p_files < DROPFILES_HEADER_SIZE || p_files > bytes.len() {
        return None;
    }

    let payload = &bytes[p_files..];
    let mut paths = Vec::new();

    if f_wide != 0 {
        let (chunks, _) = payload.as_chunks::<2>();
        let mut units = Vec::with_capacity(chunks.len());
        for &[lo, hi] in chunks {
            units.push(u16::from_le_bytes([lo, hi]));
        }

        let mut start = 0;
        while start < units.len() {
            let Some(rel_end) = units[start..].iter().position(|&u| u == 0) else {
                break;
            };
            if rel_end == 0 {
                break;
            }
            let slice = &units[start..start + rel_end];
            #[cfg(windows)]
            let path = {
                use std::ffi::OsString;
                use std::os::windows::ffi::OsStringExt as _;
                PathBuf::from(OsString::from_wide(slice))
            };
            #[cfg(not(windows))]
            let path = PathBuf::from(String::from_utf16_lossy(slice));

            paths.push(normalize_path(&path));
            start += rel_end + 1;
        }
    } else {
        let mut start = 0;
        while start < payload.len() {
            let Some(rel_end) = payload[start..].iter().position(|&b| b == 0) else {
                break;
            };
            if rel_end == 0 {
                break;
            }
            let raw = String::from_utf8_lossy(&payload[start..start + rel_end]);
            paths.push(normalize_path(std::path::Path::new(raw.as_ref())));
            start += rel_end + 1;
        }
    }

    Some(paths)
}

#[cfg(windows)]
mod win32;

#[cfg(not(windows))]
impl FileClipboard for OsFileClipboard {
    fn set_files(&self, payload: &FileClipboardPayload) -> Result<(), String> {
        self.fallback.set_files(payload)
    }

    fn get_files(&self) -> Result<Option<FileClipboardPayload>, String> {
        self.fallback.get_files()
    }

    fn clear(&self) -> Result<(), String> {
        self.fallback.clear()
    }

    fn has_files(&self) -> bool {
        self.fallback.has_files()
    }

    fn sequence_number(&self) -> Option<u32> {
        self.fallback.sequence_number()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropfiles_utf16_roundtrips_single_multiple_and_unicode_paths() {
        let paths = vec![
            PathBuf::from(r"C:\work\report.pdf"),
            PathBuf::from(r"D:\資料\プロジェクト 2026\notes.md"),
        ];
        let encoded = encode_dropfiles_utf16(&paths);
        let decoded = decode_dropfiles_bytes(&encoded).expect("valid DROPFILES payload");
        assert_eq!(decoded, paths);

        let empty_encoded = encode_dropfiles_utf16(&[]);
        assert_eq!(decode_dropfiles_bytes(&empty_encoded), Some(Vec::new()));
    }

    #[test]
    fn dropfiles_decode_rejects_truncated_and_invalid_offsets() {
        assert_eq!(decode_dropfiles_bytes(&[]), None);
        assert_eq!(decode_dropfiles_bytes(&[0u8; 19]), None);

        // Header with pFiles > buffer length.
        let mut bad = vec![0u8; 20];
        bad[0..4].copy_from_slice(&999u32.to_le_bytes());
        assert_eq!(decode_dropfiles_bytes(&bad), None);
    }

    #[test]
    fn dropfiles_decode_supports_ansi_payload() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&20u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 12]);
        bytes.extend_from_slice(&0i32.to_le_bytes()); // fWide = FALSE
        bytes.extend_from_slice(b"C:\\temp\\alpha.txt\0C:\\temp\\beta.txt\0\0");

        let decoded = decode_dropfiles_bytes(&bytes).expect("valid ANSI DROPFILES payload");
        assert_eq!(
            decoded,
            vec![
                PathBuf::from(r"C:\temp\alpha.txt"),
                PathBuf::from(r"C:\temp\beta.txt"),
            ]
        );
    }

    #[test]
    fn in_memory_clipboard_tracks_payload_and_sequence_number() {
        let clipboard = InMemoryClipboard::new();
        assert!(!clipboard.has_files());
        assert_eq!(clipboard.get_files().expect("get"), None);
        let seq0 = clipboard.sequence_number().expect("seq0");

        let payload = FileClipboardPayload {
            operation: ClipboardOperation::Cut,
            paths: vec![PathBuf::from("notes.txt")],
        };
        clipboard.set_files(&payload).expect("set");
        assert!(clipboard.has_files());
        assert_eq!(clipboard.get_files().expect("get"), Some(payload));
        let seq1 = clipboard.sequence_number().expect("seq1");
        assert_ne!(seq0, seq1);

        clipboard.clear().expect("clear");
        assert!(!clipboard.has_files());
        assert_eq!(clipboard.get_files().expect("get"), None);
        assert_ne!(seq1, clipboard.sequence_number().expect("seq2"));
    }

    #[test]
    fn dropfiles_decode_handles_custom_offset_unnormalized_paths_and_malformed_terminators() {
        // Custom pFiles offset (> 20) with 8 bytes of padding before UTF-16 path data.
        let mut padded = Vec::new();
        padded.extend_from_slice(&28u32.to_le_bytes()); // pFiles = 28
        padded.extend_from_slice(&[0u8; 12]);
        padded.extend_from_slice(&1i32.to_le_bytes()); // fWide = TRUE
        padded.extend_from_slice(&[0xAAu8; 8]); // padding
        for unit in "C:\\work\\sub\\..\\doc.txt\0\0".encode_utf16() {
            padded.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(
            decode_dropfiles_bytes(&padded),
            Some(vec![PathBuf::from(r"C:\work\doc.txt")])
        );

        // Missing double-NUL terminator and odd trailing byte must not panic.
        let mut truncated_utf16 = Vec::new();
        truncated_utf16.extend_from_slice(&20u32.to_le_bytes());
        truncated_utf16.extend_from_slice(&[0u8; 12]);
        truncated_utf16.extend_from_slice(&1i32.to_le_bytes());
        for unit in "C:\\a.txt".encode_utf16() {
            truncated_utf16.extend_from_slice(&unit.to_le_bytes());
        }
        truncated_utf16.push(0xFF); // odd trailing byte
        assert_eq!(decode_dropfiles_bytes(&truncated_utf16), Some(Vec::new()));

        // ANSI payload missing terminating NUL must not panic.
        let mut truncated_ansi = Vec::new();
        truncated_ansi.extend_from_slice(&20u32.to_le_bytes());
        truncated_ansi.extend_from_slice(&[0u8; 16]);
        truncated_ansi.extend_from_slice(b"C:\\no_nul.txt");
        assert_eq!(decode_dropfiles_bytes(&truncated_ansi), Some(Vec::new()));
    }
}
