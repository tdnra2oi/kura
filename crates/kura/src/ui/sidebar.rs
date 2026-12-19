use super::app::KuraApp;
use super::icon_rail::SECTION_MINIMIZE_GLYPH;
use super::theme::{chip_button, ghost_action_button, surface_colors};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, TestSupportExt as _, div, px,
};
use kura_core::model::{Tab, display_name_for_path};
use kura_core::sidebar::SidebarSection;
use std::path::{Path, PathBuf};

impl KuraApp {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show_bookmarks = self.sidebar.is_visible(SidebarSection::Bookmarks);
        let show_tabs = self.sidebar.is_visible(SidebarSection::Tabs);
        let show_drives = self.sidebar.is_visible(SidebarSection::Drives);

        let active_id = self.workspace.active_tab_id();
        let current_path = self
            .workspace
            .active_tab()
            .map(|t| t.current_path.clone())
            .unwrap_or_else(|| PathBuf::from("C:\\"));

        let bookmark_items: Vec<AnyElement> = if show_bookmarks {
            self.workspace
                .bookmarks()
                .iter()
                .enumerate()
                .map(|(ix, path)| self.render_sidebar_bookmark(ix, path, cx))
                .collect()
        } else {
            Vec::new()
        };

        let tab_items: Vec<AnyElement> = if show_tabs {
            self.workspace
                .tabs()
                .iter()
                .map(|tab| self.render_sidebar_tab(tab, tab.id == active_id, cx))
                .collect()
        } else {
            Vec::new()
        };

