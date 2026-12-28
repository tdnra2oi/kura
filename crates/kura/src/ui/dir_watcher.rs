use super::app::KuraApp;
use gpui_kit::{Context, Task};
use kura_core::path::{normalize_path, paths_equal};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Trailing-edge debounce delay to coalesce bursty filesystem events (e.g., atomic saves, copies).
pub(super) const WATCH_DEBOUNCE_DELAY: Duration = Duration::from_millis(200);

/// Maximum time to wait under continuous writes before forcing an auto-reload so the view stays live.
pub(super) const WATCH_MAX_DEBOUNCE_WAIT: Duration = Duration::from_millis(1000);

/// Minimal filesystem watch backend abstraction for testing without OS watcher threads.
pub(super) trait WatchBackend {
    fn watch(&mut self, path: &Path) -> Result<(), String>;
    fn unwatch(&mut self, path: &Path) -> Result<(), String>;
}

/// Factory that builds a [`WatchBackend`] wired to notify the given coalescing channel.
pub(super) type WatcherFactory =
    Box<dyn FnOnce(async_channel::Sender<()>) -> Result<Box<dyn WatchBackend>, String>>;

/// Production watcher factory backed by `notify::RecommendedWatcher` (`ReadDirectoryChangesW` on Windows).
pub(super) fn default_watcher_factory() -> WatcherFactory {
    Box::new(|tx| {
        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| match res {
            Ok(event) => {
                if should_trigger_reload(&event)
                    && let Err(async_channel::TrySendError::Closed(())) = tx.try_send(())
                {
                    tracing::trace!("Directory watcher channel closed");
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Filesystem watcher reported an error");
            }
        })
        .map_err(|err| err.to_string())?;
        Ok(Box::new(NotifyWatchBackend { watcher }))
    })
}

/// No-op watcher factory for unrelated UI tests so they never spawn real OS watcher threads.
#[cfg(test)]
pub(super) fn noop_watcher_factory() -> WatcherFactory {
    Box::new(|_tx| Ok(Box::new(NoopWatchBackend)))
}

/// Watches the active tab's current directory and schedules debounced auto-reloads on changes.
///
/// Switching directories immediately unwatches the previous path, cancels pending debounce timers
/// via RAII `Task` drop, and drains any stale buffered wakeup signal.
pub(super) struct DirectoryWatcher {
    backend: Option<Box<dyn WatchBackend>>,
    watched_path: Option<PathBuf>,
    receiver: async_channel::Receiver<()>,
    generation: u64,
    debounce_task: Option<Task<()>>,
    max_wait_task: Option<Task<()>>,
    reload_pending_after_load: bool,
    _event_loop_task: Option<Task<()>>,
}

