use super::app::KuraApp;
use super::quick_switcher::QUICK_SWITCHER_KEY_CONTEXT;
use gpui_kit::{App, Context, Focusable as _, Global, KeyBinding, Window, actions};
use kura_core::external_app::ExternalApp;

/// Key context attached to Kura's root view for application-wide shortcuts.
pub(crate) const APP_KEY_CONTEXT: &str = "KuraApp";

const FILE_LIST_FALLBACK_CONTEXT: &str =
    "KuraApp && !DataTable && !Tree && !Input && !PopupMenu && !QuickSwitcher";
const NAV_KEY_CONTEXT: &str = "KuraApp && !Input && !PopupMenu && !QuickSwitcher";

actions!(
    kura,
    [
        ActivateSelectedEntry,
        CreateFolder,
        RenameSelectedEntry,
        CopySelectedEntry,
        CutSelectedEntry,
        PasteEntries,
        DeleteSelectedEntry,
        OpenInZed,
        OpenInTerminal,
        OpenInExplorer,
        FocusAddressBar,
        OpenFileFilter,
        ClearFileFilter,
        ToggleQuickSwitcher,
        QuickSwitcherMoveUp,
        QuickSwitcherMoveDown,
        QuickSwitcherConfirm,
        QuickSwitcherClose,
        FocusFileListUp,
        FocusFileListDown,
        NavigateUp,
        NavigateBack,
        NavigateForward,
        NewTab,
        CloseActiveTab,
        NextTab,
        PrevTab,
    ]
);

struct KeybindingsRegistered;

impl Global for KeybindingsRegistered {}

