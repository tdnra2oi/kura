use super::app::KuraApp;
use super::file_list::reset_file_table_scroll;
use super::icons::{IconName, ui_icon};
use super::theme::{ghost_action_button, surface_colors};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, Focusable as _, IntoElement, MouseButton, Subscription,
    TestSupportExt as _, Window, div, px, rems,
};

const FILTER_INPUT_MAX_WIDTH: f32 = 360.0;

enum FilterBarState {
    /// Restored from `TabFileViewState` during a tab or workspace switch before a
    /// `Window` is available; materialized into `Mounted` on the next render without
    /// stealing focus from the file table.
    Pending(String),
    Mounted {
        input: Entity<InputState>,
        _subscription: Subscription,
    },
}

/// Holds the transient inline filename filter bar state for the active tab.
///
/// Dropping this value releases its `InputState` subscription automatically via RAII.
pub(super) struct FileFilterBar {
    state: FilterBarState,
}

impl FileFilterBar {
    pub(super) fn pending(query: String) -> Self {
        Self {
            state: FilterBarState::Pending(query),
        }
    }

    fn mounted(input: Entity<InputState>, subscription: Subscription) -> Self {
        Self {
            state: FilterBarState::Mounted {
                input,
                _subscription: subscription,
            },
        }
    }

    fn input(&self) -> Option<&Entity<InputState>> {
        match &self.state {
            FilterBarState::Pending(_) => None,
            FilterBarState::Mounted { input, .. } => Some(input),
        }
    }

    #[cfg(test)]
    pub(super) fn value(&self, cx: &gpui_kit::App) -> String {
        match &self.state {
            FilterBarState::Pending(query) => query.clone(),
            FilterBarState::Mounted { input, .. } => input.read(cx).value().to_string(),
        }
    }
}

impl KuraApp {
    pub(super) fn render_filter_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Some(input) = self.file_filter.as_ref().and_then(FileFilterBar::input) else {
            return div().into_any_element();
        };

        let (query, matched, total) = {
            let table = self.file_table.read(cx);
            let delegate = table.delegate();
            (
                delegate.filter_query().to_string(),
                delegate.entries_len(),
                delegate.total_entries_len(),
            )
        };
        let is_filtered = !query.is_empty();
        let no_matches = is_filtered && matched == 0 && total > 0;
        let is_focused = input.focus_handle(cx).is_focused(window);

        let theme = cx.theme();
        let bar_bg = surface_colors(cx).tab_active;
        let input_bg = theme.background;
        let border = theme.border;
        let input_border = if no_matches {
            theme.red
        } else if is_focused {
            theme.ring
        } else {
            border
        };
        let muted_fg = theme.muted_foreground;
        let count_fg = if no_matches { theme.red } else { muted_fg };

