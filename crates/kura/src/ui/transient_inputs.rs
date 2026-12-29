use super::app::KuraApp;
use super::file_ops::{EntryRenameEditor, NewFolderEditor};
use super::filter_bar::FileFilterBar;
use super::quick_switcher::QuickSwitcher;
use super::toolbar::AddressBarEditor;
use super::workspaces::WorkspaceNameEditor;
use gpui_kit::{App, Context, Window};
use kura_core::model::WorkspaceId;

/// Identifies a mutually exclusive inline editor managed by [`TransientInputs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InlineEditorKind {
    WorkspaceName,
    AddressBar,
    NewFolder,
    EntryRename,
}

/// Mutually exclusive inline editors that cannot be active simultaneously.
///
/// [`FileFilterBar`] is intentionally stored alongside rather than inside this enum
/// so opening the address bar, creating a folder, or renaming preserves an active folder filter.
enum InlineEditor {
    WorkspaceName(WorkspaceNameEditor),
    AddressBar(AddressBarEditor),
    NewFolder(NewFolderEditor),
    EntryRename(EntryRenameEditor),
}

impl InlineEditor {
    fn kind(&self) -> InlineEditorKind {
        match self {
            Self::WorkspaceName(_) => InlineEditorKind::WorkspaceName,
            Self::AddressBar(_) => InlineEditorKind::AddressBar,
            Self::NewFolder(_) => InlineEditorKind::NewFolder,
            Self::EntryRename(_) => InlineEditorKind::EntryRename,
        }
    }

    fn is_focused(&self, window: &Window, cx: &App) -> bool {
        match self {
            Self::WorkspaceName(editor) => editor.is_focused(window, cx),
            Self::AddressBar(editor) => editor.is_focused(window, cx),
            Self::NewFolder(editor) => editor.is_focused(window, cx),
            Self::EntryRename(editor) => editor.is_focused(window, cx),
        }
    }
}

/// Controls whether dismissing a transient input restores keyboard focus to `file_table`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FocusPolicy {
    /// Return keyboard focus to `file_table` (e.g., Enter, Escape, or keyboard shortcuts).
    RestoreFileTable,
    /// Leave focus where it is (e.g., Blur, click-outside, or before focusing another input).
    KeepCurrent,
}

/// Outcome of dismissing an active [`InlineEditor`] before a state-mutating command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct DismissedEditor {
    /// Whether committing the dismissed editor mutated persisted workspace state.
    pub(super) persisted_change: bool,
    /// Whether an exclusive inline editor was open before dismissal.
    pub(super) was_open: bool,
    /// Whether the dismissed editor held keyboard focus before dismissal.
    pub(super) was_focused: bool,
}

/// Owns and mediates Kura's transient input UIs (exclusive inline editors, the quick switcher
/// modal palette, and the per-tab filter bar).
#[derive(Default)]
pub(super) struct TransientInputs {
    inline_editor: Option<InlineEditor>,
    quick_switcher: Option<QuickSwitcher>,
    file_filter: Option<FileFilterBar>,
}

