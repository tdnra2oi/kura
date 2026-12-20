use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::sidebar::{
    SectionHeaderConfig, apply_sidebar_section_height, render_scrollable_section_body,
};
use super::theme::{ghost_action_button, section_header_icon_button};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, MouseButton, Subscription, TestSupportExt as _,
    Window, div,
};
use kura_core::model::WorkspaceId;
use kura_core::session::default_initial_path;
use kura_core::sidebar::SidebarSection;
use kura_core::workspace::Workspace;

/// Holds the transient single-line input state for inline workspace renaming.
///
/// Dropping this value releases its event subscription automatically, preventing
/// stale `Blur` callbacks from committing after cancel or unmount.
pub(super) struct WorkspaceNameEditor {
    workspace_id: WorkspaceId,
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl KuraApp {
    pub(super) fn render_workspaces_section(
        &self,
        max_height_ratio: Option<f32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let can_delete = self.workspaces.workspace_count() > 1;
        let active_id = self.workspaces.active_workspace_id();

        let new_workspace_btn = section_header_icon_button("new-workspace-btn", cx)
            .aria_label("New workspace")
            .test_support()
            .on_click(cx.listener(|this, _ev, window, cx| {
                this.create_new_workspace(window, cx);
            }))
            .child(ui_icon(IconName::Plus, Size::Small))
            .into_any_element();

        let workspace_items: Vec<AnyElement> = self
            .workspaces
            .workspaces()
            .iter()
            .map(|ws| self.render_workspace_row(ws, ws.id() == active_id, can_delete, cx))
            .collect();

        apply_sidebar_section_height(div().id("sidebar-workspaces-section"), max_height_ratio)
            .test_support()
            .child(self.render_section_header(
                SectionHeaderConfig {
                    bar_id: "sidebar-workspaces-header",
                    heading_id: "sidebar-workspaces-heading",
                    title: "Workspaces",
                    minimize_id: "sidebar-workspaces-minimize",
                    minimize_aria_label: "Minimize Workspaces",
                    section: SidebarSection::Workspaces,
                    show_top_border: false,
                    extra_action: Some(new_workspace_btn),
                },
                cx,
            ))
            .child(render_scrollable_section_body(
                "sidebar-workspaces-viewport",
                "sidebar-workspaces-list",
                "sidebar-workspaces-scrollbar",
                self.sidebar_scroll.workspaces(),
                workspace_items,
            ))
            .into_any_element()
    }

    pub(super) fn select_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let renamed = self.commit_workspace_rename_value(cx);
        let switched = self.workspaces.select_workspace(id);
        if switched {
            self.sidebar_scroll.reset_bookmarks();
        }
        if switched || renamed {
            self.persist_and_refresh(switched, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn create_new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_workspace_rename_value(cx);
        let initial_path = self
            .workspaces
            .active_tab()
            .map(|t| t.current_path.clone())
            .unwrap_or_else(default_initial_path);
        let id = self.workspaces.create_workspace(None, initial_path);
        self.persist_and_refresh(true, cx);
        self.start_workspace_rename(id, window, cx);
        self.sidebar_scroll.reset_bookmarks();
        // Scroll to the bottom after starting rename so the input row and bottom padding stay visible.
        self.sidebar_scroll.scroll_workspaces_to_bottom();
    }

    pub(super) fn start_workspace_rename(
        &mut self,
        id: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let renamed_prev = self.commit_workspace_rename_value(cx);
        let Some(current_name) = self
            .workspaces
            .workspace(id)
            .map(|ws| ws.name().to_string())
        else {
            if renamed_prev {
                self.persist_and_refresh(false, cx);
            }
            return;
        };

        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Workspace name"));
        input.update(cx, |state, cx| {
            state.set_value(current_name, window, cx);
            state.select_all(window, cx);
            state.focus(window, cx);
        });
        let subscription = cx.subscribe(&input, Self::on_workspace_name_input_event);

        self.workspace_editor = Some(WorkspaceNameEditor {
            workspace_id: id,
            input,
            _subscription: subscription,
        });
        if let Some(ix) = self
            .workspaces
            .workspaces()
            .iter()
            .position(|ws| ws.id() == id)
        {
            self.sidebar_scroll.scroll_workspace_into_view(ix);
        }
        if renamed_prev {
            self.persist_and_refresh(false, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn delete_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let was_editing_target = self
            .workspace_editor
            .as_ref()
            .is_some_and(|editor| editor.workspace_id == id);
        let renamed_other = if was_editing_target {
            self.workspace_editor = None;
            false
        } else {
            self.commit_workspace_rename_value(cx)
        };

        let deleted = self.workspaces.delete_workspace(id);
        if deleted {
            self.sidebar_scroll.reset_bookmarks();
            let active_id = self.workspaces.active_workspace_id();
            if let Some(ix) = self
                .workspaces
                .workspaces()
                .iter()
                .position(|ws| ws.id() == active_id)
            {
                self.sidebar_scroll.scroll_workspace_into_view(ix);
            }
        }
        if deleted || renamed_other {
            self.persist_and_refresh(deleted, cx);
        } else if was_editing_target {
            cx.notify();
        }
    }

    pub(super) fn commit_workspace_rename_value(&mut self, cx: &App) -> bool {
        let Some(editor) = self.workspace_editor.take() else {
            return false;
        };
        let next_name = editor.input.read(cx).value().to_string();
        self.workspaces
            .rename_workspace(editor.workspace_id, next_name)
    }

    fn commit_workspace_rename(&mut self, cx: &mut Context<Self>) {
        if self.workspace_editor.is_none() {
            return;
        }
        if self.commit_workspace_rename_value(cx) {
            self.persist_and_refresh(false, cx);
        } else {
            cx.notify();
        }
    }

    fn cancel_workspace_rename(&mut self, cx: &mut Context<Self>) {
        if self.workspace_editor.take().is_some() {
            cx.notify();
        }
    }

    fn on_workspace_name_input_event(
        &mut self,
        _input: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                self.commit_workspace_rename(cx);
            }
            InputEvent::Change | InputEvent::Focus => {}
        }
    }

    fn render_workspace_row(
        &self,
        ws: &Workspace,
        is_active: bool,
        can_delete: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ws_id = ws.id();

        if let Some(editor) = self
            .workspace_editor
            .as_ref()
            .filter(|e| e.workspace_id == ws_id)
        {
            return div()
                .id(("workspace-rename-row", ws_id.0))
                .test_support()
                .flex_shrink_0()
                .px_1()
                .py_0p5()
                .flex()
                .items_center()
                .on_action(cx.listener(|this, _: &Escape, _win, cx| {
                    this.cancel_workspace_rename(cx);
                }))
                .child(
                    Input::new(&editor.input)
                        .id("workspace-rename-input")
                        .xsmall()
                        .w_full()
                        .aria_label("Workspace name"),
                )
                .into_any_element();
        }

        let theme = cx.theme();
        let bg = if is_active {
            theme.list_active
        } else {
            theme.transparent
        };
        let hover_bg = theme.sidebar_accent;
        let label_color = if is_active {
            theme.sidebar_foreground
        } else {
            theme.muted_foreground
        };
        let icon_color = if is_active {
            theme.blue
        } else {
            theme.muted_foreground
        };
        let name = ws.name().to_string();

        let mut actions = div().flex().items_center().gap_0p5().flex_shrink_0().child(
            ghost_action_button(("workspace-rename", ws_id.0), cx)
                .aria_label("Rename workspace")
                .test_support()
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _ev, window, cx| {
                    cx.stop_propagation();
                    this.start_workspace_rename(ws_id, window, cx);
                }))
                .child(ui_icon(IconName::Pencil, Size::XSmall)),
        );

        if can_delete {
            actions = actions.child(
                ghost_action_button(("workspace-delete", ws_id.0), cx)
                    .aria_label("Delete workspace")
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        this.delete_workspace(ws_id, cx);
                    }))
                    .child(ui_icon(IconName::Close, Size::XSmall)),
            );
        }

        div()
            .id(("workspace-item", ws_id.0))
            .aria_label(name.clone())
            .test_support()
            .flex_shrink_0()
            .px_2()
            .py_0p5()
            .rounded_md()
            .bg(bg)
            .hover(move |s| s.bg(hover_bg))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                if ev.click_count() == 2 {
                    this.start_workspace_rename(ws_id, window, cx);
                } else {
                    this.select_workspace(ws_id, cx);
                }
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui_icon(IconName::Layers, Size::Small).text_color(icon_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(label_color)
                            .child(name),
                    ),
            )
            .child(actions)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{TempFixtureDir, open_test_app_with_session};
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use kura_core::model::{display_name_for_path, paths_equal};
    use kura_core::session::{PersistedTab, PersistedWorkspace, SessionData};
    use kura_core::sidebar::{SidebarSection, SidebarState, SidebarVisibility};
    use std::fs;
    use std::path::Path;

    fn persisted_tab(path: &Path) -> PersistedTab {
        PersistedTab {
            title: display_name_for_path(path),
            current_path: path.to_path_buf(),
        }
    }

    fn two_workspace_session(
        ws1_name: &str,
        ws1_bm: &[&Path],
        ws1_tabs: &[&Path],
        ws2_name: &str,
        ws2_bm: &[&Path],
        ws2_tabs: &[&Path],
        active_workspace_index: usize,
    ) -> SessionData {
        SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: ws1_name.to_string(),
                    bookmarks: ws1_bm.iter().map(|p| p.to_path_buf()).collect(),
                    tabs: ws1_tabs.iter().map(|p| persisted_tab(p)).collect(),
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: ws2_name.to_string(),
                    bookmarks: ws2_bm.iter().map(|p| p.to_path_buf()).collect(),
                    tabs: ws2_tabs.iter().map(|p| persisted_tab(p)).collect(),
                    active_index: 0,
                },
            ],
            active_workspace_index,
            sidebar: SidebarState::default(),
        }
    }

    #[gpui_kit::test]
    fn switching_workspaces_swaps_bookmarks_tabs_files_and_preserves_history(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("ws_switch_a");
        let dir_a_sub = dir_a.path().join("nested_a");
        fs::create_dir(&dir_a_sub).expect("create nested_a");
        fs::write(dir_a_sub.join("a_sub.txt"), b"a").expect("write a_sub.txt");

        let dir_b = TempFixtureDir::new("ws_switch_b");
        fs::write(dir_b.path().join("b1.txt"), b"1").expect("write b1.txt");
        fs::write(dir_b.path().join("b2.txt"), b"2").expect("write b2.txt");

        let session = two_workspace_session(
            "Dev",
            &[dir_a.path()],
            &[dir_a.path()],
            "Finance",
            &[dir_b.path()],
            &[dir_b.path()],
            0,
        );
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces.workspaces();
            (list[0].id(), list[1].id())
        });

        // Navigate deeper in Workspace 1, then go back so both back/forward stacks can be verified
        let dir_a_deep = dir_a_sub.join("deep_a");
        fs::create_dir(&dir_a_deep).expect("create deep_a");
        vcx.update(|window, cx| {
            window.double_click(("file-row", 0usize), cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.double_click(("file-row", 0usize), cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.click("nav-back", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            let active = app_ref.workspaces.active_tab().expect("ws1 active tab");
            assert!(paths_equal(&active.current_path, &dir_a_sub));
            assert_eq!(active.back_stack.len(), 1);
            assert_eq!(active.forward_stack.len(), 1);

            // Switch to Workspace 2 -> bookmarks, tabs, and file list swap immediately
            window.click(("workspace-item", ws2_id.0), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces.active_workspace_id(), ws2_id);
            assert_eq!(app_ref.workspaces.bookmarks().len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces.bookmarks()[0],
                dir_b.path()
            ));
            assert_eq!(app_ref.workspaces.tab_count(), 1);
            assert!(paths_equal(
                &app_ref
                    .workspaces
                    .active_tab()
                    .expect("ws2 tab")
                    .current_path,
                dir_b.path()
            ));
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 2);
            assert_eq!(
                app_ref
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("b1.txt")
            );
            assert!(window.find_by_label("Finance").visible());

            // Switch back to Workspace 1 -> previous path and Back/Forward history remain intact
            window.click(("workspace-item", ws1_id.0), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces.active_workspace_id(), ws1_id);
            let restored = app_ref.workspaces.active_tab().expect("ws1 restored tab");
            assert!(paths_equal(&restored.current_path, &dir_a_sub));
            assert_eq!(restored.back_stack.len(), 1);
            assert_eq!(restored.forward_stack.len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces.bookmarks()[0],
                dir_a.path()
            ));
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 2);
            assert!(!saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn new_workspace_button_creates_empty_bookmarks_and_commits_japanese_inline_rename(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("ws_new_a");
        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: "Default".to_string(),
                bookmarks: vec![dir_a.path().to_path_buf()],
                tabs: vec![persisted_tab(dir_a.path())],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        vcx.update(|window, cx| {
            window.click("new-workspace-btn", cx);
            window.render_frame(cx);

            let ws2_id = app.read(cx).workspaces.active_workspace_id();
            assert_eq!(app.read(cx).workspaces.workspace_count(), 2);
            assert_eq!(
                app.read(cx).workspaces.active_workspace().name(),
                "Workspace 2"
            );
            assert!(app.read(cx).workspaces.bookmarks().is_empty());
            assert_eq!(app.read(cx).workspaces.tab_count(), 1);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces
                    .active_tab()
                    .expect("ws2 tab")
                    .current_path,
                dir_a.path()
            ));
            assert!(window.find("bookmarks-empty").visible());
            assert!(window.find(("workspace-rename-row", ws2_id.0)).visible());

            // Type Japanese workspace name (replaces pre-selected auto-generated name) and commit with Enter
            window.input("経理・書類", cx);
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            let app_ref = app.read(cx);
            assert!(app_ref.workspace_editor.is_none());
            assert_eq!(app_ref.workspaces.active_workspace().name(), "経理・書類");
            assert!(window.find_by_label("経理・書類").visible());
            let last_saved = saved_sessions
                .borrow()
                .last()
                .expect("saved session")
                .clone();
            assert_eq!(last_saved.workspaces.len(), 2);
            assert_eq!(last_saved.workspaces[1].name, "経理・書類");
            assert!(last_saved.workspaces[1].bookmarks.is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn inline_rename_supports_button_and_double_click_cancel_and_blank_guard(
        cx: &mut TestAppContext,
    ) {
        let dir = TempFixtureDir::new("ws_rename");
        let session = two_workspace_session(
            "Alpha",
            &[dir.path()],
            &[dir.path()],
            "Beta",
            &[],
            &[dir.path()],
            0,
        );
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces.workspaces();
            (list[0].id(), list[1].id())
        });

        // 1. Rename via `✎` button + Escape cancels without modifying name
        vcx.update(|window, cx| {
            window.click(("workspace-rename", ws1_id.0), cx);
            window.render_frame(cx);
            assert!(window.find(("workspace-rename-row", ws1_id.0)).visible());

            window.input("Canceled", cx);
            window.press("escape", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).workspace_editor.is_none());
            assert_eq!(
                app.read(cx).workspaces.workspace(ws1_id).unwrap().name(),
                "Alpha"
            );
            assert!(saved_sessions.borrow().is_empty());
        });

        // 2. Rename via double-click on workspace row + blank input reverts to existing name
        vcx.update(|window, cx| {
            window.double_click(("workspace-item", ws2_id.0), cx);
            window.render_frame(cx);
            assert!(window.find(("workspace-rename-row", ws2_id.0)).visible());

            window.input("   ", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).workspace_editor.is_none());
            assert_eq!(
                app.read(cx).workspaces.workspace(ws2_id).unwrap().name(),
                "Beta"
            );
        });

        // 3. Double-click rename commits valid trimmed name on Enter
        vcx.update(|window, cx| {
            window.double_click(("workspace-item", ws2_id.0), cx);
            window.render_frame(cx);
            window.input("  Projects  ", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx).workspaces.workspace(ws2_id).unwrap().name(),
                "Projects"
            );
            assert!(window.find_by_label("Projects").visible());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn delete_workspace_handles_inactive_active_and_hides_button_on_last_remaining(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("ws_del_a");
        let dir_b = TempFixtureDir::new("ws_del_b");
        let dir_c = TempFixtureDir::new("ws_del_c");
        fs::write(dir_b.path().join("only_b.txt"), b"b").expect("write only_b.txt");
        fs::write(dir_c.path().join("only_c.txt"), b"c").expect("write only_c.txt");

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
            active_workspace_index: 2,
            sidebar: SidebarState::default(),
        };
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id, ws3_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces.workspaces();
            (list[0].id(), list[1].id(), list[2].id())
        });

        vcx.update(|window, cx| {
            // Delete inactive ws1 -> stays on ws3
            window.click(("workspace-delete", ws1_id.0), cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces.workspace_count(), 2);
            assert_eq!(app.read(cx).workspaces.active_workspace_id(), ws3_id);
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("only_c.txt")
            );

            // Delete active ws3 -> switches to ws2 and reloads its directory
            window.click(("workspace-delete", ws3_id.0), cx);
            window.render_frame(cx);
            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces.workspace_count(), 1);
            assert_eq!(app_ref.workspaces.active_workspace_id(), ws2_id);
            assert_eq!(
                app_ref
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("only_b.txt")
            );
            // Last remaining workspace hides delete button
            assert!(window.try_find(("workspace-delete", ws2_id.0)).is_none());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn shared_drives_open_only_in_currently_active_workspace(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("ws_drive_a");
        let dir_b = TempFixtureDir::new("ws_drive_b");
        let shared_drive = TempFixtureDir::new("ws_drive_shared");

        let session = two_workspace_session(
            "Work",
            &[],
            &[dir_a.path()],
            "Personal",
            &[],
            &[dir_b.path()],
            0,
        );
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, vec![shared_drive.path().to_path_buf()]);

        let (ws1_id, ws2_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces.workspaces();
            (list[0].id(), list[1].id())
        });

        vcx.update(|window, cx| {
            // Click shared drive while ws1 is active -> opens tab in ws1 only
            window.click(("drive-chip", 0usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces.workspace(ws1_id).unwrap().tab_count(), 2);
            assert_eq!(app_ref.workspaces.workspace(ws2_id).unwrap().tab_count(), 1);
            assert!(paths_equal(
                &app_ref
                    .workspaces
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                shared_drive.path()
            ));

            // Switch to ws2 -> still only 1 tab; shared drive chip remains visible
            window.click(("workspace-item", ws2_id.0), cx);
            window.render_frame(cx);
            assert!(window.find(("drive-chip", 0usize)).visible());
            assert_eq!(app.read(cx).workspaces.tab_count(), 1);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces
                    .active_tab()
                    .expect("ws2 tab")
                    .current_path,
                dir_b.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn multi_workspace_state_restores_across_restart(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("ws_persist_a");
        let dir_b = TempFixtureDir::new("ws_persist_b");

        let initial = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: "Dev".to_string(),
                bookmarks: vec![dir_a.path().to_path_buf()],
                tabs: vec![persisted_tab(dir_a.path())],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::new(SidebarVisibility {
                workspaces: true,
                bookmarks: true,
                folders: true,
                drives: false,
            }),
        };

        let (app1, saved_sessions_1, opened1, mut vcx1) =
            open_test_app_with_session(cx, initial, Vec::new());

        vcx1.update(|window, cx| {
            window.click("new-workspace-btn", cx);
            window.render_frame(cx);
            window.input("Docs", cx);
            window.press("enter", cx);
        });
        vcx1.update(|window, cx| {
            window.render_frame(cx);
            // Open dir_b in Docs workspace and bookmark it
            app1.update(cx, |app, cx| {
                app.workspaces
                    .open_or_focus_path(dir_b.path().to_path_buf());
                app.workspaces.add_bookmark(dir_b.path().to_path_buf());
                app.persist_and_refresh(true, cx);
            });
            window.render_frame(cx);
            assert!(opened1.borrow().is_empty());
        });

        let saved = saved_sessions_1
            .borrow()
            .last()
            .expect("saved session")
            .clone();

        let (app2, saved_sessions_2, opened_files_2, mut vcx2) =
            open_test_app_with_session(cx, saved, Vec::new());
        vcx2.update(|window, cx| {
            let app_ref = app2.read(cx);
            assert_eq!(app_ref.workspaces.workspace_count(), 2);
            assert_eq!(app_ref.workspaces.active_workspace().name(), "Docs");
            assert_eq!(app_ref.workspaces.bookmarks().len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces.bookmarks()[0],
                dir_b.path()
            ));
            assert!(paths_equal(
                &app_ref
                    .workspaces
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_b.path()
            ));
            assert!(!app_ref.sidebar.is_visible(SidebarSection::Drives));
            assert!(window.find_by_label("Dev").visible());
            assert!(window.find_by_label("Docs").visible());
            assert!(window.try_find("sidebar-drives-heading").is_none());
            assert!(saved_sessions_2.borrow().is_empty());
            assert!(opened_files_2.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn workspace_rows_stay_compact_and_render_with_inline_editor_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let dir = TempFixtureDir::new("ws_theme");
        let session = two_workspace_session(
            "Work",
            &[dir.path()],
            &[dir.path()],
            "Personal",
            &[],
            &[dir.path()],
            0,
        );
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (ws1_id, ws2_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces.workspaces();
            (list[0].id(), list[1].id())
        });

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);

                let row1_h =
                    f32::from(window.find(("workspace-item", ws1_id.0)).bounds().size.height);
                let row2_h =
                    f32::from(window.find(("workspace-item", ws2_id.0)).bounds().size.height);
                assert!(
                    (24.0..=28.0).contains(&row1_h),
                    "expected compact workspace row height in 24..=28px, got {row1_h}px"
                );
                assert!(
                    (row1_h - row2_h).abs() <= 0.5,
                    "workspace row heights should match: {row1_h}px vs {row2_h}px"
                );

                // Open inline editor and verify it renders cleanly inside sidebar bounds
                window.click(("workspace-rename", ws1_id.0), cx);
                window.render_frame(cx);
                let editor_bounds = window.find(("workspace-rename-row", ws1_id.0)).bounds();
                let panel_bounds = window.find("sidebar-panel").bounds();
                assert!(
                    editor_bounds.right() <= panel_bounds.right(),
                    "inline rename editor overflowed sidebar panel: {editor_bounds:?} vs {panel_bounds:?}"
                );
                assert!(
                    f32::from(editor_bounds.size.height) <= 32.0,
                    "inline rename row too tall: {}px",
                    f32::from(editor_bounds.size.height)
                );

                window.press("escape", cx);
                window.render_frame(cx);
            }
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }
}