impl DirectoryWatcher {
    /// Initializes the directory watcher and starts listening for change wakeups on the UI task loop.
    pub(super) fn new(factory: WatcherFactory, cx: &mut Context<KuraApp>) -> Self {
        let (tx, rx) = async_channel::bounded::<()>(1);
        match factory(tx) {
            Ok(backend) => {
                let loop_rx = rx.clone();
                let event_loop_task = cx.spawn(async move |this, cx| {
                    while loop_rx.recv().await.is_ok() {
                        if let Err(err) = this.update(cx, |app, cx| {
                            app.on_directory_watch_event(cx);
                        }) {
                            tracing::trace!(
                                error = %err,
                                "KuraApp dropped while processing directory watch event"
                            );
                            break;
                        }
                    }
                });
                Self {
                    backend: Some(backend),
                    watched_path: None,
                    receiver: rx,
                    generation: 0,
                    debounce_task: None,
                    max_wait_task: None,
                    reload_pending_after_load: false,
                    _event_loop_task: Some(event_loop_task),
                }
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "Failed to initialize filesystem watcher; auto-reload disabled"
                );
                Self {
                    backend: None,
                    watched_path: None,
                    receiver: rx,
                    generation: 0,
                    debounce_task: None,
                    max_wait_task: None,
                    reload_pending_after_load: false,
                    _event_loop_task: None,
                }
            }
        }
    }

    /// Updates the watched directory to `path` (or releases the watch when `None`).
    ///
    /// Calling this with the same path currently being watched is a no-op.
    pub(super) fn watch_path(&mut self, path: Option<&Path>) {
        let next_path = path
            .map(normalize_path)
            .filter(|p| !p.as_os_str().is_empty());

        match (&self.watched_path, &next_path) {
            (Some(current), Some(next)) if paths_equal(current, next) => return,
            (None, None) => return,
            _ => {}
        }

        self.generation = self.generation.wrapping_add(1);
        self.debounce_task = None;
        self.max_wait_task = None;
        self.reload_pending_after_load = false;

        let Some(backend) = self.backend.as_mut() else {
            self.watched_path = None;
            while self.receiver.try_recv().is_ok() {}
            return;
        };

        if let Some(old_path) = self.watched_path.take()
            && let Err(err) = backend.unwatch(&old_path)
        {
            tracing::debug!(
                path = %old_path.display(),
                error = %err,
                "Failed to unwatch previous directory"
            );
        }

        // Drain after unwatching so events emitted by the previous directory just before
        // `unwatch` completed cannot trigger a spurious reload on the new path.
        while self.receiver.try_recv().is_ok() {}

        if let Some(target) = next_path {
            match backend.watch(&target) {
                Ok(()) => {
                    tracing::debug!(path = %target.display(), "Watching active directory");
                    self.watched_path = Some(target);
                }
                Err(err) => {
                    tracing::warn!(
                        path = %target.display(),
                        error = %err,
                        "Failed to watch active directory; falling back to manual refresh"
                    );
                }
            }
        }
    }

    /// Releases the active OS directory watch and cancels any pending debounce timers.
    pub(super) fn clear_watch(&mut self) {
        self.watch_path(None);
    }

    /// Cancels any pending debounced or deferred reload without changing the watched path.
    pub(super) fn cancel_pending_reload(&mut self) {
        self.debounce_task = None;
        self.max_wait_task = None;
        self.reload_pending_after_load = false;
    }

    /// Returns `true` when an active directory is currently being watched.
    pub(super) fn is_watching(&self) -> bool {
        self.watched_path.is_some()
    }

    /// Schedules (or resets) the trailing-edge debounce timer and ensures the max-wait ceiling is armed.
    pub(super) fn schedule_debounced_reload(&mut self, cx: &mut Context<KuraApp>) {
        if self.watched_path.is_none() {
            return;
        }
        let generation = self.generation;

        self.debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WATCH_DEBOUNCE_DELAY).await;
            if let Err(err) = this.update(cx, |app, cx| {
                app.fire_debounced_auto_reload(generation, cx);
            }) {
                tracing::trace!(
                    error = %err,
                    "KuraApp dropped before directory watch debounce elapsed"
                );
            }
        }));

        if self.max_wait_task.is_none() {
            self.max_wait_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(WATCH_MAX_DEBOUNCE_WAIT)
                    .await;
                if let Err(err) = this.update(cx, |app, cx| {
                    app.fire_debounced_auto_reload(generation, cx);
                }) {
                    tracing::trace!(
                        error = %err,
                        "KuraApp dropped before directory watch max-wait elapsed"
                    );
                }
            }));
        }
    }

    /// Marks that another change arrived while a directory load was in flight so a single
    /// follow-up debounced reload runs once the current load completes.
    pub(super) fn mark_reload_pending(&mut self) {
        if self.watched_path.is_some() {
            self.reload_pending_after_load = true;
        }
    }

    /// Consumes the deferred follow-up reload flag.
    pub(super) fn take_reload_pending(&mut self) -> bool {
        std::mem::take(&mut self.reload_pending_after_load)
    }

    /// Validates `generation` and clears both debounce timers when a scheduled fire is still current.
    pub(super) fn consume_debounce_fire(&mut self, generation: u64) -> bool {
        if self.generation != generation || self.watched_path.is_none() {
            return false;
        }
        self.debounce_task = None;
        self.max_wait_task = None;
        true
    }
}

