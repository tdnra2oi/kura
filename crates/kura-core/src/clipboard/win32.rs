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