/// Registers Kura's keyboard shortcuts once per GPUI `App` instance.
///
/// Must be called after `gpui_kit::init(cx)` so component key contexts (`DataTable`,
/// `Tree`, `Input`, `PopupMenu`) are already initialized.
pub(crate) fn init(cx: &mut App) {
    if cx.has_global::<KeybindingsRegistered>() {
        return;
    }
    cx.set_global(KeybindingsRegistered);

    cx.bind_keys([
        KeyBinding::new("enter", ActivateSelectedEntry, Some("DataTable && !Input")),
        KeyBinding::new("ctrl-shift-n", CreateFolder, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("f2", RenameSelectedEntry, Some("DataTable && !Input")),
        KeyBinding::new("f2", RenameSelectedEntry, Some(FILE_LIST_FALLBACK_CONTEXT)),
        KeyBinding::new("ctrl-c", CopySelectedEntry, Some("DataTable && !Input")),
        KeyBinding::new(
            "ctrl-c",
            CopySelectedEntry,
            Some(FILE_LIST_FALLBACK_CONTEXT),
        ),
        KeyBinding::new("ctrl-x", CutSelectedEntry, Some("DataTable && !Input")),
        KeyBinding::new("ctrl-x", CutSelectedEntry, Some(FILE_LIST_FALLBACK_CONTEXT)),
        KeyBinding::new("ctrl-v", PasteEntries, Some("DataTable && !Input")),
        KeyBinding::new("ctrl-v", PasteEntries, Some(FILE_LIST_FALLBACK_CONTEXT)),
        KeyBinding::new("delete", DeleteSelectedEntry, Some("DataTable && !Input")),
        KeyBinding::new(
            "delete",
            DeleteSelectedEntry,
            Some(FILE_LIST_FALLBACK_CONTEXT),
        ),
        KeyBinding::new("up", FocusFileListUp, Some(FILE_LIST_FALLBACK_CONTEXT)),
        KeyBinding::new("down", FocusFileListDown, Some(FILE_LIST_FALLBACK_CONTEXT)),
        KeyBinding::new("backspace", NavigateUp, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("alt-up", NavigateUp, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("alt-left", NavigateBack, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("alt-right", NavigateForward, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("alt-shift-z", OpenInZed, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("alt-shift-t", OpenInTerminal, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("alt-shift-e", OpenInExplorer, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("ctrl-l", FocusAddressBar, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("ctrl-f", OpenFileFilter, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("ctrl-k", ToggleQuickSwitcher, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("up", QuickSwitcherMoveUp, Some(QUICK_SWITCHER_KEY_CONTEXT)),
        KeyBinding::new(
            "down",
            QuickSwitcherMoveDown,
            Some(QUICK_SWITCHER_KEY_CONTEXT),
        ),
        KeyBinding::new(
            "enter",
            QuickSwitcherConfirm,
            Some(QUICK_SWITCHER_KEY_CONTEXT),
        ),
        KeyBinding::new(
            "escape",
            QuickSwitcherClose,
            Some(QUICK_SWITCHER_KEY_CONTEXT),
        ),
        KeyBinding::new("/", OpenFileFilter, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("escape", ClearFileFilter, Some("DataTable")),
        KeyBinding::new("escape", ClearFileFilter, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("ctrl-t", NewTab, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("ctrl-w", CloseActiveTab, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("ctrl-tab", NextTab, Some(APP_KEY_CONTEXT)),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some(APP_KEY_CONTEXT)),
    ]);
}

impl KuraApp {
    /// Moves keyboard focus to the file list table.
    pub(super) fn focus_file_table(&self, window: &mut Window, cx: &mut App) {
        let handle = self.file_table.focus_handle(cx);
        window.focus(&handle, cx);
    }

    pub(super) fn on_action_activate_selected(
        &mut self,
        _: &ActivateSelectedEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inputs.entry_rename_editor().is_some() {
            return;
        }
        self.activate_selected_entry(window, cx);
    }

    pub(super) fn on_action_create_folder(
        &mut self,
        _: &CreateFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_new_folder(window, cx);
    }

    pub(super) fn on_action_rename_selected(
        &mut self,
        _: &RenameSelectedEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_rename_selected(window, cx);
    }

    pub(super) fn on_action_copy_selected(
        &mut self,
        _: &CopySelectedEntry,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_entry(cx);
    }

    pub(super) fn on_action_cut_selected(
        &mut self,
        _: &CutSelectedEntry,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cut_selected_entry(cx);
    }

    pub(super) fn on_action_paste_entries(
        &mut self,
        _: &PasteEntries,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_entries(window, cx);
    }

    pub(super) fn on_action_delete_selected(
        &mut self,
        _: &DeleteSelectedEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_selected_entry(window, cx);
    }

    pub(super) fn on_action_open_in_zed(
        &mut self,
        _: &OpenInZed,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_active_target_in_external_app(ExternalApp::Zed, cx);
    }

    pub(super) fn on_action_open_in_terminal(
        &mut self,
        _: &OpenInTerminal,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_active_target_in_external_app(ExternalApp::Terminal, cx);
    }

    pub(super) fn on_action_open_in_explorer(
        &mut self,
        _: &OpenInExplorer,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_active_target_in_external_app(ExternalApp::Explorer, cx);
    }

    pub(super) fn on_action_focus_address_bar(
        &mut self,
        _: &FocusAddressBar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_address_bar_edit(window, cx);
    }

    pub(super) fn on_action_open_file_filter(
        &mut self,
        _: &OpenFileFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_filter(window, cx);
    }

    pub(super) fn on_action_toggle_quick_switcher(
        &mut self,
        _: &ToggleQuickSwitcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_quick_switcher(window, cx);
    }

    pub(super) fn on_action_clear_file_filter(
        &mut self,
        _: &ClearFileFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inputs.has_file_filter() || self.file_table.read(cx).delegate().is_filtered() {
            self.close_file_filter(window, cx);
        } else {
            self.file_table.update(cx, |table, cx| {
                table.clear_selection(cx);
            });
        }
    }

    pub(super) fn on_action_focus_file_list_up(
        &mut self,
        _: &FocusFileListUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_file_table(window, cx);
        self.step_file_table_selection(false, cx);
    }

    pub(super) fn on_action_focus_file_list_down(
        &mut self,
        _: &FocusFileListDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_file_table(window, cx);
        self.step_file_table_selection(true, cx);
    }

    pub(super) fn on_action_navigate_up(
        &mut self,
        _: &NavigateUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_up(window, cx);
    }

    pub(super) fn on_action_navigate_back(
        &mut self,
        _: &NavigateBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_back(window, cx);
    }

    pub(super) fn on_action_navigate_forward(
        &mut self,
        _: &NavigateForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_forward(window, cx);
    }

    pub(super) fn on_action_new_tab(
        &mut self,
        _: &NewTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_new_tab(window, cx);
    }

    pub(super) fn on_action_close_active_tab(
        &mut self,
        _: &CloseActiveTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_active_tab(window, cx);
    }

    pub(super) fn on_action_next_tab(
        &mut self,
        _: &NextTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_next_tab(window, cx);
    }

    pub(super) fn on_action_prev_tab(
        &mut self,
        _: &PrevTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_prev_tab(window, cx);
    }

    fn step_file_table_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        self.file_table.update(cx, |table, cx| {
            let count = table.delegate().entries_len();
            if count == 0 {
                return;
            }
            let target = if down {
                table
                    .selected_row()
                    .map_or(0, |row| (row + 1).min(count - 1))
            } else {
                table.selected_row().map_or(0, |row| row.saturating_sub(1))
            };
            table.set_selected_row(target, cx);
            table.scroll_to_row(target, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::app::KuraApp;
    use crate::ui::test_helpers::{
        flush_async, open_test_app, open_test_app_with_session, open_test_app_with_workspace,
        temp_fixture_dir, workspace_from_paths,
    };
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{App, Entity, Focusable as _, Pixels, TestAppContext, px};
    use kura_core::path::{display_name_for_path, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::Path;

    fn table_scroll_y(app: &Entity<KuraApp>, cx: &App) -> Pixels {
        app.read(cx)
            .file_table
            .read(cx)
            .vertical_scroll_handle
            .0
            .borrow()
            .base_handle
            .offset()
            .y
    }

    fn single_ws_session(tabs: &[&Path], active_index: usize) -> SessionData {
        SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: tabs
                    .iter()
                    .map(|p| PersistedTab {
                        title: display_name_for_path(p),
                        current_path: p.to_path_buf(),
                    })
                    .collect(),
                active_index,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        }
    }

    #[gpui_kit::test]
    fn arrow_keys_move_selection_and_scroll_table_from_startup_without_clicking(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("kbd_arrows");
        for i in 0..60 {
            fs::write(dir.path().join(format!("item_{i:02}.txt")), b"x")
                .expect("write numbered file");
        }

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        vcx.update(|window, cx| {
            // Startup focuses file_table with no initial row selected.
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
            assert_eq!(table_scroll_y(&app, cx), px(0.0));

            // Pressing Down selects row 0; pressing Up clamps at row 0.
            window.press("down", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
            window.press("up", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));

            // Pressing Down past the viewport scrolls the table down to keep selection visible.
            for _ in 0..35 {
                window.press("down", cx);
            }
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(35));
            let scrolled_down_y = table_scroll_y(&app, cx);
            assert!(
                scrolled_down_y < px(0.0),
                "expected vertical scroll to follow selection down, got {scrolled_down_y:?}"
            );

            // Pressing Down past the last entry clamps at row 59 (no wrap-around).
            for _ in 0..30 {
                window.press("down", cx);
            }
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(59));

            // Pressing Up all the way back to row 0 scrolls back to the top.
            for _ in 0..60 {
                window.press("up", cx);
            }
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
            assert_eq!(table_scroll_y(&app, cx), px(0.0));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn enter_opens_selected_folder_and_launches_selected_file(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("kbd_enter");
        let sub_dir = root.path().join("alpha_dir");
        let empty_dir = root.path().join("empty_dir");
        fs::create_dir(&sub_dir).expect("create alpha_dir");
        fs::create_dir(&empty_dir).expect("create empty_dir");
        let child_file = sub_dir.join("child.txt");
        fs::write(&child_file, b"hello").expect("write child.txt");
        fs::write(root.path().join("readme.txt"), b"root").expect("write readme.txt");

        let ws = workspace_from_paths(&[], &[root.path(), &empty_dir]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            // Enter with no selected row is a no-op.
            window.press("enter", cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());

            // Row 0 is `alpha_dir` -> Enter navigates into it and clears selection.
            window.press("down", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
            window.press("enter", cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_dir
            ));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());

            // Row 0 in `alpha_dir` is `child.txt` -> Enter opens it via file_opener.
            window.press("down", cx);
            window.press("enter", cx);
            let opened = opened_files.borrow();
            assert_eq!(opened.len(), 1);
            assert!(paths_equal(&opened[0], &child_file));
        });

        // Switch to empty tab: Up / Down / Enter are safe no-ops.
        vcx.update(|window, cx| {
            window.press("ctrl-tab", cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &empty_dir
            ));
            let saves_before = saved_sessions.borrow().len();
            window.press("down", cx);
            window.press("up", cx);
            window.press("enter", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
            assert_eq!(saved_sessions.borrow().len(), saves_before);
            assert_eq!(opened_files.borrow().len(), 1);
        });
    }

    #[gpui_kit::test]
    fn backspace_alt_up_and_alt_arrows_navigate_parent_and_history(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("kbd_nav");
        let parent = root.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).expect("create parent/child");

        let ws = workspace_from_paths(&[], &[&child]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            // Backspace -> parent
            window.press("backspace", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &parent
            ));

            // Alt+Up -> root
            window.press("alt-up", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));

            // Alt+Left -> back to parent, then back to child
            window.press("alt-left", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &parent
            ));
            window.press("alt-left", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &child
            ));

            // Alt+Left with empty back_stack is a no-op.
            let saves_at_start = saved_sessions.borrow().len();
            window.press("alt-left", cx);
            assert_eq!(saved_sessions.borrow().len(), saves_at_start);

            // Alt+Right -> forward to parent, then forward to root.
            window.press("alt-right", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &parent
            ));
            window.press("alt-right", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));

            // Alt+Right with empty forward_stack is a no-op.
            let saves_at_end = saved_sessions.borrow().len();
            window.press("alt-right", cx);
            assert_eq!(saved_sessions.borrow().len(), saves_at_end);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn ctrl_tab_shortcuts_create_cycle_and_close_tabs_with_last_tab_protection(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("kbd_tab_a");
        let dir_b = temp_fixture_dir("kbd_tab_b");
        fs::write(dir_a.path().join("a.txt"), b"a").expect("write a.txt");
        fs::write(dir_b.path().join("b.txt"), b"b").expect("write b.txt");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let (tab_a, tab_b) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[1].id)
        });

        let tab_c = vcx.update(|window, cx| {
            // Ctrl+T duplicates active folder into a 3rd tab and activates it.
            window.press("ctrl-t", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 3);
            let tab_c = app.read(cx).workspaces().active_tab_id();
            assert_ne!(tab_c, tab_a);
            assert_ne!(tab_c, tab_b);

            // Ctrl+Tab wraps from last (tab_c) -> first (tab_a) -> second (tab_b).
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a);

            window.press("ctrl-tab", cx);
            tab_c
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b);
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("b.txt")
            );

            // Ctrl+Shift+Tab cycles backward and wraps from first -> last.
            window.press("ctrl-shift-tab", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a);

            window.press("ctrl-shift-tab", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_c);

            // Ctrl+W closes active tab (tab_c -> tab_b, then tab_b -> tab_a).
            window.press("ctrl-w", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 2);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b);

            window.press("ctrl-w", cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert_eq!(app.read(cx).workspaces().tab_count(), 1);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a);
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("a.txt")
            );

            // Last remaining tab is protected against Ctrl+W, and Ctrl+Tab/Shift+Tab are no-ops.
            let saves_with_one_tab = saved_sessions.borrow().len();
            window.press("ctrl-w", cx);
            window.press("ctrl-tab", cx);
            window.press("ctrl-shift-tab", cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 1);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a);
            assert_eq!(saved_sessions.borrow().len(), saves_with_one_tab);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn shortcuts_and_arrow_fallback_continue_working_after_clicking_chrome(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("kbd_chrome_a");
        let dir_b = temp_fixture_dir("kbd_chrome_b");
        let sub_b = dir_b.path().join("sub_b");
        fs::create_dir(&sub_b).expect("create sub_b");
        fs::write(dir_b.path().join("z.txt"), b"z").expect("write z.txt");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, _saved, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let tab_b = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[1].id);

        vcx.update(|window, cx| {
            // Clicking a non-focusable tab moves focus to KuraApp; Down still focuses
            // file_table and selects row 0 (`sub_b`), then Enter navigates into it.
            window.click(("tab-item", tab_b.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            window.press("down", cx);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));

            window.press("enter", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_b
            ));

            // Clicking toolbar refresh keeps KuraApp shortcuts working.
            window.click("toolbar-refresh", cx);
            window.render_frame(cx);
            window.press("backspace", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_b.path()
            ));

            window.press("ctrl-t", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 3);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn shortcuts_isolate_workspace_rename_input_and_restore_file_table_focus(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("kbd_iso");
        let sub = root.path().join("sub");
        fs::create_dir(&sub).expect("create sub");
        fs::write(sub.join("note.txt"), b"hi").expect("write note.txt");

        let (app, _saved, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[&sub], 0),
            vec![root.path().to_path_buf()],
        );
        let ws_id = vcx.update(|_window, cx| app.read(cx).workspaces().active_workspace_id());

        // 1. While renaming a workspace, Backspace / Alt+Left / Down stay in the input.
        vcx.update(|window, cx| {
            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            window.input("WorkX", cx);
            window.press("backspace", cx);
            window.press("alt-left", cx);
            window.press("down", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert_eq!(app.read(cx).workspaces().active_workspace().name(), "Work");
            // Still in `sub`, file was not launched, and focus returned to file_table.
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub
            ));
            assert!(opened_files.borrow().is_empty());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // Immediately pressing Down selects row 0 without clicking.
            window.press("down", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
        });

        // 2. Canceling rename with Escape also restores focus to file_table.
        vcx.update(|window, cx| {
            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            window.input("Discarded", cx);
            window.press("escape", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_workspace().name(), "Work");
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // Backspace now navigates up to `root`.
            window.press("backspace", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
        });

        // 3. Ctrl+T while renaming commits the rename and opens a new tab.
        vcx.update(|window, cx| {
            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            window.input("Committed", cx);
            window.press("ctrl-t", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert_eq!(
                app.read(cx).workspaces().active_workspace().name(),
                "Committed"
            );
            assert_eq!(app.read(cx).workspaces().tab_count(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
