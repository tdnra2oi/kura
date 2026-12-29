use crate::ui::app::KuraApp;
use crate::ui::transient_inputs::FocusPolicy;
use gpui_kit::{Context, Task, Window};
use kura_core::clipboard::{
    ClipboardOperation, FileClipboard, FileClipboardPayload, OsFileClipboard,
};
use kura_core::fs::{FsOpError, MoveOutcome, TrashOutcome, copy_entry, move_entry, trash_entry};
use kura_core::path::{display_name_for_path, paths_equal};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Callback executing Recycle Bin deletion for a path (injectable in headless tests).
pub(in crate::ui) type FileTrasher =
    Arc<dyn Fn(&Path) -> Result<TrashOutcome, FsOpError> + Send + Sync>;

/// Returns the default OS-backed file clipboard (`CF_HDROP` + `Preferred DropEffect` on Windows).
pub(in crate::ui) fn default_file_clipboard() -> Arc<dyn FileClipboard> {
    Arc::new(OsFileClipboard::new())
}

/// Returns the default Recycle Bin trasher (`IFileOperation` on Windows).
pub(in crate::ui) fn default_file_trasher() -> FileTrasher {
    Arc::new(trash_entry)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileOpProgress {
    Copying,
    Moving,
    Deleting,
}

impl FileOpProgress {
    fn label(self) -> &'static str {
        match self {
            Self::Copying => "Copying...",
            Self::Moving => "Moving...",
            Self::Deleting => "Deleting...",
        }
    }
}

#[derive(Debug, Clone)]
struct LocalClipboardState {
    operation: ClipboardOperation,
    paths: Vec<PathBuf>,
    sequence_number: Option<u32>,
}

/// Owns file clipboard integration, Recycle Bin deletion dependency, and active async file-op task.
pub(in crate::ui) struct FileOpController {
    clipboard: Arc<dyn FileClipboard>,
    trasher: FileTrasher,
    local_clipboard: Option<LocalClipboardState>,
    in_progress: Option<FileOpProgress>,
    generation: u64,
    op_task: Option<Task<()>>,
}

impl FileOpController {
    pub(in crate::ui) fn new(clipboard: Arc<dyn FileClipboard>, trasher: FileTrasher) -> Self {
        Self {
            clipboard,
            trasher,
            local_clipboard: None,
            in_progress: None,
            generation: 0,
            op_task: None,
        }
    }

    pub(in crate::ui) fn is_busy(&self) -> bool {
        self.in_progress.is_some()
    }

    pub(in crate::ui) fn in_progress_label(&self) -> Option<&'static str> {
        self.in_progress.map(FileOpProgress::label)
    }

    pub(in crate::ui) fn has_clipboard_files(&self) -> bool {
        self.clipboard.has_files()
    }

    pub(in crate::ui) fn is_path_cut(&self, path: &Path) -> bool {
        let Some(state) = self.active_local_clipboard() else {
            return false;
        };
        state.operation == ClipboardOperation::Cut
            && state.paths.iter().any(|p| paths_equal(p, path))
    }

    pub(in crate::ui) fn contains_local_path(&self, path: &Path) -> bool {
        self.active_local_clipboard()
            .is_some_and(|state| state.paths.iter().any(|p| paths_equal(p, path)))
    }

    pub(in crate::ui) fn status_clipboard_label(&self) -> Option<String> {
        let state = self.active_local_clipboard()?;
        if state.paths.is_empty() {
            return None;
        }
        let prefix = match state.operation {
            ClipboardOperation::Copy => "Copied",
            ClipboardOperation::Cut => "Cut",
        };
        let target = if state.paths.len() == 1 {
            display_name_for_path(&state.paths[0])
        } else {
            format!("{} items", state.paths.len())
        };
        Some(format!("{prefix}: {target}"))
    }

    fn active_local_clipboard(&self) -> Option<&LocalClipboardState> {
        let state = self.local_clipboard.as_ref()?;
        if let (Some(recorded), Some(current)) =
            (state.sequence_number, self.clipboard.sequence_number())
            && recorded != current
        {
            return None;
        }
        Some(state)
    }

    fn set_local_clipboard(&mut self, operation: ClipboardOperation, paths: Vec<PathBuf>) {
        self.local_clipboard = Some(LocalClipboardState {
            operation,
            paths,
            sequence_number: self.clipboard.sequence_number(),
        });
    }

    fn clear_local_clipboard(&mut self) {
        self.local_clipboard = None;
    }

    fn begin_op(&mut self, progress: FileOpProgress) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.in_progress = Some(progress);
        self.generation
    }

    fn set_task(&mut self, task: Task<()>) {
        self.op_task = Some(task);
    }

    fn finish_op(&mut self, generation: u64) -> bool {
        if self.generation != generation {
            return false;
        }
        self.in_progress = None;
        self.op_task = None;
        true
    }
}

