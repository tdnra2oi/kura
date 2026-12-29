use super::DriveWatchBackend;
use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_VOLUME,
    DEV_BROADCAST_HDR, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, IsWindow, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    SetWindowLongPtrW, TranslateMessage, UnregisterClassW, WM_CLOSE, WM_DESTROY, WM_DEVICECHANGE,
    WM_NCDESTROY, WNDCLASSW, WS_EX_NOACTIVATE,
};

static NEXT_CLASS_ID: AtomicU64 = AtomicU64::new(1);

/// Starts a Windows background message-loop thread hosting a hidden top-level window that
/// forwards logical-volume `WM_DEVICECHANGE` broadcasts to `tx`.
pub(super) fn start_win32_drive_watcher(
    tx: async_channel::Sender<()>,
) -> Result<Box<dyn DriveWatchBackend>, String> {
    let backend = Win32DriveWatchBackend::start(tx)?;
    Ok(Box::new(backend))
}

#[derive(Clone, Copy)]
struct SendHwnd(usize);

impl SendHwnd {
    fn from_raw(hwnd: HWND) -> Self {
        Self(hwnd as usize)
    }

    fn as_raw(self) -> HWND {
        self.0 as HWND
    }
}

struct Win32DriveWatchBackend {
    hwnd: SendHwnd,
    thread: Option<JoinHandle<()>>,
}

impl Win32DriveWatchBackend {
    fn start(tx: async_channel::Sender<()>) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<SendHwnd, String>>(1);

        let thread = thread::Builder::new()
            .name("kura-drive-watcher".to_string())
            .spawn(move || run_message_loop(tx, &ready_tx))
            .map_err(|err| format!("Failed to spawn drive watcher thread: {err}"))?;

        match ready_rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                if thread.join().is_err() {
                    tracing::warn!("Drive watcher thread panicked during failed startup");
                }
                Err(err)
            }
            Err(err) => {
                if thread.join().is_err() {
                    tracing::warn!("Drive watcher thread panicked before startup completed");
                }
                Err(format!(
                    "Drive watcher thread exited before initialization completed: {err}"
                ))
            }
        }
    }

    #[cfg(test)]
    fn hwnd(&self) -> HWND {
        self.hwnd.as_raw()
    }
}

impl DriveWatchBackend for Win32DriveWatchBackend {}

impl Drop for Win32DriveWatchBackend {
    fn drop(&mut self) {
        let hwnd = self.hwnd.as_raw();
        #[expect(
            unsafe_code,
            reason = "PostMessageW is documented by Win32 as thread-safe for signaling a window to close"
        )]
        let posted = unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
        if posted == 0 {
            let err = io::Error::last_os_error();
            tracing::trace!(
                error = %err,
                "PostMessageW(WM_CLOSE) failed while stopping drive watcher"
            );
        }
        if let Some(handle) = self.thread.take()
            && handle.join().is_err()
        {
            tracing::warn!("Drive watcher background thread panicked during shutdown");
        }
    }
}

fn run_message_loop(
    tx: async_channel::Sender<()>,
    ready_tx: &mpsc::SyncSender<Result<SendHwnd, String>>,
) {
    let class_id = NEXT_CLASS_ID.fetch_add(1, Ordering::Relaxed);
    let class_name: Vec<u16> = format!("KuraDriveWatcher_{class_id}\0")
        .encode_utf16()
        .collect();

    #[expect(
        unsafe_code,
        reason = "Win32 hidden top-level window creation and GetMessageW loop for WM_DEVICECHANGE broadcasts"
    )]
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(drive_watcher_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
        };

        if RegisterClassW(&raw const wc) == 0 {
            let err = io::Error::last_os_error();
            if ready_tx
                .send(Err(format!("RegisterClassW failed: {err}")))
                .is_err()
            {
                tracing::trace!(
                    "Drive watcher caller dropped before receiving RegisterClassW error"
                );
            }
            return;
        }

        // A hidden top-level window (hwndParent = null, no WS_VISIBLE) is required because
        // HWND_MESSAGE windows do not receive broadcast WM_DEVICECHANGE volume notifications.
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );
        if hwnd.is_null() {
            let err = io::Error::last_os_error();
            UnregisterClassW(class_name.as_ptr(), hinstance);
            if ready_tx
                .send(Err(format!("CreateWindowExW failed: {err}")))
                .is_err()
            {
                tracing::trace!(
                    "Drive watcher caller dropped before receiving CreateWindowExW error"
                );
            }
            return;
        }

        // Attach the channel sender after CreateWindowExW succeeds so WM_NCDESTROY is guaranteed
        // to reclaim it exactly once without leaking on creation failure.
        let tx_ptr = Box::into_raw(Box::new(tx));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, tx_ptr as isize);

        if ready_tx.send(Ok(SendHwnd::from_raw(hwnd))).is_err() {
            DestroyWindow(hwnd);
            UnregisterClassW(class_name.as_ptr(), hinstance);
            return;
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }

        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        UnregisterClassW(class_name.as_ptr(), hinstance);
    }
}

