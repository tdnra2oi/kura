use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{icon_button, icon_toggle_button, surface_colors};
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, IntoElement, TestSupportExt as _, div};
use kura_core::model::path_breadcrumbs;

impl KuraApp {
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(active) = self.workspaces.active_tab() else {
            return div().into_any_element();
        };

        let can_back = !active.back_stack.is_empty();
        let can_forward = !active.forward_stack.is_empty();
        let can_up = self.workspaces.can_go_up();
        let is_bookmarked = self.workspaces.is_active_bookmarked();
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
                            if this.workspaces.navigate_active(path.clone()) {
                                this.persist_and_refresh(true, cx);
                            }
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
                        if this.workspaces.go_back() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child(ui_icon(IconName::ArrowLeft, Size::Medium)),
            )
            // Forward
            .child(
                icon_button("nav-forward", can_forward, cx)
                    .aria_label("Forward")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspaces.go_forward() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child(ui_icon(IconName::ArrowRight, Size::Medium)),
            )
            // Up
            .child(
                icon_button("nav-up", can_up, cx)
                    .aria_label("Up")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspaces.go_up() {
                            this.persist_and_refresh(true, cx);
                        }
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
                        if let Some(added) = this.workspaces.toggle_active_bookmark() {
                            if added {
                                this.sidebar_scroll.scroll_bookmarks_to_bottom();
                            }
                            this.persist_and_refresh(false, cx);
                        }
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
        TempFixtureDir, open_test_app_with_workspace, workspace_from_paths,
    };
    use gpui_kit::TestAppContext;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use kura_core::model::paths_equal;
    use std::fs;

    #[gpui_kit::test]
    fn bookmark_toggle_adds_and_removes_active_folder_without_moving_or_closing_tab(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("tb_a");
        let dir_b = TempFixtureDir::new("tb_b");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let initial_tab_id = vcx.update(|_window, cx| app.read(cx).workspaces.active_tab_id());

        vcx.update(|window, cx| {
            assert!(window.find("toolbar-bookmark").visible());
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.find("bookmarks-empty").visible());

            // Click to add current folder to Bookmarks
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(app_ref.workspaces.is_active_bookmarked());
            assert_eq!(app_ref.workspaces.bookmarks().len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces.bookmarks()[0],
                dir_a.path()
            ));
            assert_eq!(app_ref.workspaces.tab_count(), 2);
            assert_eq!(app_ref.workspaces.active_tab_id(), initial_tab_id);
            assert!(window.find_by_label("Bookmarked").visible());
            assert!(window.find(("bookmark-item", 0usize)).visible());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].workspaces[0].bookmarks.len(), 1);

            // Click again to remove from Bookmarks -> active tab stays untouched
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(!app_ref.workspaces.is_active_bookmarked());
            assert!(app_ref.workspaces.bookmarks().is_empty());
            assert_eq!(app_ref.workspaces.tab_count(), 2);
            assert_eq!(app_ref.workspaces.active_tab_id(), initial_tab_id);
            assert!(paths_equal(
                &app_ref
                    .workspaces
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
        let root = TempFixtureDir::new("tb_nav");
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
                    .workspaces
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &child
            ));
            assert!(!app_ref.workspaces.is_active_bookmarked());
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.try_find("toolbar-home").is_none());

            // Go back -> returns to bookmarked root and toolbar shows Bookmarked again
            window.click("nav-back", cx);
            window.render_frame(cx);

            assert!(app.read(cx).workspaces.is_active_bookmarked());
            assert!(window.find_by_label("Bookmarked").visible());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