struct PasteResult {
    dest_dir: PathBuf,
    operation: ClipboardOperation,
    last_target: Option<PathBuf>,
    any_dir: bool,
    all_succeeded: bool,
    error: Option<String>,
}

impl KuraApp {
    /// Returns `true` when `path` is currently marked as cut in the active file clipboard.
    pub(in crate::ui) fn is_path_cut(&self, path: &Path) -> bool {
        self.file_ops.is_path_cut(path)
    }

    /// Copies the currently selected file or folder to the file clipboard (`Ctrl+C`).
    pub(in crate::ui) fn copy_selected_entry(&mut self, cx: &mut Context<Self>) {
        self.stage_selected_entry(ClipboardOperation::Copy, cx);
    }

    /// Cuts the currently selected file or folder to the file clipboard (`Ctrl+X`).
    pub(in crate::ui) fn cut_selected_entry(&mut self, cx: &mut Context<Self>) {
        self.stage_selected_entry(ClipboardOperation::Cut, cx);
    }

    /// Pastes clipboard files into the active directory (`Ctrl+V`) asynchronously.
    pub(in crate::ui) fn paste_entries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_ops.is_busy() || self.inputs.entry_rename_editor().is_some() {
            return;
        }
        if !self.file_table.read(cx).delegate().has_settled_entries() {
            return;
        }
        self.dismiss_inline_editor(FocusPolicy::KeepCurrent, window, cx);
        let Some(dest_dir) = self
            .workspaces()
            .active_tab()
            .map(|tab| tab.current_path.clone())
        else {
            return;
        };

        let payload = match self.file_ops.clipboard.get_files() {
            Ok(Some(payload)) if !payload.paths.is_empty() => payload,
            Ok(_) => {
                self.file_ops.clear_local_clipboard();
                cx.notify();
                return;
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to read file clipboard");
                self.set_file_op_error(err, cx);
                return;
            }
        };

        let progress = match payload.operation {
            ClipboardOperation::Copy => FileOpProgress::Copying,
            ClipboardOperation::Cut => FileOpProgress::Moving,
        };
        let generation = self.file_ops.begin_op(progress);
        cx.notify();

        let bg_fut = cx
            .background_executor()
            .spawn(async move { execute_paste(&payload, &dest_dir) });

