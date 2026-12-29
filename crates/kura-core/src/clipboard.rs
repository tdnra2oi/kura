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
mod win32 {
    use super::{
        ClipboardOperation, FileClipboard, FileClipboardPayload, OsFileClipboard,
        decode_dropfiles_bytes, encode_dropfiles_utf16,
    };
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::ptr;
    use std::thread;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_COPY: u32 = 1;
    const DROPEFFECT_MOVE: u32 = 2;
    const OPEN_CLIPBOARD_RETRIES: usize = 5;
    const OPEN_CLIPBOARD_RETRY_DELAY: Duration = Duration::from_millis(10);

    struct ClipboardGuard;

    impl ClipboardGuard {
        fn open() -> Result<Self, String> {
            for attempt in 0..OPEN_CLIPBOARD_RETRIES {
                #[expect(
                    unsafe_code,
                    reason = "OpenClipboard acquires the process-wide Windows clipboard lock"
                )]
                let opened = unsafe { OpenClipboard(ptr::null_mut()) };
                if opened != 0 {
                    return Ok(Self);
                }
                if attempt + 1 < OPEN_CLIPBOARD_RETRIES {
                    thread::sleep(OPEN_CLIPBOARD_RETRY_DELAY);
                }
            }
            Err(format!(
                "Failed to open Windows clipboard: {}",
                io::Error::last_os_error()
            ))
        }
    }

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            #[expect(
                unsafe_code,
                reason = "CloseClipboard releases the clipboard lock acquired by ClipboardGuard::open"
            )]
            unsafe {
                CloseClipboard();
            }
        }
    }

    fn preferred_drop_effect_format() -> Result<u32, String> {
        let wide: Vec<u16> = OsStr::new("Preferred DropEffect")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        #[expect(
            unsafe_code,
            reason = "RegisterClipboardFormatW reads a NUL-terminated UTF-16 format name"
        )]
        let fmt = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        if fmt == 0 {
            return Err(format!(
                "Failed to register Preferred DropEffect clipboard format: {}",
                io::Error::last_os_error()
            ));
        }
        Ok(fmt)
    }

    fn set_global_clipboard_bytes(format: u32, data: &[u8]) -> Result<(), String> {
        #[expect(
            unsafe_code,
            reason = "Allocates GMEM_MOVEABLE memory, copies bytes into locked buffer, and transfers ownership to SetClipboardData"
        )]
        unsafe {
            let hmem = GlobalAlloc(GMEM_MOVEABLE, data.len());
            if hmem.is_null() {
                return Err(format!(
                    "GlobalAlloc failed for clipboard payload: {}",
                    io::Error::last_os_error()
                ));
            }
            let locked = GlobalLock(hmem);
            if locked.is_null() {
                let err = io::Error::last_os_error();
                GlobalFree(hmem);
                return Err(format!("GlobalLock failed for clipboard payload: {err}"));
            }
            ptr::copy_nonoverlapping(data.as_ptr(), locked.cast::<u8>(), data.len());
            GlobalUnlock(hmem);

            if SetClipboardData(format, hmem).is_null() {
                let err = io::Error::last_os_error();
                GlobalFree(hmem);
                return Err(format!("SetClipboardData failed: {err}"));
            }
        }
        Ok(())
    }

    fn read_global_clipboard_bytes(format: u32) -> Option<Vec<u8>> {
        #[expect(
            unsafe_code,
            reason = "Reads clipboard-owned HGLOBAL memory while the clipboard is open"
        )]
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let size = GlobalSize(handle);
            if size == 0 {
                return None;
            }
            let locked = GlobalLock(handle);
            if locked.is_null() {
                return None;
            }
            let slice = std::slice::from_raw_parts(locked.cast::<u8>(), size);
            let copied = slice.to_vec();
            GlobalUnlock(handle);
            Some(copied)
        }
    }

    impl FileClipboard for OsFileClipboard {
        fn set_files(&self, payload: &FileClipboardPayload) -> Result<(), String> {
            let _guard = ClipboardGuard::open()?;
            #[expect(
                unsafe_code,
                reason = "EmptyClipboard clears previous formats while ClipboardGuard holds the clipboard"
            )]
            let emptied = unsafe { EmptyClipboard() };
            if emptied == 0 {
                return Err(format!(
                    "Failed to clear Windows clipboard: {}",
                    io::Error::last_os_error()
                ));
            }

            let hdrop_bytes = encode_dropfiles_utf16(&payload.paths);
            set_global_clipboard_bytes(CF_HDROP, &hdrop_bytes)?;

            let drop_effect_fmt = preferred_drop_effect_format()?;
            let drop_effect = match payload.operation {
                ClipboardOperation::Copy => DROPEFFECT_COPY,
                ClipboardOperation::Cut => DROPEFFECT_MOVE,
            };
            set_global_clipboard_bytes(drop_effect_fmt, &drop_effect.to_le_bytes())?;
            Ok(())
        }

        fn get_files(&self) -> Result<Option<FileClipboardPayload>, String> {
            if !self.has_files() {
                return Ok(None);
            }
            let _guard = ClipboardGuard::open()?;
            let Some(raw_hdrop) = read_global_clipboard_bytes(CF_HDROP) else {
                return Ok(None);
            };
            let Some(paths) = decode_dropfiles_bytes(&raw_hdrop) else {
                return Ok(None);
            };
            if paths.is_empty() {
                return Ok(None);
            }

            let operation = preferred_drop_effect_format()
                .ok()
                .and_then(read_global_clipboard_bytes)
                .and_then(|bytes| bytes.get(0..4).and_then(|s| s.try_into().ok()))
                .map(u32::from_le_bytes)
                .map_or(ClipboardOperation::Copy, |effect| {
                    if (effect & DROPEFFECT_MOVE) != 0 {
                        ClipboardOperation::Cut
                    } else {
                        ClipboardOperation::Copy
                    }
                });

            Ok(Some(FileClipboardPayload { operation, paths }))
        }

        fn clear(&self) -> Result<(), String> {
            let _guard = ClipboardGuard::open()?;
            #[expect(
                unsafe_code,
                reason = "EmptyClipboard clears the clipboard while ClipboardGuard holds it"
            )]
            let emptied = unsafe { EmptyClipboard() };
            if emptied == 0 {
                return Err(format!(
                    "Failed to clear Windows clipboard: {}",
                    io::Error::last_os_error()
                ));
            }
            Ok(())
        }

        fn has_files(&self) -> bool {
            #[expect(
                unsafe_code,
                reason = "IsClipboardFormatAvailable is a stateless query for CF_HDROP"
            )]
            unsafe {
                IsClipboardFormatAvailable(CF_HDROP) != 0
            }
        }

        fn sequence_number(&self) -> Option<u32> {
            #[expect(
                unsafe_code,
                reason = "GetClipboardSequenceNumber is a stateless Win32 query"
            )]
            Some(unsafe { GetClipboardSequenceNumber() })
        }
    }
}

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
}