#[expect(
    unsafe_code,
    reason = "Win32 WNDPROC callback invoked by DispatchMessageW on the drive watcher thread"
)]
unsafe extern "system" fn drive_watcher_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DEVICECHANGE => {
            if unsafe { is_volume_device_change(wparam, lparam) } {
                let user_data = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
                let tx_ptr = user_data as *const async_channel::Sender<()>;
                if !tx_ptr.is_null() {
                    let tx = unsafe { &*tx_ptr };
                    if let Err(async_channel::TrySendError::Closed(())) = tx.try_send(()) {
                        tracing::trace!("Drive watcher channel closed");
                    }
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_NCDESTROY => {
            let user_data = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            let tx_ptr = user_data as *mut async_channel::Sender<()>;
            if !tx_ptr.is_null() {
                drop(unsafe { Box::from_raw(tx_ptr) });
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[expect(
    unsafe_code,
    reason = "Reads the Win32 DEV_BROADCAST_HDR pointer supplied in WM_DEVICECHANGE lParam"
)]
unsafe fn is_volume_device_change(wparam: WPARAM, lparam: LPARAM) -> bool {
    let is_arrival_or_removal =
        wparam == DBT_DEVICEARRIVAL as WPARAM || wparam == DBT_DEVICEREMOVECOMPLETE as WPARAM;
    if !is_arrival_or_removal || lparam == 0 {
        return false;
    }

    let hdr_ptr = lparam as *const DEV_BROADCAST_HDR;
    // Safety: Win32 guarantees lParam points to a valid DEV_BROADCAST_HDR for
    // DBT_DEVICEARRIVAL / DBT_DEVICEREMOVECOMPLETE when non-null.
    let hdr = unsafe { hdr_ptr.read_unaligned() };
    let min_size = u32::try_from(size_of::<DEV_BROADCAST_HDR>()).unwrap_or(u32::MAX);
    hdr.dbch_size >= min_size && hdr.dbch_devicetype == DBT_DEVTYP_VOLUME
}

#[cfg(test)]
mod tests {
    use super::Win32DriveWatchBackend;
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{LPARAM, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_DEVICEINTERFACE, DBT_DEVTYP_VOLUME,
        DEV_BROADCAST_HDR, IsWindow, SendMessageW, WM_DEVICECHANGE,
    };

    fn make_header(device_type: u32) -> DEV_BROADCAST_HDR {
        DEV_BROADCAST_HDR {
            dbch_size: u32::try_from(size_of::<DEV_BROADCAST_HDR>()).expect("header size fits u32"),
            dbch_devicetype: device_type,
            dbch_reserved: 0,
        }
    }

    #[test]
    fn win32_backend_forwards_volume_events_filters_non_volume_and_cleans_up_on_drop() {
        let (tx, rx) = async_channel::bounded(1);
        let backend =
            Win32DriveWatchBackend::start(tx).expect("failed to start Win32 drive watcher");
        let hwnd = backend.hwnd();

        #[expect(
            unsafe_code,
            reason = "Test sends synthetic WM_DEVICECHANGE messages to the watcher window"
        )]
        unsafe {
            assert_ne!(IsWindow(hwnd), 0, "watcher window should exist");

            // Non-volume arrival must be ignored.
            let non_volume = make_header(DBT_DEVTYP_DEVICEINTERFACE);
            SendMessageW(
                hwnd,
                WM_DEVICECHANGE,
                DBT_DEVICEARRIVAL as WPARAM,
                (&raw const non_volume) as LPARAM,
            );
            assert!(
                rx.try_recv().is_err(),
                "non-volume WM_DEVICECHANGE should be ignored"
            );

            // Null lParam must be ignored.
            SendMessageW(hwnd, WM_DEVICECHANGE, DBT_DEVICEARRIVAL as WPARAM, 0);
            assert!(
                rx.try_recv().is_err(),
                "null lParam WM_DEVICECHANGE should be ignored"
            );

            // Volume arrival must trigger a notification.
            let volume = make_header(DBT_DEVTYP_VOLUME);
            SendMessageW(
                hwnd,
                WM_DEVICECHANGE,
                DBT_DEVICEARRIVAL as WPARAM,
                (&raw const volume) as LPARAM,
            );
            assert!(
                rx.try_recv().is_ok(),
                "DBT_DEVICEARRIVAL + DBT_DEVTYP_VOLUME should notify"
            );

            // Volume removal must also trigger a notification.
            SendMessageW(
                hwnd,
                WM_DEVICECHANGE,
                DBT_DEVICEREMOVECOMPLETE as WPARAM,
                (&raw const volume) as LPARAM,
            );
            assert!(
                rx.try_recv().is_ok(),
                "DBT_DEVICEREMOVECOMPLETE + DBT_DEVTYP_VOLUME should notify"
            );
        }

        // Dropping the backend must close the window and join the background thread cleanly.
        drop(backend);

        #[expect(
            unsafe_code,
            reason = "Test verifies the watcher window is destroyed after Drop"
        )]
        let still_exists = unsafe { IsWindow(hwnd) };
        assert_eq!(
            still_exists, 0,
            "watcher window should be destroyed on Drop"
        );
    }
}