impl TransientInputs {
    pub(super) fn workspace_editor(&self) -> Option<&WorkspaceNameEditor> {
        match &self.inline_editor {
            Some(InlineEditor::WorkspaceName(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn address_bar_editor(&self) -> Option<&AddressBarEditor> {
        match &self.inline_editor {
            Some(InlineEditor::AddressBar(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn address_bar_editor_mut(&mut self) -> Option<&mut AddressBarEditor> {
        match &mut self.inline_editor {
            Some(InlineEditor::AddressBar(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn new_folder_editor(&self) -> Option<&NewFolderEditor> {
        match &self.inline_editor {
            Some(InlineEditor::NewFolder(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn new_folder_editor_mut(&mut self) -> Option<&mut NewFolderEditor> {
        match &mut self.inline_editor {
            Some(InlineEditor::NewFolder(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn entry_rename_editor(&self) -> Option<&EntryRenameEditor> {
        match &self.inline_editor {
            Some(InlineEditor::EntryRename(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn entry_rename_editor_mut(&mut self) -> Option<&mut EntryRenameEditor> {
        match &mut self.inline_editor {
            Some(InlineEditor::EntryRename(editor)) => Some(editor),
            _ => None,
        }
    }

    pub(super) fn quick_switcher(&self) -> Option<&QuickSwitcher> {
        self.quick_switcher.as_ref()
    }

    pub(super) fn quick_switcher_mut(&mut self) -> Option<&mut QuickSwitcher> {
        self.quick_switcher.as_mut()
    }

    pub(super) fn has_quick_switcher(&self) -> bool {
        self.quick_switcher.is_some()
    }

    pub(super) fn set_quick_switcher(&mut self, switcher: QuickSwitcher) {
        self.quick_switcher = Some(switcher);
    }

    pub(super) fn clear_quick_switcher(&mut self) -> bool {
        self.quick_switcher.take().is_some()
    }

    pub(super) fn file_filter(&self) -> Option<&FileFilterBar> {
        self.file_filter.as_ref()
    }

    pub(super) fn has_file_filter(&self) -> bool {
        self.file_filter.is_some()
    }

    pub(super) fn is_file_filter_focused(&self, window: &Window, cx: &App) -> bool {
        self.file_filter
            .as_ref()
            .is_some_and(|filter| filter.is_focused(window, cx))
    }

    pub(super) fn set_workspace_editor(&mut self, editor: WorkspaceNameEditor) {
        debug_assert!(
            self.inline_editor.is_none(),
            "dismiss_inline_editor must be called before installing a new InlineEditor"
        );
        self.inline_editor = Some(InlineEditor::WorkspaceName(editor));
    }

    pub(super) fn set_address_bar_editor(&mut self, editor: AddressBarEditor) {
        debug_assert!(
            self.inline_editor.is_none(),
            "dismiss_inline_editor must be called before installing a new InlineEditor"
        );
        self.inline_editor = Some(InlineEditor::AddressBar(editor));
    }

    pub(super) fn set_new_folder_editor(&mut self, editor: NewFolderEditor) {
        debug_assert!(
            self.inline_editor.is_none(),
            "dismiss_inline_editor must be called before installing a new InlineEditor"
        );
        self.inline_editor = Some(InlineEditor::NewFolder(editor));
    }

    pub(super) fn set_entry_rename_editor(&mut self, editor: EntryRenameEditor) {
        debug_assert!(
            self.inline_editor.is_none(),
            "dismiss_inline_editor must be called before installing a new InlineEditor"
        );
        self.inline_editor = Some(InlineEditor::EntryRename(editor));
    }

    pub(super) fn clear_entry_rename_editor(&mut self) -> bool {
        if matches!(self.inline_editor, Some(InlineEditor::EntryRename(_))) {
            self.inline_editor = None;
            true
        } else {
            false
        }
    }

    pub(super) fn set_file_filter(&mut self, filter: FileFilterBar) {
        self.file_filter = Some(filter);
    }

    pub(super) fn clear_file_filter(&mut self) -> bool {
        self.file_filter.take().is_some()
    }

    fn take_inline_editor(&mut self) -> Option<InlineEditor> {
        self.inline_editor.take()
    }
}

impl KuraApp {
    /// Dismisses any active exclusive inline editor using its default policy
    /// (commit workspace rename, cancel address bar) and persists/notifies as needed.
    pub(super) fn dismiss_inline_editor(
        &mut self,
        focus: FocusPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        if !dismissed.was_open {
            return;
        }
        if dismissed.persisted_change {
            self.persist_and_notify(cx);
        } else {
            cx.notify();
        }
        if focus == FocusPolicy::RestoreFileTable {
            self.focus_file_table(window, cx);
        }
    }

    /// Cancels the active exclusive inline editor if it matches `kind`, without committing edits.
    ///
    /// Matching `kind` prevents a late `Blur` or `on_mouse_down_out` callback from an outgoing
    /// editor from accidentally discarding a newly opened editor of another kind.
    pub(super) fn cancel_inline_editor(
        &mut self,
        kind: InlineEditorKind,
        focus: FocusPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .inputs
            .inline_editor
            .as_ref()
            .is_some_and(|editor| editor.kind() == kind)
        {
            return;
        }
        if let Some(editor) = self.inputs.take_inline_editor() {
            if matches!(editor, InlineEditor::EntryRename(_)) {
                self.file_table.update(cx, |_, cx| cx.notify());
            }
            if focus == FocusPolicy::RestoreFileTable {
                self.focus_file_table(window, cx);
            }
            cx.notify();
        }
    }

    /// Commits an active workspace rename editor, persisting if the name changed.
    pub(super) fn commit_workspace_rename(
        &mut self,
        focus: FocusPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(
            self.inputs.inline_editor,
            Some(InlineEditor::WorkspaceName(_))
        ) {
            return;
        }
        let Some(InlineEditor::WorkspaceName(editor)) = self.inputs.take_inline_editor() else {
            return;
        };
        if self.rename_workspace_value(editor.workspace_id(), &editor.value(cx)) {
            self.persist_and_notify(cx);
        } else {
            cx.notify();
        }
        if focus == FocusPolicy::RestoreFileTable {
            self.focus_file_table(window, cx);
        }
    }

    /// Dismisses any active exclusive inline editor or quick switcher prior to a
    /// workspace/tab/navigation mutation without persisting yet, so the caller can
    /// coalesce persistence into a single save.
    pub(super) fn dismiss_inline_editor_for_mutation(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> DismissedEditor {
        let switcher_dismissed = self.inputs.quick_switcher.take().map(|switcher| {
            let was_focused = switcher.is_focused(window, cx);
            DismissedEditor {
                persisted_change: false,
                was_open: true,
                was_focused,
            }
        });

        let Some(editor) = self.inputs.take_inline_editor() else {
            return switcher_dismissed.unwrap_or_default();
        };
        let was_focused =
            editor.is_focused(window, cx) || switcher_dismissed.is_some_and(|s| s.was_focused);
        let persisted_change = match editor {
            InlineEditor::WorkspaceName(ws_editor) => {
                self.rename_workspace_value(ws_editor.workspace_id(), &ws_editor.value(cx))
            }
            InlineEditor::EntryRename(_) => {
                self.file_table.update(cx, |_, cx| cx.notify());
                false
            }
            InlineEditor::AddressBar(_) | InlineEditor::NewFolder(_) => false,
        };
        DismissedEditor {
            persisted_change,
            was_open: true,
            was_focused,
        }
    }

    /// Dismisses any active exclusive inline editor when deleting `deleted_id`.
    ///
    /// Discards the edit if `deleted_id` itself is being renamed; otherwise commits
    /// another workspace's rename or cancels the address bar / file-ops editor.
    pub(super) fn dismiss_inline_editor_for_deleted_workspace(
        &mut self,
        deleted_id: WorkspaceId,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> DismissedEditor {
        if self
            .inputs
            .workspace_editor()
            .is_some_and(|editor| editor.workspace_id() == deleted_id)
        {
            let Some(editor) = self.inputs.take_inline_editor() else {
                return DismissedEditor::default();
            };
            return DismissedEditor {
                persisted_change: false,
                was_open: true,
                was_focused: editor.is_focused(window, cx),
            };
        }
        self.dismiss_inline_editor_for_mutation(window, cx)
    }

    /// Commits any active workspace rename when the Workspaces sidebar section is hidden,
    /// restoring focus to `file_table` if the hidden editor held keyboard focus.
    pub(super) fn commit_workspace_editor_if_hidden(&mut self, window: &mut Window, cx: &mut App) {
        if !matches!(
            self.inputs.inline_editor,
            Some(InlineEditor::WorkspaceName(_))
        ) {
            return;
        }
        let Some(InlineEditor::WorkspaceName(editor)) = self.inputs.take_inline_editor() else {
            return;
        };
        let was_focused = editor.is_focused(window, cx);
        let _ = self.rename_workspace_value(editor.workspace_id(), &editor.value(cx));
        if was_focused {
            self.focus_file_table(window, cx);
        }
    }

    /// Restores keyboard focus to `file_table` after a navigation, tab, or workspace command
    /// when a focused inline editor was dismissed or a focused filter bar was unmounted/replaced.
    ///
    /// No-op transitions (e.g., `Ctrl+W` on the last remaining tab) leave filter focus untouched.
    pub(super) fn restore_focus_after_view_change(
        &self,
        dismissed: DismissedEditor,
        filter_was_focused: bool,
        view_changed: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if dismissed.was_focused || (filter_was_focused && view_changed) {
            self.focus_file_table(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{
        flush_async, open_test_app, open_test_app_with_session, temp_fixture_dir,
    };
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Focusable as _, TestAppContext};
    use kura_core::path::display_name_for_path;
    use kura_core::session::{PersistedTab, PersistedWorkspace, SessionData};
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::Path;

    fn persisted_tab(path: &Path) -> PersistedTab {
        PersistedTab {
            title: display_name_for_path(path),
            current_path: path.to_path_buf(),
        }
    }

    #[gpui_kit::test]
    fn noop_tab_shortcuts_on_single_tab_preserve_file_filter_focus(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("ti_noop_filter");
        fs::write(dir.path().join("alpha.txt"), b"a").expect("write alpha");
        fs::write(dir.path().join("beta.txt"), b"b").expect("write beta");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("alpha", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.is_file_filter_focused(window, cx));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // On a single tab, Ctrl+W / Ctrl+Tab / Ctrl+Shift+Tab are no-ops and must not
            // close the filter bar or steal keyboard focus from the filter input.
            window.press("ctrl-w", cx);
            window.press("ctrl-tab", cx);
            window.press("ctrl-shift-tab", cx);
            window.render_frame(cx);

            assert_eq!(app.read(cx).workspaces().tab_count(), 1);
            assert!(window.find("file-filter-bar").visible());
            assert!(app.read(cx).inputs.is_file_filter_focused(window, cx));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn exclusive_inline_editors_preserve_active_file_filter_and_restore_table_focus_on_escape(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("ti_coexist");
        fs::write(dir.path().join("invoice_01.pdf"), b"1").expect("write invoice");
        fs::write(dir.path().join("notes.txt"), b"2").expect("write notes");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);
        let ws_id = vcx.update(|_window, cx| app.read(cx).workspaces().active_workspace_id());

        // Filter to "invoice".
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("invoice", cx);
        });

        // 1. Opening address bar via Ctrl+L keeps the filter bar visible and filtered.
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            window.press("ctrl-l", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_some());
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Escape closes address bar and returns focus to file_table while keeping filter active.
            window.press("escape", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // 2. Starting workspace rename also keeps the filter bar visible and filtered.
            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.workspace_editor().is_some());
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            window.press("escape", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn mouse_tab_and_workspace_switches_restore_focus_and_mount_filter_immediately(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("ti_mouse_a");
        let dir_b = temp_fixture_dir("ti_mouse_b");
        let dir_c = temp_fixture_dir("ti_mouse_c");
        fs::write(dir_a.path().join("report_a.txt"), b"a").expect("write report_a");
        fs::write(dir_a.path().join("other_a.txt"), b"o").expect("write other_a");
        fs::write(dir_b.path().join("spec_b.md"), b"b").expect("write spec_b");
        fs::write(dir_c.path().join("todo_c.txt"), b"c").expect("write todo_c");

        let session = SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Work".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(dir_a.path()), persisted_tab(dir_b.path())],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Personal".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(dir_c.path())],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };

        let (app, _saved, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id, tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let mgr = app.read(cx).workspaces();
            let ws_list = mgr.workspaces();
            let tabs = mgr.tabs();
            (ws_list[0].id(), ws_list[1].id(), tabs[0].id, tabs[1].id)
        });

        // Focus filter input on WS1 Tab A.
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("report", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.is_file_filter_focused(window, cx));

            // Click Tab B -> filter clears and keyboard navigation resumes immediately via Down.
            window.click(("tab-item", tab_b_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(app.read(cx).inputs.file_filter().is_none());
            window.press("down", cx);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));

            // Click Tab A -> filter bar is mounted immediately (no Pending deferral) without
            // stealing focus into the filter input.
            window.click(("tab-item", tab_a_id.0), cx);
            assert_eq!(
                app.read(cx)
                    .inputs
                    .file_filter()
                    .expect("filter mounted immediately on tab switch")
                    .value(cx),
                "report"
            );
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert!(!app.read(cx).inputs.is_file_filter_focused(window, cx));

            // Re-focus filter input, then click WS2 -> filter clears and Down focuses file_table.
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.is_file_filter_focused(window, cx));

            window.click(("workspace-item", ws2_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(app.read(cx).inputs.file_filter().is_none());
            window.press("down", cx);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));

            // Click WS1 -> WS1 Tab A filter bar is mounted immediately without stealing focus.
            window.click(("workspace-item", ws1_id.0), cx);
            assert_eq!(
                app.read(cx)
                    .inputs
                    .file_filter()
                    .expect("filter mounted immediately on workspace switch")
                    .value(cx),
                "report"
            );
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert!(!app.read(cx).inputs.is_file_filter_focused(window, cx));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn deleting_workspace_discards_self_rename_and_commits_other_workspace_rename(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("ti_del_a");
        let dir_b = temp_fixture_dir("ti_del_b");
        let dir_c = temp_fixture_dir("ti_del_c");

        let session = SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "One".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(dir_a.path())],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Two".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(dir_b.path())],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Three".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(dir_c.path())],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };

        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id, ws3_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces().workspaces();
            (list[0].id(), list[1].id(), list[2].id())
        });

        // 1. Start renaming WS1, then delete WS2 -> WS1's pending rename is committed.
        vcx.update(|window, cx| {
            window.click(("workspace-rename", ws1_id.0), cx);
            window.render_frame(cx);
            window.input("RenamedOne", cx);
            app.update(cx, |app, cx| app.delete_workspace(ws2_id, window, cx));
            window.render_frame(cx);

            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert_eq!(app.read(cx).workspaces().workspace_count(), 2);
            assert_eq!(
                app.read(cx)
                    .workspaces()
                    .workspace(ws1_id)
                    .expect("ws1")
                    .name(),
                "RenamedOne"
            );
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(
                saved_sessions.borrow().last().expect("saved").workspaces[0].name,
                "RenamedOne"
            );

            // 2. Start renaming WS3, then delete WS3 itself -> edit is discarded cleanly.
            window.click(("workspace-rename", ws3_id.0), cx);
            window.render_frame(cx);
            window.input("AboutToBeDeleted", cx);
            app.update(cx, |app, cx| app.delete_workspace(ws3_id, window, cx));
            window.render_frame(cx);

            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert_eq!(app.read(cx).workspaces().workspace_count(), 1);
            assert!(app.read(cx).workspaces().workspace(ws3_id).is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn cancel_inline_editor_ignores_mismatched_editor_kind(cx: &mut TestAppContext) {
        use super::{FocusPolicy, InlineEditorKind};

        let dir = temp_fixture_dir("ti_mismatch");
        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);
        let ws_id = vcx.update(|_window, cx| app.read(cx).workspaces().active_workspace_id());

        vcx.update(|window, cx| {
            // Open workspace rename editor; a stale AddressBar cancel must be ignored.
            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.workspace_editor().is_some());

            app.update(cx, |app, cx| {
                app.cancel_inline_editor(
                    InlineEditorKind::AddressBar,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
            });
            assert!(app.read(cx).inputs.workspace_editor().is_some());

            // Matching WorkspaceName cancel dismisses it and restores focus to file_table.
            app.update(cx, |app, cx| {
                app.cancel_inline_editor(
                    InlineEditorKind::WorkspaceName,
                    FocusPolicy::RestoreFileTable,
                    window,
                    cx,
                );
            });
            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(opened_files.borrow().is_empty());
        });
    }
}
