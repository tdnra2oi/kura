#[cfg(windows)]
mod win32;

use super::app::KuraApp;
use gpui_kit::{Context, Task};
use std::time::Duration;

/// Trailing-edge debounce delay to coalesce bursty volume arrival/removal broadcasts
/// (e.g., multi-partition USB drives or hubs) without feeling sluggish.
pub(super) const DRIVE_WATCH_DEBOUNCE_DELAY: Duration = Duration::from_millis(150);

/// Maximum time to wait under continuous drive broadcasts before forcing a refresh.
pub(super) const DRIVE_WATCH_MAX_DEBOUNCE_WAIT: Duration = Duration::from_millis(500);

/// RAII handle for an OS drive-change watcher backend; dropping it stops background monitoring.
pub(super) trait DriveWatchBackend {}

/// Factory that builds a [`DriveWatchBackend`] wired to notify the given coalescing channel.
pub(super) type DriveWatcherFactory =
    Box<dyn FnOnce(async_channel::Sender<()>) -> Result<Box<dyn DriveWatchBackend>, String>>;

/// Production drive watcher factory backed by Win32 `WM_DEVICECHANGE` on Windows, or a no-op
/// backend on non-Windows targets.
pub(super) fn default_drive_watcher_factory() -> DriveWatcherFactory {
    #[cfg(windows)]
    {
        Box::new(win32::start_win32_drive_watcher)
    }

    #[cfg(not(windows))]
    {
        Box::new(|_tx| Ok(Box::new(NoopDriveWatchBackend)))
    }
}

/// No-op drive watcher factory for unrelated UI tests so they never spawn real OS threads.
#[cfg(test)]
pub(super) fn noop_drive_watcher_factory() -> DriveWatcherFactory {
    Box::new(|_tx| Ok(Box::new(NoopDriveWatchBackend)))
}

/// Watches OS drive arrival/removal notifications and schedules debounced drive-list refreshes.
///
/// Dropping [`DriveWatcher`] drops the OS backend first (closing its message loop and joining
/// its thread) before cancelling the GPUI event-loop and debounce tasks.
pub(super) struct DriveWatcher {
    _backend: Option<Box<dyn DriveWatchBackend>>,
    generation: u64,
    debounce_task: Option<Task<()>>,
    max_wait_task: Option<Task<()>>,
    _event_loop_task: Option<Task<()>>,
}

impl DriveWatcher {
    /// Initializes the drive watcher and starts listening for drive-change wakeups on the UI loop.
    pub(super) fn new(factory: DriveWatcherFactory, cx: &mut Context<KuraApp>) -> Self {
        let (tx, rx) = async_channel::bounded::<()>(1);
        match factory(tx) {
            Ok(backend) => {
                let event_loop_task = cx.spawn(async move |this, cx| {
                    while rx.recv().await.is_ok() {
                        if let Err(err) = this.update(cx, |app, cx| {
                            app.on_drive_watch_event(cx);
                        }) {
                            tracing::trace!(
                                error = %err,
                                "KuraApp dropped while processing drive watch event"
                            );
                            break;
                        }
                    }
                });
                Self {
                    _backend: Some(backend),
                    generation: 0,
                    debounce_task: None,
                    max_wait_task: None,
                    _event_loop_task: Some(event_loop_task),
                }
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "Failed to initialize drive watcher; automatic drive updates disabled"
                );
                Self {
                    _backend: None,
                    generation: 0,
                    debounce_task: None,
                    max_wait_task: None,
                    _event_loop_task: None,
                }
            }
        }
    }

    /// Schedules (or resets) a trailing-edge debounced drive refresh capped by
    /// [`DRIVE_WATCH_MAX_DEBOUNCE_WAIT`].
    pub(super) fn schedule_debounced_refresh(&mut self, cx: &mut Context<KuraApp>) {
        let generation = self.generation;
        self.debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(DRIVE_WATCH_DEBOUNCE_DELAY)
                .await;
            if let Err(err) = this.update(cx, |app, cx| {
                app.fire_debounced_drive_refresh(generation, cx);
            }) {
                tracing::trace!(
                    error = %err,
                    "KuraApp dropped before drive watcher debounce timer elapsed"
                );
            }
        }));

        if self.max_wait_task.is_none() {
            self.max_wait_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(DRIVE_WATCH_MAX_DEBOUNCE_WAIT)
                    .await;
                if let Err(err) = this.update(cx, |app, cx| {
                    app.fire_debounced_drive_refresh(generation, cx);
                }) {
                    tracing::trace!(
                        error = %err,
                        "KuraApp dropped before drive watcher max-wait timer elapsed"
                    );
                }
            }));
        }
    }

    /// Validates `generation` and clears both debounce timers when a scheduled fire is still valid.
    pub(super) fn consume_debounce_fire(&mut self, generation: u64) -> bool {
        if self.generation != generation {
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.debounce_task = None;
        self.max_wait_task = None;
        true
    }
}

#[cfg(any(not(windows), test))]
struct NoopDriveWatchBackend;

#[cfg(any(not(windows), test))]
impl DriveWatchBackend for NoopDriveWatchBackend {}