        div()
            .id("file-filter-bar")
            .test_support()
            .px_3()
            .py_1p5()
            .bg(bar_bg)
            .border_b_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.close_file_filter(window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_w(px(FILTER_INPUT_MAX_WIDTH))
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(input_bg)
                            .border_1()
                            .border_color(input_border)
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(ui_icon(IconName::Search, Size::Small).text_color(muted_fg))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(rems(1.5))
                                    .flex()
                                    .items_center()
                                    .child(
                                        Input::new(input)
                                            .id("file-filter-input")
                                            .appearance(false)
                                            .small()
                                            .w_full()
                                            .aria_label("Filter files"),
                                    ),
                            )
                            .when(is_filtered, |d| {
                                d.child(
                                    ghost_action_button("file-filter-clear", cx)
                                        .aria_label("Clear filter text")
                                        .test_support()
                                        .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(cx.listener(|this, _ev, window, cx| {
                                            cx.stop_propagation();
                                            this.clear_file_filter_query(window, cx);
                                        }))
                                        .child(ui_icon(IconName::Close, Size::XSmall)),
                                )
                            }),
                    )
                    .when(is_filtered, |d| {
                        d.child(
                            div()
                                .id("file-filter-count")
                                .test_support()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(count_fg)
                                .child(format!("{matched} / {total}")),
                        )
                    }),
            )
            .child(
                ghost_action_button("file-filter-close", cx)
                    .aria_label("Close filter")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, window, cx| {
                        this.close_file_filter(window, cx);
                    }))
                    .child(ui_icon(IconName::Close, Size::XSmall)),
            )
            .into_any_element()
    }

    pub(super) fn is_file_filter_focused(&self, window: &Window, cx: &App) -> bool {
        self.file_filter
            .as_ref()
            .and_then(FileFilterBar::input)
            .is_some_and(|input| input.focus_handle(cx).is_focused(window))
    }

    pub(super) fn sync_file_filter_for_reload(&mut self, query: &str) {
        self.file_filter = if query.is_empty() {
            None
        } else {
            Some(FileFilterBar::pending(query.to_string()))
        };
    }

    pub(super) fn materialize_pending_file_filter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending_query = match &self.file_filter {
            Some(FileFilterBar {
                state: FilterBarState::Pending(query),
            }) => query.clone(),
            _ => return,
        };

        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files..."));
        input.update(cx, |state, cx| {
            state.set_value(pending_query, window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_file_filter_input_event);
        self.file_filter = Some(FileFilterBar::mounted(input, subscription));
    }

    pub(super) fn open_file_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_workspace_rename(cx);
        self.clear_address_bar_editor(cx);
        self.materialize_pending_file_filter(window, cx);

        if let Some(input) = self.file_filter.as_ref().and_then(FileFilterBar::input) {
            input.update(cx, |state, cx| {
                state.select_all(window, cx);
                state.focus(window, cx);
            });
            cx.notify();
            return;
        }

        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files..."));
        input.update(cx, |state, cx| {
            state.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_file_filter_input_event);
        self.file_filter = Some(FileFilterBar::mounted(input, subscription));
        cx.notify();
    }

    pub(super) fn toggle_file_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_filter.is_some() {
            self.close_file_filter(window, cx);
        } else {
            self.open_file_filter(window, cx);
        }
    }

    pub(super) fn clear_file_filter_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.materialize_pending_file_filter(window, cx);
        if let Some(input) = self.file_filter.as_ref().and_then(FileFilterBar::input) {
            input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.focus(window, cx);
            });
        }
        self.apply_file_filter_query(String::new(), cx);
        cx.notify();
    }

    pub(super) fn close_file_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.file_filter.take().is_some();
        let was_filtered = self.file_table.read(cx).delegate().is_filtered();
        if was_open || was_filtered {
            self.apply_file_filter_query(String::new(), cx);
            self.focus_file_table(window, cx);
            cx.notify();
        }
    }

    fn apply_file_filter_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.file_table.update(cx, |table, cx| {
            if table.delegate_mut().set_filter_query(query) {
                table.clear_selection(cx);
                reset_file_table_scroll(table);
            }
        });
    }

    fn on_file_filter_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let query = input.read(cx).value().to_string();
                self.apply_file_filter_query(query, cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let has_matches = self.file_table.read(cx).delegate().entries_len() > 0;
                if has_matches {
                    self.focus_file_table(window, cx);
                    self.file_table.update(cx, |table, cx| {
                        table.set_selected_row(0, cx);
                        table.scroll_to_row(0, cx);
                    });
                    cx.notify();
                }
            }
            InputEvent::Focus | InputEvent::Blur => {
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{
        open_test_app, open_test_app_with_session, open_test_app_with_workspace, temp_fixture_dir,
        workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Focusable as _, TestAppContext};
    use kura_core::path::{display_name_for_path, paths_equal};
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
    fn ctrl_f_slash_and_toolbar_button_open_and_filter_case_insensitively(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("filter_basic");
        fs::create_dir(dir.path().join("Docs")).expect("create Docs");
        fs::write(dir.path().join("README.md"), b"readme").expect("write README.md");
        fs::write(dir.path().join("report_2026.txt"), b"report").expect("write report");
        fs::write(dir.path().join("議事録_12月.txt"), b"ja").expect("write ja");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        // 1. Ctrl+F opens filter bar and filters in real time (case-insensitive).
        vcx.update(|window, cx| {
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 4);

            window.press("ctrl-f", cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());

            window.input("re", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            let table = app.read(cx).file_table.read(cx);
            assert_eq!(table.delegate().entries_len(), 2);
            assert_eq!(table.delegate().total_entries_len(), 4);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("README.md")
            );
            assert_eq!(
                table.delegate().entry(1).map(|e| e.name.as_str()),
                Some("report_2026.txt")
            );
            assert!(window.find("file-filter-count").visible());
            assert!(window.find("file-filter-clear").visible());

            // Clear button empties text while keeping filter bar open.
            window.click("file-filter-clear", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 4);
            assert!(window.try_find("file-filter-clear").is_none());

            // Japanese incremental filter works as well.
            window.input("議事録", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            let table = app.read(cx).file_table.read(cx);
            assert_eq!(table.delegate().entries_len(), 1);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("議事録_12月.txt")
            );

            // Esc in filter input clears filter, closes bar, and returns focus to file_table.
            window.press("escape", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 4);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // 2. '/' opens filter bar from file_table.
            window.press("/", cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            window.input("docs", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Close button dismisses filter bar and restores full list.
            window.click("file-filter-close", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 4);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // 3. Toolbar button toggles filter bar open and closed.
            window.click("toolbar-filter", cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            window.click("toolbar-filter", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn no_matches_state_is_distinct_from_empty_folder_and_supports_clear_button(
        cx: &mut TestAppContext,
    ) {
        let populated = temp_fixture_dir("filter_no_match");
        let empty = temp_fixture_dir("filter_empty");
        fs::write(populated.path().join("alpha.txt"), b"a").expect("write alpha");

        let ws = workspace_from_paths(&[], &[populated.path(), empty.path()]);
        let (app, _saved, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("zzz", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 0);
            assert!(window.find("file-list-no-matches").visible());
            assert!(window.try_find("file-list-empty").is_none());

            // Clicking inline "Clear filter" restores all entries and closes the filter bar.
            window.click("file-list-clear-filter", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Truly empty folder still shows "file-list-empty".
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
            assert!(window.find("file-list-empty").visible());
            assert!(window.try_find("file-list-no-matches").is_none());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn enter_focuses_first_match_and_escape_from_file_table_clears_filter(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("filter_enter");
        let target_dir = root.path().join("target_dir");
        fs::create_dir(&target_dir).expect("create target_dir");
        fs::write(target_dir.join("inside.txt"), b"in").expect("write inside");
        fs::write(root.path().join("other.txt"), b"other").expect("write other");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[root.path()]);

        // Type filter -> Enter moves focus to file_table row 0 without launching/navigating yet.
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("target", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(window.find("file-filter-bar").visible());

            // Pressing Escape while focused in file_table clears and closes the filter.
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);

            // Filter again -> Enter to focus row 0 -> Enter again opens `target_dir` and resets filter.
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("target", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &target_dir
            ));
            assert!(window.try_find("file-filter-bar").is_none());
            assert!(!app.read(cx).file_table.read(cx).delegate().is_filtered());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn filter_persists_per_tab_across_tab_and_workspace_switches_and_refresh(
        cx: &mut TestAppContext,
    ) {
        let dir_ws1_a = temp_fixture_dir("filter_ws1_a");
        let dir_ws1_b = temp_fixture_dir("filter_ws1_b");
        let dir_ws2 = temp_fixture_dir("filter_ws2");
        fs::write(dir_ws1_a.path().join("invoice_dec.pdf"), b"1").expect("write invoice");
        fs::write(dir_ws1_a.path().join("notes.txt"), b"2").expect("write notes");
        fs::write(dir_ws1_b.path().join("spec.md"), b"3").expect("write spec");
        fs::write(dir_ws2.path().join("main.rs"), b"4").expect("write main.rs");

        let session = SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Finance".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![
                        persisted_tab(dir_ws1_a.path()),
                        persisted_tab(dir_ws1_b.path()),
                    ],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Dev".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(dir_ws2.path())],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };

        let (app, _saved, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces().workspaces();
            (list[0].id(), list[1].id())
        });

        // Apply filter "invoice" in WS1 Tab A.
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("invoice", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Manual refresh keeps filter active and picks up a newly created matching file.
            fs::write(dir_ws1_a.path().join("invoice_jan.pdf"), b"new").expect("write invoice_jan");
            fs::write(dir_ws1_a.path().join("other.log"), b"other").expect("write other");
            window.click("toolbar-refresh", cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .total_entries_len(),
                4
            );

            // Switch to WS1 Tab B -> Tab B has no filter, so filter bar hides.
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Switch back to WS1 Tab A -> filter bar and "invoice" query are restored.
            window.press("ctrl-shift-tab", cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(
                app.read(cx)
                    .file_filter
                    .as_ref()
                    .expect("restored filter")
                    .value(cx),
                "invoice"
            );
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);

            // Switch to WS2 -> WS2 has no filter.
            window.click(("workspace-item", ws2_id.0), cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Switch back to WS1 -> WS1 Tab A's "invoice" filter is still restored!
            window.click(("workspace-item", ws1_id.0), cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(
                app.read(cx)
                    .file_filter
                    .as_ref()
                    .expect("restored filter after ws switch")
                    .value(cx),
                "invoice"
            );
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn slash_shortcut_is_ignored_while_typing_in_address_bar_and_renders_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("filter_iso_theme");
        fs::write(dir.path().join("sample.txt"), b"x").expect("write sample");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        vcx.update(|window, cx| {
            // While editing the address bar, '/' must not open the filter bar.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.press("/", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert!(app.read(cx).address_bar_editor.is_some());

            // Ctrl+F switches cleanly from address bar edit to filter bar.
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            assert!(app.read(cx).address_bar_editor.is_none());
            assert!(window.find("file-filter-bar").visible());
            window.input("missing", cx);
        });

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("file-filter-bar").visible());
                assert!(window.find("file-filter-count").visible());
                assert!(window.find("file-list-no-matches").visible());
            }
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn tab_shortcuts_from_focused_filter_input_restore_file_table_focus(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("filter_tab_focus_a");
        let dir_b = temp_fixture_dir("filter_tab_focus_b");
        fs::write(dir_a.path().join("alpha.txt"), b"a").expect("write alpha");
        fs::write(dir_a.path().join("beta.txt"), b"b").expect("write beta");
        fs::write(dir_b.path().join("gamma.txt"), b"g").expect("write gamma");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, _saved, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // Focus filter input on Tab A and filter to "alpha".
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("alpha", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).is_file_filter_focused(window, cx));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Press Ctrl+Tab directly from the focused filter input -> switches to Tab B
            // and restores keyboard focus to file_table so Down and Ctrl+Shift+Tab work immediately.
            window.press("ctrl-tab", cx);
            window.render_frame(cx);
            assert!(window.try_find("file-filter-bar").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            window.press("down", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));

            window.press("ctrl-shift-tab", cx);
            window.render_frame(cx);
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // Re-focus filter input, open a new tab with Ctrl+T, then close it with Ctrl+W.
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            assert!(app.read(cx).is_file_filter_focused(window, cx));

            window.press("ctrl-t", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 3);
            assert!(window.try_find("file-filter-bar").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            window.press("ctrl-w", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
