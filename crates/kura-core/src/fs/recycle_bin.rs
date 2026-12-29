use super::FsOpError;
use crate::path::normalize_path;
use std::fs;
use std::path::{Path, PathBuf};

/// Outcome of a Recycle Bin deletion request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashOutcome {
    /// The item was moved to the Recycle Bin (or permanently deleted after user confirmation).
    Trashed,
    /// The OS shell operation was aborted by the user (e.g., canceling a permanent-delete prompt).
    Aborted,
}

/// Moves `path` to the Windows Recycle Bin using `IFileOperation`.
///
/// Uses `FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING` so normal local items
/// are recycled silently without confirmation dialogs, while items that cannot be recycled
/// (e.g., network shares or disabled Recycle Bin volumes) trigger Windows' explicit warning
/// instead of being silently permanently deleted.
pub fn trash_entry(path: &Path) -> Result<TrashOutcome, FsOpError> {
    let normalized = normalize_path(path);
    if fs::symlink_metadata(&normalized).is_err() {
        return Err(FsOpError::NotFound(normalized));
    }

    #[cfg(windows)]
    {
        let absolute = make_absolute(&normalized)?;
        win32::trash_with_ifile_operation(&absolute)
    }

    #[cfg(not(windows))]
    {
        let _ = normalized;
        Err(FsOpError::Unsupported(
            "Recycle Bin deletion is only supported on Windows.".to_string(),
        ))
    }
}

#[cfg(windows)]
fn make_absolute(path: &Path) -> Result<PathBuf, FsOpError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd = std::env::current_dir().map_err(|err| FsOpError::Io(err.to_string()))?;
        Ok(normalize_path(&cwd.join(path)))
    }
}

#[cfg(windows)]
mod win32 {
    use super::{FsOpError, TrashOutcome};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{E_ACCESSDENIED, RPC_E_CHANGED_MODE};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
        FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IShellItem,
        SHCreateItemFromParsingName,
    };
    use windows::core::{HRESULT, PCWSTR};

    /// `COPYENGINE_E_USER_CANCELLED` (`0x80270000`) returned when the user cancels a shell prompt.
    const COPYENGINE_E_USER_CANCELLED: HRESULT = HRESULT(0x8027_0000_u32 as i32);

    struct ComStaGuard;

    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            #[expect(
                unsafe_code,
                reason = "CoUninitialize balances the successful CoInitializeEx call in this guard"
            )]
            unsafe {
                CoUninitialize();
            }
        }
    }

    pub(super) fn trash_with_ifile_operation(path: &Path) -> Result<TrashOutcome, FsOpError> {
        #[expect(
            unsafe_code,
            reason = "CoInitializeEx initializes COM STA on the current worker thread for IFileOperation"
        )]
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            // Current thread is already initialized as MTA; IFileOperation requires STA,
            // so run on a short-lived dedicated STA thread.
            let owned_path: PathBuf = path.to_path_buf();
            return std::thread::Builder::new()
                .name("kura-recycle-bin".to_string())
                .spawn(move || trash_on_sta_thread(&owned_path))
                .map_err(|err| FsOpError::Io(err.to_string()))?
                .join()
                .map_err(|_| FsOpError::Io("Recycle Bin worker thread panicked.".to_string()))?;
        }
        hr.ok().map_err(|err| map_com_error(&err))?;
        let _guard = ComStaGuard;
        perform_delete(path)
    }

    fn trash_on_sta_thread(path: &Path) -> Result<TrashOutcome, FsOpError> {
        #[expect(
            unsafe_code,
            reason = "CoInitializeEx initializes COM STA on the dedicated worker thread"
        )]
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        hr.ok().map_err(|err| map_com_error(&err))?;
        let _guard = ComStaGuard;
        perform_delete(path)
    }

    fn perform_delete(path: &Path) -> Result<TrashOutcome, FsOpError> {
        let wide: Vec<u16> = OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        #[expect(
            unsafe_code,
            reason = "Invokes Windows Shell COM IFileOperation on an initialized STA thread"
        )]
        unsafe {
            let file_op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)
                .map_err(|err| map_com_error(&err))?;

            let flags = FOF_ALLOWUNDO
                | FOF_NOCONFIRMATION
                | FOF_NOERRORUI
                | FOF_SILENT
                | FOF_WANTNUKEWARNING
                | FOFX_RECYCLEONDELETE;
            file_op
                .SetOperationFlags(flags)
                .map_err(|err| map_com_error(&err))?;

            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                .map_err(|err| map_com_error(&err))?;
            file_op
                .DeleteItem(&item, None)
                .map_err(|err| map_com_error(&err))?;
            if let Err(err) = file_op.PerformOperations() {
                if err.code() == COPYENGINE_E_USER_CANCELLED
                    || file_op
                        .GetAnyOperationsAborted()
                        .is_ok_and(windows::core::BOOL::as_bool)
                {
                    return Ok(TrashOutcome::Aborted);
                }
                return Err(map_com_error(&err));
            }

            let aborted = file_op
                .GetAnyOperationsAborted()
                .map_err(|err| map_com_error(&err))?
                .as_bool();
            if aborted {
                Ok(TrashOutcome::Aborted)
            } else {
                Ok(TrashOutcome::Trashed)
            }
        }
    }

    fn map_com_error(err: &windows::core::Error) -> FsOpError {
        if err.code() == E_ACCESSDENIED {
            FsOpError::PermissionDenied(err.message())
        } else {
            FsOpError::Io(err.message())
        }
    }
}
