use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{icon_button, icon_toggle_button, surface_colors};
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, IntoElement, TestSupportExt as _, div};
use kura_core::path::path_breadcrumbs;

impl KuraApp {
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(active) = self.workspaces().active_tab() else {
            return div().into_any_element();
        };

        let can_back = !active.back_stack.is_empty();
        let can_forward = !active.forward_stack.is_empty();
        let can_up = self.workspaces().can_go_up();
        let is_bookmarked = self.workspaces().is_active_bookmarked();
        let breadcrumbs = path_breadcrumbs(&active.current_path);

        let theme = cx.theme();
        let toolbar_bg = surface_colors(cx).tab_active;
        let border = theme.border;
        let main_bg = theme.background;
        let fg = theme.foreground;
        let dim_fg = theme.muted_foreground.opacity(0.6);
        let hover_bg = theme.list_hover;

        let crumb_elements: Vec<AnyElement> = breadcrumbs
            .into_iter()
            .enumerate()
            .flat_map(|(ix, (label, path))| {
                let mut parts: Vec<AnyElement> = Vec::new();
                if ix > 0 {
                    parts.push(
                        ui_icon(IconName::ChevronRight, Size::XSmall)
                            .text_color(dim_fg)
                            .into_any_element(),
                    );
                }
                parts.push(
                    div()
                        .id(("crumb", ix))
                        .test_support()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .hover(move |s| s.bg(hover_bg))
                        .cursor_pointer()
                        .text_sm()
                        .text_color(fg)
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.navigate_active(path.clone(), cx);
                        }))
                        .child(label)
                        .into_any_element(),
                );
                parts
            })
            .collect();

        div()
            .id("toolbar")
            .test_support()
            .px_3()
            .py_2()
            .bg(toolbar_bg)
            .border_b_1()
            .border_color(border)
            .flex()
            .items_center()
            .gap_2()
            // Back
            .child(
                icon_button("nav-back", can_back, cx)
                    .aria_label("Back")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.go_back(cx);
                    }))
                    .child(ui_icon(IconName::ArrowLeft, Size::Medium)),
            )
            // Forward
            .child(
                icon_button("nav-forward", can_forward, cx)
                    .aria_label("Forward")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.go_forward(cx);
                    }))
                    .child(ui_icon(IconName::ArrowRight, Size::Medium)),
            )
            // Up
            .child(
                icon_button("nav-up", can_up, cx)
                    .aria_label("Up")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.go_up(cx);
                    }))
                    .child(ui_icon(IconName::ArrowUp, Size::Medium)),
            )
            // Breadcrumbs
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(main_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(crumb_elements),
            )
            // Bookmark toggle for active folder
            .child({
                let (icon, label) = if is_bookmarked {
                    (IconName::StarFill, "Bookmarked")
                } else {
                    (IconName::Star, "Bookmark")
                };
                icon_toggle_button("toolbar-bookmark", is_bookmarked, cx)
                    .aria_label(label)
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.toggle_active_bookmark(cx);
                    }))
                    .child(ui_icon(icon, Size::Small))
            })
            // Refresh
            .child(
                icon_button("toolbar-refresh", true, cx)
                    .aria_label("Refresh")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.refresh_active_directory(cx);
                    }))
                    .child(ui_icon(IconName::RefreshCw, Size::Small)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{
        open_test_app_with_session_and_size, open_test_app_with_workspace, temp_fixture_dir,
        workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{TestAppContext, px, size};
    use kura_core::path::{display_name_for_path, path_breadcrumbs, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::SidebarState;
    use std::fs;

    #[gpui_kit::test]
    fn bookmark_toggle_adds_and_removes_active_folder_without_moving_or_closing_tab(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("tb_a");
        let dir_b = temp_fixture_dir("tb_b");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let initial_tab_id = vcx.update(|_window, cx| app.read(cx).workspaces().active_tab_id());

        vcx.update(|window, cx| {
            assert!(window.find("toolbar-bookmark").visible());
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.find("bookmarks-empty").visible());

            // Click to add current folder to Bookmarks
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(app_ref.workspaces().is_active_bookmarked());
            assert_eq!(app_ref.workspaces().bookmarks().len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces().bookmarks()[0],
                dir_a.path()
            ));
            assert_eq!(app_ref.workspaces().tab_count(), 2);
            assert_eq!(app_ref.workspaces().active_tab_id(), initial_tab_id);
            assert!(window.find_by_label("Bookmarked").visible());
            assert!(window.find(("bookmark-item", 0usize)).visible());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].workspaces[0].bookmarks.len(), 1);

            // Click again to remove from Bookmarks -> active tab stays untouched
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(!app_ref.workspaces().is_active_bookmarked());
            assert!(app_ref.workspaces().bookmarks().is_empty());
            assert_eq!(app_ref.workspaces().tab_count(), 2);
            assert_eq!(app_ref.workspaces().active_tab_id(), initial_tab_id);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_a.path()
            ));
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.find("bookmarks-empty").visible());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(
                saved_sessions.borrow()[1].workspaces[0]
                    .bookmarks
                    .is_empty()
            );
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn bookmark_button_tracks_folder_navigation_without_return_home(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("tb_nav");
        let child = root.path().join("nested");
        fs::create_dir(&child).expect("create nested dir");

        let ws = workspace_from_paths(&[root.path()], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            assert!(window.find_by_label("Bookmarked").visible());
            assert!(window.try_find("toolbar-home").is_none());

            // Double-click nested directory row 0 to navigate away from bookmarked root
            window.double_click(("file-row", 0usize), cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &child
            ));
            assert!(!app_ref.workspaces().is_active_bookmarked());
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.try_find("toolbar-home").is_none());

            // Go back -> returns to bookmarked root and toolbar shows Bookmarked again
            window.click("nav-back", cx);
            window.render_frame(cx);

            assert!(app.read(cx).workspaces().is_active_bookmarked());
            assert!(window.find_by_label("Bookmarked").visible());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn back_forward_and_up_buttons_navigate_history_and_ignore_disabled_clicks(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_history");
        let sub_a = root.path().join("sub_a");
        let leaf = sub_a.join("leaf");
        let sub_b = root.path().join("sub_b");
        fs::create_dir_all(&leaf).expect("create sub_a/leaf");
        fs::create_dir(&sub_b).expect("create sub_b");
        fs::write(sub_a.join("a_marker.txt"), b"a").expect("write a_marker");
        fs::write(leaf.join("leaf_marker.txt"), b"leaf").expect("write leaf_marker");
        fs::write(sub_b.join("b_marker.txt"), b"b").expect("write b_marker");

        let ws = workspace_from_paths(&[], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // Disabled Back / Forward clicks at initial folder must be no-ops.
        vcx.update(|window, cx| {
            window.click("nav-back", cx);
            window.click("nav-forward", cx);
            window.render_frame(cx);

            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(saved_sessions.borrow().is_empty());

            // Enter sub_a (row 0, since directories sort alphabetically).
            window.double_click(("file-row", 0usize), cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);

            // Enter leaf (row 0 inside sub_a).
            window.double_click(("file-row", 0usize), cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            let app_ref = app.read(cx);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(
                app_ref
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("leaf_marker.txt")
            );
            assert_eq!(saved_sessions.borrow().len(), 2);

            // Back -> sub_a
            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);
            assert_eq!(saved_sessions.borrow().len(), 3);

            // Forward -> leaf
            window.click("nav-forward", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(saved_sessions.borrow().len(), 4);

            // Forward when forward stack is empty -> no-op
            window.click("nav-forward", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(saved_sessions.borrow().len(), 4);

            // Up twice: leaf -> sub_a -> root, then Back -> sub_a (Up pushes to history)
            window.click("nav-up", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(saved_sessions.borrow().len(), 5);

            window.click("nav-up", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 6);

            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(saved_sessions.borrow().len(), 7);

            // Back again -> root (with sub_a in forward stack), then branch into sub_b (row 1)
            window.click("nav-up", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            // Enter sub_a and go Back so forward_stack = [sub_a] while at root.
            window.double_click(("file-row", 0usize), cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(
                !app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .forward_stack
                    .is_empty()
            );

            // Branching into sub_b (row 1) must clear forward stack.
            window.double_click(("file-row", 1usize), cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_b
            ));
            let saves_at_sub_b = saved_sessions.borrow().len();

            window.click("nav-forward", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_b
            ));
            assert_eq!(saved_sessions.borrow().len(), saves_at_sub_b);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn breadcrumb_click_jumps_to_ancestor_folder_and_updates_tab_and_file_list(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_crumb");
        let alpha = root.path().join("alpha");
        let beta = alpha.join("beta");
        fs::create_dir_all(&beta).expect("create alpha/beta");
        fs::write(root.path().join("root_only.txt"), b"root").expect("write root_only");
        fs::write(beta.join("beta_only.txt"), b"beta").expect("write beta_only");

        let crumbs = path_breadcrumbs(&beta);
        let root_ix = crumbs
            .iter()
            .position(|(_, path)| paths_equal(path, root.path()))
            .expect("root path should appear in breadcrumbs");
        let last_ix = crumbs.len() - 1;

        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: vec![PersistedTab {
                    title: display_name_for_path(&beta),
                    current_path: beta.clone(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session_and_size(
            cx,
            session,
            Vec::new(),
            size(px(1600.0), px(760.0)),
        );

        vcx.update(|window, cx| {
            assert!(window.find(("crumb", root_ix)).visible());
            assert!(window.find(("crumb", last_ix)).visible());

            // Clicking the current folder's own trailing breadcrumb is a no-op.
            window.click(("crumb", last_ix), cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &beta
            ));
            assert!(saved_sessions.borrow().is_empty());

            // Clicking the ancestor root breadcrumb jumps directly to root.
            window.click(("crumb", root_ix), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            let active_tab = app_ref.workspaces().active_tab().expect("active tab");
            assert!(paths_equal(&active_tab.current_path, root.path()));
            assert_eq!(active_tab.title, display_name_for_path(root.path()));
            let table = app_ref.file_table.read(cx);
            assert_eq!(table.delegate().entries_len(), 2);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("alpha")
            );
            assert_eq!(
                table.delegate().entry(1).map(|e| e.name.as_str()),
                Some("root_only.txt")
            );
            assert_eq!(saved_sessions.borrow().len(), 1);

            // Breadcrumb navigation records history so Back returns to beta.
            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &beta
            ));
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn refresh_button_reloads_filesystem_changes_and_recovers_from_error_without_saving_session(
        cx: &mut TestAppContext,
    ) {
        let fixture = temp_fixture_dir("tb_refresh");
        let before_file = fixture.path().join("before.txt");
        fs::write(&before_file, b"1").expect("write before.txt");
        let missing_dir = fixture.path().join("created_later");

        let ws = workspace_from_paths(&[], &[fixture.path(), missing_dir.as_path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let missing_tab_id = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[1].id);

        vcx.update(|window, cx| {
            window.click(("file-row", 0usize), cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
        });

        // Mutate directory on disk and click the toolbar Refresh button.
        fs::remove_file(&before_file).expect("remove before.txt");
        fs::write(fixture.path().join("after.txt"), b"2").expect("write after.txt");

        vcx.update(|window, cx| {
            window.click("toolbar-refresh", cx);
            window.render_frame(cx);

            let table = app.read(cx).file_table.read(cx);
            assert_eq!(table.selected_row(), None);
            assert_eq!(table.delegate().entries_len(), 1);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("after.txt")
            );
            assert!(saved_sessions.borrow().is_empty());

            // Switch to missing directory tab -> error view.
            window.click(("tab-item", missing_tab_id.0), cx);
            window.render_frame(cx);
            assert!(window.find("file-list-error").visible());
            assert_eq!(saved_sessions.borrow().len(), 1);
        });

        // Create missing directory on disk and click toolbar Refresh -> recovers cleanly.
        fs::create_dir(&missing_dir).expect("create missing_dir");
        vcx.update(|window, cx| {
            window.click("toolbar-refresh", cx);
            window.render_frame(cx);

            assert!(window.try_find("file-list-error").is_none());
            assert!(window.find("file-list-empty").visible());
            assert_eq!(
                app.read(cx).file_table.read(cx).delegate().error_message(),
                None
            );
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn toolbar_renders_all_controls_in_light_and_dark_themes(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_themes");
        let ws = workspace_from_paths(&[], &[dir_a.path()]);
        let (_app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);

                assert!(window.find("toolbar").visible());
                assert!(window.find("nav-back").visible());
                assert!(window.find("nav-forward").visible());
                assert!(window.find("nav-up").visible());
                assert!(window.find(("crumb", 0usize)).visible());
                assert!(window.find("toolbar-bookmark").visible());
                assert!(window.find("toolbar-refresh").visible());
            }
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }
}