        let task = cx.spawn(async move |this, cx| {
            let result = bg_fut.await;
            if let Err(err) = this.update(cx, |app, cx| {
                if !app.file_ops.finish_op(generation) {
                    return;
                }

                if result.operation == ClipboardOperation::Cut && result.all_succeeded {
                    app.file_ops.clear_local_clipboard();
                    if let Err(clear_err) = app.file_ops.clipboard.clear() {
                        tracing::warn!(
                            error = %clear_err,
                            "Failed to clear clipboard after cut/paste"
                        );
                    }
                }

                if let Some(err_msg) = result.error {
                    tracing::warn!(error = %err_msg, "Paste operation failed");
                    app.set_file_op_error(err_msg, cx);
                } else {
                    app.clear_file_op_error();
                }

                let active_matches = app
                    .workspaces()
                    .active_tab()
                    .is_some_and(|tab| paths_equal(&tab.current_path, &result.dest_dir));
                if active_matches {
                    if result.last_target.is_some() {
                        app.reload_active_after_file_op(result.last_target, result.any_dir, cx);
                    } else {
                        app.file_table.update(cx, |_, cx| cx.notify());
                    }
                } else if result.any_dir {
                    app.refresh_folder_tree_if_visible(cx);
                }
                cx.notify();
            }) {
                tracing::trace!(error = %err, "KuraApp dropped before paste completed");
            }
        });
        self.file_ops.set_task(task);
    }

    /// Moves the currently selected file or folder to the Windows Recycle Bin (`Delete`).
    pub(in crate::ui) fn delete_selected_entry(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.file_ops.is_busy() || self.inputs.entry_rename_editor().is_some() {
            return;
        }
        self.dismiss_inline_editor(FocusPolicy::KeepCurrent, window, cx);
        let Some(active_dir) = self
            .workspaces()
            .active_tab()
            .map(|tab| tab.current_path.clone())
        else {
            return;
        };

        let selected = {
            let table = self.file_table.read(cx);
            table.selected_row().and_then(|row_ix| {
                let delegate = table.delegate();
                let entry = delegate.entry(row_ix)?;
                let fallback = if row_ix + 1 < delegate.entries_len() {
                    delegate.entry(row_ix + 1).map(|e| e.path.clone())
                } else if row_ix > 0 {
                    delegate.entry(row_ix - 1).map(|e| e.path.clone())
                } else {
                    None
                };
                Some((
                    entry.path.clone(),
                    entry.name.clone(),
                    entry.is_dir,
                    fallback,
                ))
            })
        };
        let Some((target_path, entry_name, is_dir, fallback_select)) = selected else {
            return;
        };

        let generation = self.file_ops.begin_op(FileOpProgress::Deleting);
        let trasher = Arc::clone(&self.file_ops.trasher);
        let path_for_bg = target_path.clone();
        cx.notify();

        let bg_fut = cx
            .background_executor()
            .spawn(async move { trasher(&path_for_bg) });

        let task = cx.spawn(async move |this, cx| {
            let outcome = bg_fut.await;
            if let Err(err) = this.update(cx, |app, cx| {
                if !app.file_ops.finish_op(generation) {
                    return;
                }

                match outcome {
                    Ok(TrashOutcome::Trashed) => {
                        tracing::debug!(path = %target_path.display(), "Moved entry to Recycle Bin");
                        app.clear_file_op_error();
                        if app.file_ops.contains_local_path(&target_path) {
                            app.file_ops.clear_local_clipboard();
                            if let Err(clear_err) = app.file_ops.clipboard.clear() {
                                tracing::warn!(
                                    error = %clear_err,
                                    "Failed to clear clipboard after deleting staged item"
                                );
                            }
                        }

                        let active_matches = app
                            .workspaces()
                            .active_tab()
                            .is_some_and(|tab| paths_equal(&tab.current_path, &active_dir));
                        if active_matches {
                            app.reload_active_after_file_op(fallback_select, is_dir, cx);
                        } else if is_dir {
                            app.refresh_folder_tree_if_visible(cx);
                        }
                    }
                    Ok(TrashOutcome::Aborted) => {
                        tracing::debug!(path = %target_path.display(), "Recycle Bin delete aborted by user");
                    }
                    Err(err) => {
                        tracing::warn!(
                            path = %target_path.display(),
                            error = %err,
                            "Failed to delete entry to Recycle Bin"
                        );
                        app.set_file_op_error(
                            format!("Failed to delete \"{entry_name}\": {err}"),
                            cx,
                        );
                    }
                }
                cx.notify();
            }) {
                tracing::trace!(error = %err, "KuraApp dropped before delete completed");
            }
        });
        self.file_ops.set_task(task);
    }

    fn stage_selected_entry(&mut self, operation: ClipboardOperation, cx: &mut Context<Self>) {
        if self.file_ops.is_busy() || self.inputs.entry_rename_editor().is_some() {
            return;
        }
        let selected_path = {
            let table = self.file_table.read(cx);
            table
                .selected_row()
                .and_then(|row_ix| table.delegate().entry(row_ix).map(|e| e.path.clone()))
        };
        let Some(path) = selected_path else {
            return;
        };

        let payload = FileClipboardPayload {
            operation,
            paths: vec![path.clone()],
        };
        match self.file_ops.clipboard.set_files(&payload) {
            Ok(()) => {
                self.file_ops.set_local_clipboard(operation, vec![path]);
                self.clear_file_op_error();
                self.file_table.update(cx, |_, cx| cx.notify());
                cx.notify();
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to write file clipboard");
                self.set_file_op_error(err, cx);
            }
        }
    }
}

