use gpui_kit::{BackgroundExecutor, Task};
use kura_core::fs::read_directory;
use kura_core::model::FileEntry;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// Delay before showing a visible loading indicator so fast local directory reads stay flicker-free.
pub(super) const LOADING_INDICATOR_DELAY: Duration = Duration::from_millis(120);

pub(super) type DirectoryReadFuture =
    Pin<Box<dyn Future<Output = Result<Vec<FileEntry>, String>> + Send>>;

pub(super) type DirectoryReader =
    Arc<dyn Fn(PathBuf, BackgroundExecutor) -> DirectoryReadFuture + Send + Sync>;

/// Production directory reader that runs `kura_core::fs::read_directory` on GPUI's `BackgroundExecutor`.
pub(super) fn default_directory_reader() -> DirectoryReader {
    Arc::new(|path, executor| Box::pin(executor.spawn(async move { read_directory(&path) })))
}

/// Manages asynchronous directory load tasks, request generations, and the delayed loading indicator timer.
///
/// Dropping or overwriting `active_load_task` / `indicator_timer_task` cancels stale foreground
/// continuations automatically via RAII, while `generation` guards against any late completion.
pub(super) struct DirectoryLoader {
    generation: u64,
    active_load_task: Option<Task<()>>,
    indicator_timer_task: Option<Task<()>>,
    reader: DirectoryReader,
}

impl DirectoryLoader {
    pub(super) fn new(reader: DirectoryReader) -> Self {
        Self {
            generation: 0,
            active_load_task: None,
            indicator_timer_task: None,
            reader,
        }
    }

    /// Cancels any in-flight load/timer and returns a fresh generation token.
    pub(super) fn begin_load(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.active_load_task = None;
        self.indicator_timer_task = None;
        self.generation
    }

    /// Cancels any in-flight load and loading indicator timer.
    pub(super) fn cancel(&mut self) {
        let _ = self.begin_load();
    }

    /// Starts reading `path` using the configured async reader.
    pub(super) fn read(&self, path: PathBuf, executor: BackgroundExecutor) -> DirectoryReadFuture {
        (self.reader)(path, executor)
    }

    /// Stores the foreground continuation and indicator delay tasks for the active generation.
    pub(super) fn set_tasks(&mut self, load_task: Task<()>, indicator_task: Task<()>) {
        self.active_load_task = Some(load_task);
        self.indicator_timer_task = Some(indicator_task);
    }

    /// Returns `true` when `generation` still matches the latest issued load request.
    pub(super) fn is_current(&self, generation: u64) -> bool {
        self.generation == generation
    }

    /// Returns `true` while an asynchronous directory read is in flight.
    pub(super) fn is_loading(&self) -> bool {
        self.active_load_task.is_some()
    }

    /// Marks `generation` complete and drops its timer/task handles when it is still current.
    ///
    /// Returns `false` if a newer load superseded `generation`.
    pub(super) fn finish(&mut self, generation: u64) -> bool {
        if self.generation != generation {
            return false;
        }
        self.indicator_timer_task = None;
        self.active_load_task = None;
        true
    }
}

#[cfg(test)]
pub(super) mod test_utils {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    struct GateState<T> {
        value: Option<T>,
        waker: Option<Waker>,
    }

    /// Test-only manual completion handle for deterministic async scheduling in `#[gpui_kit::test]`.
    pub(in crate::ui) struct ManualGate<T> {
        state: Arc<Mutex<GateState<T>>>,
    }

    /// Future paired with [`ManualGate`] that stays pending until [`ManualGate::resolve`] is called.
    pub(in crate::ui) struct ManualFuture<T> {
        state: Arc<Mutex<GateState<T>>>,
    }

    impl<T> ManualGate<T> {
        pub(in crate::ui) fn new() -> (Self, ManualFuture<T>) {
            let state = Arc::new(Mutex::new(GateState {
                value: None,
                waker: None,
            }));
            (
                Self {
                    state: Arc::clone(&state),
                },
                ManualFuture { state },
            )
        }

        pub(in crate::ui) fn resolve(self, value: T) {
            let waker = {
                let mut guard = self.state.lock().expect("manual gate mutex poisoned");
                guard.value = Some(value);
                guard.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }

    impl<T> Future for ManualFuture<T> {
        type Output = T;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let mut guard = self.state.lock().expect("manual gate mutex poisoned");
            if let Some(value) = guard.value.take() {
                Poll::Ready(value)
            } else {
                guard.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}