        let drive_chips: Vec<AnyElement> = if show_drives {
            self.drives
                .iter()
                .enumerate()
                .map(|(ix, drive)| {
                    let label = display_name_for_path(drive);
                    let target = drive.clone();
                    chip_button(("drive-chip", ix), cx)
                        .test_support()
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.workspace.open_or_focus_path(target.clone());
                            this.persist_and_refresh(true, cx);
                        }))
                        .child(label)
                        .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };

        let theme = cx.theme();
        let sidebar_bg = surface_colors(cx).sidebar;
        let sidebar_fg = theme.sidebar_foreground;
        let sidebar_border = theme.sidebar_border;
        let muted_fg = theme.muted_foreground;

        div()
            .id("sidebar-panel")
            .test_support()
            .w(px(255.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(sidebar_border)
            // Sidebar header
            .child(
                div()
                    .px_3()
                    .py_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(sidebar_border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(sidebar_fg)
                                    .child("Kura"),
                            )
                            .child(div().text_xs().text_color(muted_fg).child("Single Window")),
                    ),
            )
            // Upper/middle body: always kept flex_1 so Drives remains bottom-anchored even when
            // Tabs (or both Bookmarks and Tabs) are minimized.
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px_2()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(show_bookmarks, |d| {
                        d.child(
                            div()
                                .id("sidebar-bookmarks-section")
                                .test_support()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .id("sidebar-bookmarks-heading")
                                                .aria_label("Bookmarks")
                                                .test_support()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(muted_fg)
                                                .child("Bookmarks"),
                                        )
                                        .child(self.render_section_minimize_button(
                                            "sidebar-bookmarks-minimize",
                                            "Minimize Bookmarks",
                                            SidebarSection::Bookmarks,
                                            cx,
                                        )),
                                )
                                .child(div().flex().flex_col().gap_0p5().children(
                                    if bookmark_items.is_empty() {
                                        vec![
                                            div()
                                                .id("bookmarks-empty")
                                                .test_support()
                                                .px_2()
                                                .py_1()
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .child("No bookmarks yet")
                                                .into_any_element(),
                                        ]
                                    } else {
                                        bookmark_items
                                    },
                                )),
                        )
                    })
                    .when(show_bookmarks && show_tabs, |d| {
                        d.child(div().my_1().h(px(1.0)).bg(sidebar_border))
                    })
                    .when(show_tabs, |d| {
                        d.child(
                            div()
                                .id("sidebar-tabs-section")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .id("sidebar-tabs-heading")
                                                .aria_label("Tabs")
                                                .test_support()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(muted_fg)
                                                .child("Tabs"),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    chip_button("new-tab-btn", cx)
                                                        .test_support()
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _win, cx| {
                                                                this.workspace.open_new_tab(
                                                                    current_path.clone(),
                                                                );
                                                                this.persist_and_refresh(true, cx);
                                                            },
                                                        ))
                                                        .child("+ Tab"),
                                                )
                                                .child(self.render_section_minimize_button(
                                                    "sidebar-tabs-minimize",
                                                    "Minimize Tabs",
                                                    SidebarSection::Tabs,
                                                    cx,
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .children(tab_items),
                                ),
                        )
                    }),
            )
            // Drives quick-jump footer
            .when(show_drives, |d| {
                d.child(
                    div()
                        .id("sidebar-drives-section")
                        .test_support()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(sidebar_border)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .id("sidebar-drives-heading")
                                        .aria_label("Drives")
                                        .test_support()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(muted_fg)
                                        .child("Drives"),
                                )
                                .child(self.render_section_minimize_button(
                                    "sidebar-drives-minimize",
                                    "Minimize Drives",
                                    SidebarSection::Drives,
                                    cx,
                                )),
                        )
                        .child(div().flex().flex_wrap().gap_1().children(drive_chips)),
                )
            })
    }

    fn render_section_minimize_button(
        &self,
        id: &'static str,
        aria_label: &'static str,
        section: SidebarSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        ghost_action_button(id, cx)
            .aria_label(aria_label)
            .test_support()
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                this.minimize_sidebar_section(section, cx);
            }))
            .child(SECTION_MINIMIZE_GLYPH)
            .into_any_element()
    }

    fn render_sidebar_bookmark(
        &self,
        ix: usize,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = path.to_path_buf();
        let remove_target = target.clone();
        let title_text = display_name_for_path(path);

        let theme = cx.theme();
        let hover_bg = theme.sidebar_accent;
        let label_color = theme.sidebar_foreground;

        div()
            .id(("bookmark-item", ix))
            .aria_label(title_text.clone())
            .test_support()
            .px_2()
            .py_0p5()
            .rounded_md()
            .bg(theme.transparent)
            .hover(move |s| s.bg(hover_bg))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                this.workspace.open_or_focus_path(target.clone());
                this.persist_and_refresh(true, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(label_color)
                    .child(title_text),
            )
            .child(
                ghost_action_button(("bookmark-remove", ix), cx)
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        if this.workspace.remove_bookmark(&remove_target) {
                            this.persist_and_refresh(false, cx);
                        }
                    }))
                    .child("×"),
            )
            .into_any_element()
    }

    fn render_sidebar_tab(&self, tab: &Tab, is_active: bool, cx: &mut Context<Self>) -> AnyElement {
        let tab_id = tab.id;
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

        let mut row = div()
            .id(("tab-item", tab_id.0))
            .test_support()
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
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                this.workspace.select_tab(tab_id);
                this.persist_and_refresh(true, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(label_color)
                    .child(tab.title.clone()),
            );

        // Close button for all tabs whenever more than 1 tab exists
        if self.workspace.tab_count() > 1 {
            row = row.child(
                ghost_action_button(("tab-close", tab_id.0), cx)
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        if this.workspace.close_tab(tab_id) {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("×"),
            );
        }

        row.into_any_element()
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
    fn bookmark_click_opens_new_tab_or_focuses_existing_without_overwriting_active_tab(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("bm_a");
        let dir_b = TempFixtureDir::new("bm_b");
        fs::write(dir_b.path().join("hello.txt"), b"hi").expect("write hello.txt");

        let ws = workspace_from_paths(&[dir_b.path()], &[dir_a.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // Clicking an unopened bookmark opens a new tab without overwriting Tab 1
        vcx.update(|window, cx| {
            assert!(window.find(("bookmark-item", 0usize)).visible());
            window.click(("bookmark-item", 0usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspace.tab_count(), 2);
            assert!(paths_equal(
                &app_ref.workspace.tabs()[0].current_path,
                dir_a.path()
            ));
            assert!(paths_equal(
                &app_ref
                    .workspace
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_b.path()
            ));
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });

        // Switch back to Tab 1, then click the same bookmark -> focuses Tab 2 without duplicating
        let tab_a_id = vcx.update(|_window, cx| app.read(cx).workspace.tabs()[0].id);
        let tab_b_id = vcx.update(|_window, cx| app.read(cx).workspace.tabs()[1].id);
        vcx.update(|window, cx| {
            window.click(("tab-item", tab_a_id.0), cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspace.active_tab_id(), tab_a_id);

            window.click(("bookmark-item", 0usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspace.tab_count(), 2);
            assert_eq!(app_ref.workspace.active_tab_id(), tab_b_id);
            assert!(paths_equal(
                &app_ref.workspace.tabs()[0].current_path,
                dir_a.path()
            ));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn bookmark_remove_updates_only_bookmarks_and_does_not_close_or_open_tabs(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("rm_a");
        let dir_b = TempFixtureDir::new("rm_b");

        let ws = workspace_from_paths(&[dir_a.path(), dir_b.path()], &[dir_a.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            // Remove bookmark 1 (dir_b, not currently open): must NOT bubble and open dir_b as a tab
            window.click(("bookmark-remove", 1usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspace.bookmarks().len(), 1);
            assert!(paths_equal(&app_ref.workspace.bookmarks()[0], dir_a.path()));
            assert_eq!(app_ref.workspace.tab_count(), 1);
            assert!(paths_equal(
                &app_ref
                    .workspace
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_a.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].bookmarks.len(), 1);

            // Remove bookmark 0 (dir_a, currently open in active tab): tab stays open, empty placeholder appears
            window.click(("bookmark-remove", 0usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(app_ref.workspace.bookmarks().is_empty());
            assert_eq!(app_ref.workspace.tab_count(), 1);
            assert!(paths_equal(
                &app_ref
                    .workspace
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_a.path()
            ));
            assert!(window.find("bookmarks-empty").visible());
            assert!(window.try_find(("bookmark-item", 0usize)).is_none());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(saved_sessions.borrow()[1].bookmarks.is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn all_tabs_are_closable_except_final_tab_and_closing_keeps_bookmarks(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("close_a");
        let dir_b = TempFixtureDir::new("close_b");

        let ws = workspace_from_paths(&[dir_a.path()], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspace.tabs();
            (tabs[0].id, tabs[1].id)
        });

        vcx.update(|window, cx| {
            // Both tabs show close buttons, even though tab_a's path is bookmarked
            assert!(window.find(("tab-close", tab_a_id.0)).visible());
            assert!(window.find(("tab-close", tab_b_id.0)).visible());

            // Close tab_a -> switches to tab_b, bookmark remains intact, last tab loses close button
            window.click(("tab-close", tab_a_id.0), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspace.tab_count(), 1);
            assert_eq!(app_ref.workspace.active_tab_id(), tab_b_id);
            assert!(app_ref.workspace.is_bookmarked(dir_a.path()));
            assert!(window.try_find(("tab-close", tab_b_id.0)).is_none());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].tabs.len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn new_tab_button_duplicates_active_folder_and_hides_legacy_pin_home_controls(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("new_tab_a");
        let ws = workspace_from_paths(&[dir_a.path()], &[dir_a.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            assert!(window.find_by_label("Bookmarks").visible());
            assert!(window.find_by_label("Tabs").visible());
            assert!(window.find_by_label("Drives").visible());
            assert!(window.try_find("toolbar-home").is_none());
            assert!(window.try_find("toolbar-pin").is_none());

            window.click("new-tab-btn", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspace.tab_count(), 2);
            assert!(paths_equal(
                &app_ref.workspace.tabs()[0].current_path,
                dir_a.path()
            ));
            assert!(paths_equal(
                &app_ref.workspace.tabs()[1].current_path,
                dir_a.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn sidebar_bookmarks_use_plain_names_and_compact_row_density(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("dense_a");
        let dir_b = TempFixtureDir::new("dense_b");
        let bookmark_name = kura_core::model::display_name_for_path(dir_b.path());

        let ws = workspace_from_paths(&[dir_b.path()], &[dir_a.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let tab_a_id = vcx.update(|_window, cx| app.read(cx).workspace.tabs()[0].id);

        vcx.update(|window, _cx| {
            // Bookmark label is plain display name without leading star prefix
            let prefixed_name = format!("★ {bookmark_name}");
            assert!(window.find_by_label(bookmark_name.as_str()).visible());
            assert!(window.try_find_by_label(prefixed_name.as_str()).is_none());

            // Both bookmark row (with `×`) and single-tab row (without `×`) stay compact (24-28px)
            let bookmark_h = f32::from(window.find(("bookmark-item", 0usize)).bounds().size.height);
            let tab_h = f32::from(window.find(("tab-item", tab_a_id.0)).bounds().size.height);
            assert!(
                (24.0..=28.0).contains(&bookmark_h),
                "expected compact bookmark row height in 24..=28px, got {bookmark_h}px"
            );
            assert!(
                (24.0..=28.0).contains(&tab_h),
                "expected compact tab row height in 24..=28px, got {tab_h}px"
            );
            assert!(
                (bookmark_h - tab_h).abs() <= 0.5,
                "close button should not inflate row height: bookmark={bookmark_h}px vs tab={tab_h}px"
            );
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }
}