struct NotifyWatchBackend {
    watcher: RecommendedWatcher,
}

impl WatchBackend for NotifyWatchBackend {
    fn watch(&mut self, path: &Path) -> Result<(), String> {
        self.watcher
            .watch(path, RecursiveMode::NonRecursive)
            .map_err(|err| err.to_string())
    }

    fn unwatch(&mut self, path: &Path) -> Result<(), String> {
        self.watcher.unwatch(path).map_err(|err| err.to_string())
    }
}

#[cfg(test)]
struct NoopWatchBackend;

#[cfg(test)]
impl WatchBackend for NoopWatchBackend {
    fn watch(&mut self, _path: &Path) -> Result<(), String> {
        Ok(())
    }

    fn unwatch(&mut self, _path: &Path) -> Result<(), String> {
        Ok(())
    }
}

fn should_trigger_reload(event: &Event) -> bool {
    event.need_rescan() || !matches!(event.kind, EventKind::Access(_))
}

#[cfg(test)]
mod tests {
    use super::{WatchBackend, default_watcher_factory, should_trigger_reload};
    use notify::event::{AccessKind, CreateKind, Flag, ModifyKind, RemoveKind};
    use notify::{Event, EventKind};
    use std::fs;
    use std::time::{Duration, Instant};
    use tempfile::tempdir;

    fn wait_for_signal(rx: &async_channel::Receiver<()>, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if rx.try_recv().is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn should_trigger_reload_filters_access_events_except_rescan() {
        assert!(should_trigger_reload(&Event::new(EventKind::Create(
            CreateKind::File
        ))));
        assert!(should_trigger_reload(&Event::new(EventKind::Modify(
            ModifyKind::Any
        ))));
        assert!(should_trigger_reload(&Event::new(EventKind::Remove(
            RemoveKind::File
        ))));
        assert!(should_trigger_reload(&Event::new(EventKind::Any)));
        assert!(should_trigger_reload(&Event::new(EventKind::Other)));

        assert!(!should_trigger_reload(&Event::new(EventKind::Access(
            AccessKind::Any
        ))));

        let rescan_access = Event::new(EventKind::Access(AccessKind::Any)).set_flag(Flag::Rescan);
        assert!(should_trigger_reload(&rescan_access));
    }

    #[test]
    fn notify_backend_detects_create_rename_remove_and_stops_after_unwatch() {
        let dir = tempdir().expect("failed to create temp dir");
        let (tx, rx) = async_channel::bounded(1);
        let mut backend: Box<dyn WatchBackend> =
            (default_watcher_factory())(tx).expect("failed to build notify watcher");

        backend
            .watch(dir.path())
            .expect("failed to watch temp directory");

        // Create
        let file_a = dir.path().join("alpha.txt");
        fs::write(&file_a, "hello").expect("failed to create file");
        assert!(
            wait_for_signal(&rx, Duration::from_secs(3)),
            "expected watcher signal after file creation"
        );
        while rx.try_recv().is_ok() {}

        // Rename
        let file_b = dir.path().join("beta.txt");
        fs::rename(&file_a, &file_b).expect("failed to rename file");
        assert!(
            wait_for_signal(&rx, Duration::from_secs(3)),
            "expected watcher signal after file rename"
        );
        while rx.try_recv().is_ok() {}

        // Remove
        fs::remove_file(&file_b).expect("failed to remove file");
        assert!(
            wait_for_signal(&rx, Duration::from_secs(3)),
            "expected watcher signal after file removal"
        );
        while rx.try_recv().is_ok() {}

        // Unwatch releases the directory so subsequent changes emit no signal
        backend
            .unwatch(dir.path())
            .expect("failed to unwatch temp directory");
        while rx.try_recv().is_ok() {}

        fs::write(dir.path().join("gamma.txt"), "after unwatch")
            .expect("failed to write after unwatch");
        assert!(
            !wait_for_signal(&rx, Duration::from_millis(250)),
            "expected no watcher signal after unwatch"
        );
    }
}