fn execute_paste(payload: &FileClipboardPayload, dest_dir: &Path) -> PasteResult {
    let mut last_target: Option<PathBuf> = None;
    let mut any_dir = false;
    let mut errors: Vec<String> = Vec::new();

    for source in &payload.paths {
        let label = display_name_for_path(source);
        match payload.operation {
            ClipboardOperation::Copy => match copy_entry(source, dest_dir) {
                Ok(target) => {
                    if std::fs::metadata(&target).is_ok_and(|m| m.is_dir()) {
                        any_dir = true;
                    }
                    last_target = Some(target);
                }
                Err(err) => errors.push(format!("Cannot paste \"{label}\": {err}")),
            },
            ClipboardOperation::Cut => match move_entry(source, dest_dir) {
                Ok(MoveOutcome::Moved(target)) => {
                    if std::fs::metadata(&target).is_ok_and(|m| m.is_dir()) {
                        any_dir = true;
                    }
                    last_target = Some(target);
                }
                Ok(MoveOutcome::NoOp(_)) => {}
                Err(err) => errors.push(format!("Cannot move \"{label}\": {err}")),
            },
        }
    }

    let all_succeeded = errors.is_empty();
    let error = match errors.len() {
        0 => None,
        1 => errors.into_iter().next(),
        n => Some(format!("{} ({} errors total)", errors[0], n)),
    };

    PasteResult {
        dest_dir: dest_dir.to_path_buf(),
        operation: payload.operation,
        last_target,
        any_dir,
        all_succeeded,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test_helpers::{flush_async, open_test_app_with_file_ops, temp_fixture_dir};
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{TestAppContext, px, size};
    use kura_core::clipboard::InMemoryClipboard;
    use std::fs;
    use std::sync::Mutex;

    fn recording_trasher(trashed: Arc<Mutex<Vec<PathBuf>>>) -> FileTrasher {
        Arc::new(move |path| {
            trashed.lock().expect("lock").push(path.to_path_buf());
            if path.is_dir() {
                fs::remove_dir_all(path).map_err(|err| FsOpError::Io(err.to_string()))?;
            } else {
                fs::remove_file(path).map_err(|err| FsOpError::Io(err.to_string()))?;
            }
            Ok(TrashOutcome::Trashed)
        })
    }

    #[gpui_kit::test]
    fn copy_and_paste_across_tabs_and_same_folder_duplicate(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("copy_a");
        let dir_b = temp_fixture_dir("copy_b");
        fs::write(dir_a.path().join("report.txt"), b"quarterly").expect("write report.txt");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir_a.path(), dir_b.path()],
            size(px(1180.0), px(760.0)),
            clipboard,
            recording_trasher(Arc::clone(&trashed)),
        );

        // Select row 0 in dir_a and Ctrl+C.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("ctrl-c", cx);
            window.render_frame(cx);
            assert!(window.find("status-bar-clipboard").visible());
            assert!(app.read(cx).error_banner().is_none());
        });

        // Switch to tab 2 (dir_b) and Ctrl+V -> copies report.txt into dir_b and selects it.
        vcx.update(|window, cx| {
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            let copied_path = dir_b.path().join("report.txt");
            assert_eq!(fs::read(&copied_path).expect("read copied"), b"quarterly");
            assert!(dir_a.path().join("report.txt").exists());
            let table = app.read(cx).file_table.read(cx);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("copied entry should be selected");
            assert!(paths_equal(&selected.path, &copied_path));
        });

        // Switch back to tab 1 (dir_a) and Ctrl+V in the same folder -> creates "report - Copy.txt".
        vcx.update(|window, cx| {
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            let dup_path = dir_a.path().join("report - Copy.txt");
            assert_eq!(fs::read(&dup_path).expect("read duplicate"), b"quarterly");
            assert!(app.read(cx).error_banner().is_none());
            assert!(trashed.lock().expect("lock").is_empty());
        });
    }

    #[gpui_kit::test]
    fn cut_and_paste_moves_entry_updates_visual_cut_state_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("cut_a");
        let dir_b = temp_fixture_dir("cut_b");
        let src_file = dir_a.path().join("draft.md");
        fs::write(&src_file, b"hello").expect("write draft.md");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir_a.path(), dir_b.path()],
            size(px(1180.0), px(760.0)),
            Arc::clone(&clipboard) as Arc<dyn FileClipboard>,
            recording_trasher(Arc::clone(&trashed)),
        );

        // Select row 0 and Ctrl+X. Verify cut state in both Light and Dark themes.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("ctrl-x", cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_path_cut(&src_file));
            assert!(window.find("status-bar-clipboard").visible());

            Theme::change(ThemeMode::Dark, Some(window), cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_path_cut(&src_file));

            Theme::change(ThemeMode::Light, Some(window), cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_path_cut(&src_file));
        });

        // Switch to dir_b and Ctrl+V -> moves file and clears cut clipboard.
        vcx.update(|window, cx| {
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            let dst_file = dir_b.path().join("draft.md");
            assert!(
                !src_file.exists(),
                "source should be removed after cut+paste"
            );
            assert_eq!(fs::read(&dst_file).expect("read moved"), b"hello");
            assert!(!app.read(cx).is_path_cut(&src_file));
            assert!(
                !clipboard.has_files(),
                "clipboard should be cleared after move"
            );
            assert!(app.read(cx).error_banner().is_none());
            assert!(trashed.lock().expect("lock").is_empty());
        });
    }

    #[gpui_kit::test]
    fn delete_selected_entry_trashes_preserves_filter_and_selects_next_row(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("delete_flow");
        let keep_other = dir.path().join("other.log");
        let alpha = dir.path().join("item_a.txt");
        let beta = dir.path().join("item_b.txt");
        fs::write(&keep_other, b"log").expect("write other");
        fs::write(&alpha, b"a").expect("write alpha");
        fs::write(&beta, b"b").expect("write beta");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir.path()],
            size(px(1180.0), px(760.0)),
            Arc::clone(&clipboard) as Arc<dyn FileClipboard>,
            recording_trasher(Arc::clone(&trashed)),
        );

        // Apply filter "item_" so only item_a.txt and item_b.txt are visible.
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("item_", cx);
            window.render_frame(cx);
            // Return focus to file_table while keeping filter active.
            app.update(cx, |app, cx| app.focus_file_table(window, cx));
            window.press("down", cx);
            // Cut item_a.txt first to verify deleting a cut item clears clipboard state.
            window.press("ctrl-x", cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_path_cut(&alpha));
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let recorded = trashed.lock().expect("lock");
            assert_eq!(recorded.len(), 1);
            assert!(paths_equal(&recorded[0], &alpha));
            assert!(!alpha.exists());
            assert!(beta.exists());
            assert!(keep_other.exists());
            assert!(!app.read(cx).is_path_cut(&alpha));
            assert!(!clipboard.has_files());

            let table = app.read(cx).file_table.read(cx);
            assert_eq!(table.delegate().filter_query(), "item_");
            assert_eq!(table.delegate().entries_len(), 1);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("next row item_b.txt should be selected");
            assert!(paths_equal(&selected.path, &beta));

            // Copy item_b.txt and then delete it -> copied clipboard state must also clear.
            window.press("ctrl-c", cx);
            window.render_frame(cx);
            assert!(clipboard.has_files());
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            assert!(!beta.exists());
            assert!(!clipboard.has_files());
            assert!(app.read(cx).file_ops.status_clipboard_label().is_none());
        });
    }

    #[gpui_kit::test]
    fn paste_collision_self_descendant_and_trash_permission_error_show_error_banner(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("err_a");
        let dir_b = temp_fixture_dir("err_b");
        let sub_a = dir_a.path().join("folder");
        fs::create_dir(&sub_a).expect("create folder");
        fs::write(dir_a.path().join("dup.txt"), b"from_a").expect("write dup a");
        fs::write(dir_b.path().join("dup.txt"), b"from_b").expect("write dup b");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let failing_trasher: FileTrasher =
            Arc::new(|_| Err(FsOpError::PermissionDenied("Access is denied".to_string())));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir_a.path(), dir_b.path()],
            size(px(1180.0), px(760.0)),
            clipboard,
            failing_trasher,
        );

        // 1. Copy dup.txt (row 1 after folder) in dir_a and paste into dir_b -> collision error banner.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("down", cx);
            window.press("ctrl-c", cx);
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.find("app-error-banner").visible());
            let banner = app.read(cx).error_banner().expect("collision error banner");
            assert!(
                banner.contains("already exists"),
                "unexpected banner: {banner}"
            );
            assert_eq!(
                fs::read(dir_b.path().join("dup.txt")).expect("read dst"),
                b"from_b",
                "existing file must not be overwritten"
            );
        });

        // 2. Delete in dir_b with failing trasher -> permission denied error banner.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.find("app-error-banner").visible());
            let banner = app
                .read(cx)
                .error_banner()
                .expect("permission error banner");
            assert!(
                banner.contains("Permission denied"),
                "unexpected banner: {banner}"
            );
        });

        // 3. Copy `folder` in dir_a, enter `folder`, and paste -> DestinationInsideSource error.
        vcx.update(|window, cx| {
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            // Select row 0 (`folder`), copy, open it with Enter.
            app.update(cx, |app, cx| {
                app.file_table.update(cx, |table, cx| {
                    table.set_selected_row(0, cx);
                });
            });
            window.press("ctrl-c", cx);
            window.press("enter", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.find("app-error-banner").visible());
            let banner = app.read(cx).error_banner().expect("self-copy error banner");
            assert!(
                banner.contains("into itself"),
                "unexpected banner: {banner}"
            );
        });
    }

    #[gpui_kit::test]
    fn file_op_shortcuts_do_not_fire_while_inline_input_is_focused(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("input_iso");
        let file = dir.path().join("keep.txt");
        fs::write(&file, b"safe").expect("write keep.txt");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir.path()],
            size(px(1180.0), px(760.0)),
            Arc::clone(&clipboard) as Arc<dyn FileClipboard>,
            recording_trasher(Arc::clone(&trashed)),
        );

        vcx.update(|window, cx| {
            window.press("down", cx);
            // Focus address bar input via Ctrl+L, then press Ctrl+C / Ctrl+X / Ctrl+V / Delete.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.press("ctrl-c", cx);
            window.press("ctrl-x", cx);
            window.press("ctrl-v", cx);
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            assert!(!clipboard.has_files(), "file clipboard must not be touched");
            assert!(trashed.lock().expect("lock").is_empty(), "must not trash");
            assert!(file.exists(), "file must remain untouched");
            assert!(app.read(cx).error_banner().is_none());
        });
    }

    #[gpui_kit::test]
    fn toolbar_file_ops_menu_works_and_renders_cleanly_at_narrow_width(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("toolbar_ops");
        let file = dir.path().join("sample.txt");
        fs::write(&file, b"abc").expect("write sample.txt");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (_app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir.path()],
            size(px(640.0), px(540.0)),
            clipboard,
            recording_trasher(Arc::clone(&trashed)),
        );

        vcx.update(|window, cx| {
            let toolbar_bounds = window.find("toolbar").bounds();
            let refresh_bounds = window.find("toolbar-refresh").bounds();
            let file_ops_bounds = window.find("toolbar-file-ops").bounds();
            assert!(window.find("toolbar-file-ops").visible());
            assert!(window.find("breadcrumb-bar").visible());
            assert!(
                file_ops_bounds.left() >= refresh_bounds.right()
                    && file_ops_bounds.right() <= toolbar_bounds.right() + px(1.0),
                "expected toolbar-file-ops at far right of toolbar ({file_ops_bounds:?} vs refresh {refresh_bounds:?}, toolbar {toolbar_bounds:?})"
            );

            // Select row 0, open file-ops dropdown menu -> Copy (Ctrl+C).
            window.press("down", cx);
            click_file_ops_menu_item(window, "Copy (Ctrl+C)", cx);
        });
        flush_async(&mut vcx);

        // Open menu again -> Paste (Ctrl+V) creates "sample - Copy.txt".
        vcx.update(|window, cx| {
            click_file_ops_menu_item(window, "Paste (Ctrl+V)", cx);
        });
        flush_async(&mut vcx);

        assert!(
            dir.path().join("sample - Copy.txt").exists(),
            "toolbar menu copy+paste should duplicate sample.txt"
        );

        // Open menu -> Delete (Del) trashes the selected duplicate ("sample - Copy.txt").
        vcx.update(|window, cx| {
            click_file_ops_menu_item(window, "Delete (Del)", cx);
        });
        flush_async(&mut vcx);

        let recorded = trashed.lock().expect("lock");
        assert_eq!(recorded.len(), 1);
        assert!(paths_equal(
            &recorded[0],
            &dir.path().join("sample - Copy.txt")
        ));
    }

    fn click_file_ops_menu_item(
        window: &mut gpui_kit::Window,
        label: &str,
        cx: &mut gpui_kit::App,
    ) {
        window.click("toolbar-file-ops", cx);
        window.render_frame(cx);
        assert!(window.find("popup-menu").visible());
        let target = window.within("popup-menu").find_by_label(label);
        assert!(
            target.visible(),
            "expected menu item `{label}` to be visible"
        );
        let center = target.bounds().center();
        window.pointer_down(center, gpui_kit::MouseButton::Left, cx);
        window.pointer_up(center, gpui_kit::MouseButton::Left, cx);
        window.render_frame(cx);
    }

    #[gpui_kit::test]
    fn delete_last_row_selects_previous_final_item_clears_selection_and_handles_aborted(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("delete_bounds");
        let first = dir.path().join("a.txt");
        let second = dir.path().join("b.txt");
        fs::write(&first, b"1").expect("write a.txt");
        fs::write(&second, b"2").expect("write b.txt");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir.path()],
            size(px(1180.0), px(760.0)),
            clipboard,
            recording_trasher(Arc::clone(&trashed)),
        );

        // Select tail row (`b.txt`) and Delete -> selection moves to previous row (`a.txt`).
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("down", cx);
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(!second.exists());
            let table = app.read(cx).file_table.read(cx);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("previous row a.txt should be selected");
            assert!(paths_equal(&selected.path, &first));

            // Delete the final remaining item -> selection becomes None without error.
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            assert!(!first.exists());
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 0);
            assert!(app.read(cx).error_banner().is_none());
        });

        // Verify TrashOutcome::Aborted leaves file intact and shows no error banner.
        let aborted_dir = temp_fixture_dir("delete_aborted");
        let keep = aborted_dir.path().join("keep.txt");
        fs::write(&keep, b"stay").expect("write keep.txt");
        let abort_trasher: FileTrasher = Arc::new(|_| Ok(TrashOutcome::Aborted));
        let (app2, mut vcx2) = open_test_app_with_file_ops(
            cx,
            &[aborted_dir.path()],
            size(px(1180.0), px(760.0)),
            Arc::new(InMemoryClipboard::new()),
            abort_trasher,
        );

        vcx2.update(|window, cx| {
            window.press("down", cx);
            window.press("delete", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx2);

        vcx2.update(|_window, cx| {
            assert!(keep.exists(), "aborted delete must leave file intact");
            assert!(
                app2.read(cx).error_banner().is_none(),
                "aborted delete must not show an error banner"
            );
        });
    }

    #[gpui_kit::test]
    fn same_folder_cut_paste_is_noop_and_external_clipboard_overwrite_clears_cut_state(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("cut_noop");
        let file = dir.path().join("doc.txt");
        fs::write(&file, b"content").expect("write doc.txt");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir.path()],
            size(px(1180.0), px(760.0)),
            Arc::clone(&clipboard) as Arc<dyn FileClipboard>,
            Arc::new(|_| Ok(TrashOutcome::Trashed)),
        );

        // Cut and immediately Paste in the same folder -> NoOp, file intact, cut state cleared.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("ctrl-x", cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_path_cut(&file));

            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(file.exists(), "same-folder cut+paste must keep file");
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert!(!app.read(cx).is_path_cut(&file));
            assert!(!clipboard.has_files());
            assert!(app.read(cx).error_banner().is_none());

            // Cut again, then simulate an external app overwriting the OS clipboard.
            window.press("ctrl-x", cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_path_cut(&file));
        });

        clipboard
            .set_files(&FileClipboardPayload {
                operation: ClipboardOperation::Copy,
                paths: vec![dir.path().join("external.txt")],
            })
            .expect("external overwrite");

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(
                !app.read(cx).is_path_cut(&file),
                "external clipboard change must invalidate local cut state"
            );
            assert!(app.read(cx).file_ops.status_clipboard_label().is_none());
        });
    }

    #[gpui_kit::test]
    fn external_multi_file_paste_handles_partial_collision_and_folder_move(
        cx: &mut TestAppContext,
    ) {
        let src_dir = temp_fixture_dir("ext_multi_src");
        let dst_dir = temp_fixture_dir("ext_multi_dst");
        let file1 = src_dir.path().join("one.txt");
        let file2 = src_dir.path().join("two.txt");
        let folder = src_dir.path().join("sub_folder");
        fs::write(&file1, b"1").expect("write one.txt");
        fs::write(&file2, b"2").expect("write two.txt");
        fs::create_dir(&folder).expect("create sub_folder");
        fs::write(folder.join("inside.txt"), b"in").expect("write inside.txt");
        // Pre-populate collision for `two.txt` in dst_dir.
        fs::write(dst_dir.path().join("two.txt"), b"existing_two").expect("write existing two");

        let clipboard = Arc::new(InMemoryClipboard::new());
        clipboard
            .set_files(&FileClipboardPayload {
                operation: ClipboardOperation::Copy,
                paths: vec![file1, file2],
            })
            .expect("stage external multi-file copy");

        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dst_dir.path()],
            size(px(1180.0), px(760.0)),
            Arc::clone(&clipboard) as Arc<dyn FileClipboard>,
            Arc::new(|_| Ok(TrashOutcome::Trashed)),
        );

        // Paste 2 external files: `one.txt` succeeds while `two.txt` reports collision without overwrite.
        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert_eq!(fs::read(dst_dir.path().join("one.txt")).expect("one"), b"1");
            assert_eq!(
                fs::read(dst_dir.path().join("two.txt")).expect("two"),
                b"existing_two"
            );
            assert!(window.find("app-error-banner").visible());
            let banner = app.read(cx).error_banner().expect("partial error banner");
            assert!(banner.contains("already exists"), "unexpected: {banner}");
        });

        // External folder move into dst_dir succeeds and clears prior error banner.
        clipboard
            .set_files(&FileClipboardPayload {
                operation: ClipboardOperation::Cut,
                paths: vec![folder.clone()],
            })
            .expect("stage external folder move");

        vcx.update(|window, cx| {
            window.press("ctrl-v", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            assert!(!folder.exists(), "source folder should be moved");
            assert_eq!(
                fs::read(dst_dir.path().join("sub_folder").join("inside.txt"))
                    .expect("moved inner"),
                b"in"
            );
            assert!(app.read(cx).error_banner().is_none());
            assert!(!clipboard.has_files());
        });
    }

    #[gpui_kit::test]
    fn shortcuts_isolate_rename_and_filter_inputs_and_toolbar_dismisses_new_folder(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("iso_all");
        let file = dir.path().join("alpha.txt");
        fs::write(&file, b"ok").expect("write alpha.txt");

        let clipboard = Arc::new(InMemoryClipboard::new());
        let trashed = Arc::new(Mutex::new(Vec::new()));
        let (app, mut vcx) = open_test_app_with_file_ops(
            cx,
            &[dir.path()],
            size(px(1180.0), px(760.0)),
            Arc::clone(&clipboard) as Arc<dyn FileClipboard>,
            recording_trasher(Arc::clone(&trashed)),
        );

        // 1. During F2 inline rename, Ctrl+C / Ctrl+X / Ctrl+V / Delete must not trigger file ops.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("f2", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_some());
            window.press("ctrl-c", cx);
            window.press("ctrl-x", cx);
            window.press("ctrl-v", cx);
            window.press("delete", cx);
            window.press("escape", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        assert!(!clipboard.has_files());
        assert!(trashed.lock().expect("lock").is_empty());
        assert!(file.exists());

        // 2. During Ctrl+F filter input, Ctrl+C / Ctrl+X / Ctrl+V / Delete must not trigger file ops.
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.press("ctrl-c", cx);
            window.press("ctrl-x", cx);
            window.press("ctrl-v", cx);
            window.press("delete", cx);
            window.press("escape", cx);
            window.render_frame(cx);
        });
        flush_async(&mut vcx);

        assert!(!clipboard.has_files());
        assert!(trashed.lock().expect("lock").is_empty());
        assert!(file.exists());

        // 3. Opening Ctrl+Shift+N new-folder bar then triggering Delete via toolbar menu
        //    dismisses the new-folder bar and deletes the selected item cleanly.
        vcx.update(|window, cx| {
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            assert!(window.find("new-folder-bar").visible());
            click_file_ops_menu_item(window, "Delete (Del)", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            assert!(app.read(cx).inputs.new_folder_editor().is_none());
            assert!(!file.exists());
            assert_eq!(trashed.lock().expect("lock").len(), 1);
        });
    }
}
