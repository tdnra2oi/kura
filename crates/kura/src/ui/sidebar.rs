use super::app::KuraApp;
use super::icon_rail::SECTION_MINIMIZE_GLYPH;
use super::theme::{
    chip_button, ghost_action_button, section_header_action_button, section_header_icon_button,
    surface_colors,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, TestSupportExt as _, div, px,
};
use kura_core::model::{Tab, display_name_for_path};
use kura_core::sidebar::SidebarSection;
use std::path::{Path, PathBuf};

pub(super) const SECTION_HEADER_HEIGHT: f32 = 30.0;

pub(super) struct SectionHeaderConfig {
    pub(super) bar_id: &'static str,
    pub(super) heading_id: &'static str,
    pub(super) title: &'static str,
    pub(super) minimize_id: &'static str,
    pub(super) minimize_aria_label: &'static str,
    pub(super) section: SidebarSection,
    pub(super) show_top_border: bool,
    pub(super) extra_action: Option<AnyElement>,
}

impl KuraApp {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show_workspaces = self.sidebar.is_visible(SidebarSection::Workspaces);
        let show_bookmarks = self.sidebar.is_visible(SidebarSection::Bookmarks);
        let show_tabs = self.sidebar.is_visible(SidebarSection::Tabs);
        let show_drives = self.sidebar.is_visible(SidebarSection::Drives);

        let active_id = self.workspaces.active_tab_id();
        let current_path = self
            .workspaces
            .active_tab()
            .map(|t| t.current_path.clone())
            .unwrap_or_else(|| PathBuf::from("C:\\"));

        let bookmark_items: Vec<AnyElement> = if show_bookmarks {
            self.workspaces
                .bookmarks()
                .iter()
                .enumerate()
                .map(|(ix, path)| self.render_sidebar_bookmark(ix, path, cx))
                .collect()
        } else {
            Vec::new()
        };

        let tab_items: Vec<AnyElement> = if show_tabs {
            self.workspaces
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
                            this.workspaces.open_or_focus_path(target.clone());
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
            // Upper/middle body: always kept flex_1 so Drives remains bottom-anchored even when
            // Tabs (or all upper sections) are minimized.
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(show_workspaces, |d| {
                        d.child(self.render_workspaces_section(cx))
                    })
                    .when(show_bookmarks, |d| {
                        d.child(
                            div()
                                .id("sidebar-bookmarks-section")
                                .test_support()
                                .flex()
                                .flex_col()
                                .child(self.render_section_header(
                                    SectionHeaderConfig {
                                        bar_id: "sidebar-bookmarks-header",
                                        heading_id: "sidebar-bookmarks-heading",
                                        title: "Bookmarks",
                                        minimize_id: "sidebar-bookmarks-minimize",
                                        minimize_aria_label: "Minimize Bookmarks",
                                        section: SidebarSection::Bookmarks,
                                        show_top_border: show_workspaces,
                                        extra_action: None,
                                    },
                                    cx,
                                ))
                                .child(div().px_2().py_1p5().flex().flex_col().gap_0p5().children(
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
                    .when(show_tabs, |d| {
                        let new_tab_btn = section_header_action_button("new-tab-btn", cx)
                            .test_support()
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.workspaces.open_new_tab(current_path.clone());
                                this.persist_and_refresh(true, cx);
                            }))
                            .child("+ Tab")
                            .into_any_element();

                        d.child(
                            div()
                                .id("sidebar-tabs-section")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .child(self.render_section_header(
                                    SectionHeaderConfig {
                                        bar_id: "sidebar-tabs-header",
                                        heading_id: "sidebar-tabs-heading",
                                        title: "Tabs",
                                        minimize_id: "sidebar-tabs-minimize",
                                        minimize_aria_label: "Minimize Tabs",
                                        section: SidebarSection::Tabs,
                                        show_top_border: show_workspaces || show_bookmarks,
                                        extra_action: Some(new_tab_btn),
                                    },
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .px_2()
                                        .py_1p5()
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
                        .flex()
                        .flex_col()
                        .child(self.render_section_header(
                            SectionHeaderConfig {
                                bar_id: "sidebar-drives-header",
                                heading_id: "sidebar-drives-heading",
                                title: "Drives",
                                minimize_id: "sidebar-drives-minimize",
                                minimize_aria_label: "Minimize Drives",
                                section: SidebarSection::Drives,
                                show_top_border: true,
                                extra_action: None,
                            },
                            cx,
                        ))
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .children(drive_chips),
                        ),
                )
            })
    }

    pub(super) fn render_section_header(
        &self,
        config: SectionHeaderConfig,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let header_bg = surface_colors(cx).sidebar_section_header;
        let border_color = theme.sidebar_border;
        let title_fg = theme.sidebar_foreground;

        div()
            .id(config.bar_id)
            .test_support()
            .w_full()
            .h(px(SECTION_HEADER_HEIGHT))
            .px_3()
            .bg(header_bg)
            .when(config.show_top_border, |d| d.border_t_1())
            .border_b_1()
            .border_color(border_color)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .id(config.heading_id)
                    .aria_label(config.title)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(title_fg)
                    .child(config.title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when_some(config.extra_action, |d, action| d.child(action))
                    .child(self.render_section_minimize_button(
                        config.minimize_id,
                        config.minimize_aria_label,
                        config.section,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_section_minimize_button(
        &self,
        id: &'static str,
        aria_label: &'static str,
        section: SidebarSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        section_header_icon_button(id, cx)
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
                this.workspaces.open_or_focus_path(target.clone());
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
                        if this.workspaces.remove_bookmark(&remove_target) {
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
                this.workspaces.select_tab(tab_id);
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
        if self.workspaces.tab_count() > 1 {
            row = row.child(
                ghost_action_button(("tab-close", tab_id.0), cx)
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        if this.workspaces.close_tab(tab_id) {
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
    use super::SECTION_HEADER_HEIGHT;
    use crate::ui::test_helpers::{
        TempFixtureDir, open_test_app_with_session, open_test_app_with_workspace,
        workspace_from_paths,
    };
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use kura_core::model::{display_name_for_path, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::PathBuf;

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
            assert_eq!(app_ref.workspaces.tab_count(), 2);
            assert!(paths_equal(
                &app_ref.workspaces.tabs()[0].current_path,
                dir_a.path()
            ));
            assert!(paths_equal(
                &app_ref
                    .workspaces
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
        let tab_a_id = vcx.update(|_window, cx| app.read(cx).workspaces.tabs()[0].id);
        let tab_b_id = vcx.update(|_window, cx| app.read(cx).workspaces.tabs()[1].id);
        vcx.update(|window, cx| {
            window.click(("tab-item", tab_a_id.0), cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces.active_tab_id(), tab_a_id);

            window.click(("bookmark-item", 0usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces.tab_count(), 2);
            assert_eq!(app_ref.workspaces.active_tab_id(), tab_b_id);
            assert!(paths_equal(
                &app_ref.workspaces.tabs()[0].current_path,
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
            assert_eq!(app_ref.workspaces.bookmarks().len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces.bookmarks()[0],
                dir_a.path()
            ));
            assert_eq!(app_ref.workspaces.tab_count(), 1);
            assert!(paths_equal(
                &app_ref
                    .workspaces
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_a.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].workspaces[0].bookmarks.len(), 1);

            // Remove bookmark 0 (dir_a, currently open in active tab): tab stays open, empty placeholder appears
            window.click(("bookmark-remove", 0usize), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(app_ref.workspaces.bookmarks().is_empty());
            assert_eq!(app_ref.workspaces.tab_count(), 1);
            assert!(paths_equal(
                &app_ref
                    .workspaces
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_a.path()
            ));
            assert!(window.find("bookmarks-empty").visible());
            assert!(window.try_find(("bookmark-item", 0usize)).is_none());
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
    fn all_tabs_are_closable_except_final_tab_and_closing_keeps_bookmarks(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("close_a");
        let dir_b = TempFixtureDir::new("close_b");

        let ws = workspace_from_paths(&[dir_a.path()], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspaces.tabs();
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
            assert_eq!(app_ref.workspaces.tab_count(), 1);
            assert_eq!(app_ref.workspaces.active_tab_id(), tab_b_id);
            assert!(app_ref.workspaces.is_bookmarked(dir_a.path()));
            assert!(window.try_find(("tab-close", tab_b_id.0)).is_none());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].workspaces[0].tabs.len(), 1);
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
            assert!(window.find_by_label("Workspaces").visible());
            assert!(window.find_by_label("Bookmarks").visible());
            assert!(window.find_by_label("Tabs").visible());
            assert!(window.find_by_label("Drives").visible());
            assert!(window.try_find("toolbar-home").is_none());
            assert!(window.try_find("toolbar-pin").is_none());

            window.click("new-tab-btn", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces.tab_count(), 2);
            assert!(paths_equal(
                &app_ref.workspaces.tabs()[0].current_path,
                dir_a.path()
            ));
            assert!(paths_equal(
                &app_ref.workspaces.tabs()[1].current_path,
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

        let tab_a_id = vcx.update(|_window, cx| app.read(cx).workspaces.tabs()[0].id);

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

    #[gpui_kit::test]
    fn section_headers_start_at_sidebar_top_and_align_uniformly_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let dir = TempFixtureDir::new("header_bars");
        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: vec![dir.path().to_path_buf()],
                tabs: vec![PersistedTab {
                    title: display_name_for_path(dir.path()),
                    current_path: dir.path().to_path_buf(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let drives = vec![PathBuf::from("drives/c"), PathBuf::from("drives/d")];
        let (_app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, drives);

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);

                let panel_bounds = window.find("sidebar-panel").bounds();
                let panel_top = f32::from(panel_bounds.top());
                let panel_inner_w = f32::from(panel_bounds.size.width) - 1.0;

                let ws_header = window.find("sidebar-workspaces-header").bounds();
                let bm_header = window.find("sidebar-bookmarks-header").bounds();
                let tabs_header = window.find("sidebar-tabs-header").bounds();
                let drives_header = window.find("sidebar-drives-header").bounds();

                // First visible section (Workspaces) starts flush at the sidebar top.
                assert!(
                    (f32::from(ws_header.top()) - panel_top).abs() <= 1.0,
                    "expected Workspaces header flush with sidebar top ({panel_top}px), got {}px",
                    f32::from(ws_header.top())
                );

                // All four header bars span full sidebar inner width and share identical height.
                for (name, bounds) in [
                    ("Workspaces", ws_header),
                    ("Bookmarks", bm_header),
                    ("Tabs", tabs_header),
                    ("Drives", drives_header),
                ] {
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    assert!(
                        (w - panel_inner_w).abs() <= 1.5,
                        "expected {name} header width ~{panel_inner_w}px, got {w}px"
                    );
                    assert!(
                        (h - SECTION_HEADER_HEIGHT).abs() <= 0.5,
                        "expected {name} header height ~{SECTION_HEADER_HEIGHT}px, got {h}px"
                    );
                }

                // Heading left edges and minimize button right edges align across all sections.
                let ws_heading_left =
                    f32::from(window.find("sidebar-workspaces-heading").bounds().left());
                let bm_heading_left =
                    f32::from(window.find("sidebar-bookmarks-heading").bounds().left());
                let tabs_heading_left =
                    f32::from(window.find("sidebar-tabs-heading").bounds().left());
                let drives_heading_left =
                    f32::from(window.find("sidebar-drives-heading").bounds().left());
                for (name, left) in [
                    ("Bookmarks", bm_heading_left),
                    ("Tabs", tabs_heading_left),
                    ("Drives", drives_heading_left),
                ] {
                    assert!(
                        (ws_heading_left - left).abs() <= 0.5,
                        "heading left mismatch: Workspaces={ws_heading_left}px vs {name}={left}px"
                    );
                }

                let ws_min_bounds = window.find("sidebar-workspaces-minimize").bounds();
                let ws_min_right = f32::from(ws_min_bounds.right());
                let bm_min_right =
                    f32::from(window.find("sidebar-bookmarks-minimize").bounds().right());
                let tabs_min_bounds = window.find("sidebar-tabs-minimize").bounds();
                let tabs_min_right = f32::from(tabs_min_bounds.right());
                let drives_min_right =
                    f32::from(window.find("sidebar-drives-minimize").bounds().right());
                for (name, right) in [
                    ("Bookmarks", bm_min_right),
                    ("Tabs", tabs_min_right),
                    ("Drives", drives_min_right),
                ] {
                    assert!(
                        (ws_min_right - right).abs() <= 0.5,
                        "minimize right mismatch: Workspaces={ws_min_right}px vs {name}={right}px"
                    );
                }

                // `+ New` and `+ Tab` align uniformly with their adjacent minimize buttons.
                let new_ws_bounds = window.find("new-workspace-btn").bounds();
                assert!(
                    (f32::from(new_ws_bounds.size.height) - 22.0).abs() <= 0.5,
                    "expected + New height ~22.0px, got {}px",
                    f32::from(new_ws_bounds.size.height)
                );
                assert!(
                    (f32::from(new_ws_bounds.center().y) - f32::from(ws_min_bounds.center().y))
                        .abs()
                        <= 0.5,
                    "expected + New and Workspaces minimize vertical centers to match"
                );
                assert!(
                    f32::from(new_ws_bounds.right()) < f32::from(ws_min_bounds.left()),
                    "expected + New to sit left of Workspaces minimize button"
                );

                let new_tab_bounds = window.find("new-tab-btn").bounds();
                let new_tab_h = f32::from(new_tab_bounds.size.height);
                let tabs_min_h = f32::from(tabs_min_bounds.size.height);
                assert!(
                    (new_tab_h - 22.0).abs() <= 0.5,
                    "expected + Tab height ~22.0px, got {new_tab_h}px"
                );
                assert!(
                    (tabs_min_h - 22.0).abs() <= 0.5,
                    "expected Tabs minimize height ~22.0px, got {tabs_min_h}px"
                );
                let new_tab_cy = f32::from(new_tab_bounds.center().y);
                let tabs_min_cy = f32::from(tabs_min_bounds.center().y);
                assert!(
                    (new_tab_cy - tabs_min_cy).abs() <= 0.5,
                    "expected + Tab and Tabs minimize vertical centers to match: {new_tab_cy}px vs {tabs_min_cy}px"
                );
                assert!(
                    f32::from(new_tab_bounds.right()) < f32::from(tabs_min_bounds.left()),
                    "expected + Tab to sit left of Tabs minimize button"
                );
            }

            // Minimizing Workspaces moves Bookmarks header flush to the sidebar top.
            let panel_top = f32::from(window.find("sidebar-panel").bounds().top());
            window.click("sidebar-workspaces-minimize", cx);
            window.render_frame(cx);
            let bm_top_after_hide_ws =
                f32::from(window.find("sidebar-bookmarks-header").bounds().top());
            assert!(
                (bm_top_after_hide_ws - panel_top).abs() <= 1.0,
                "expected Bookmarks header flush with sidebar top ({panel_top}px) after minimizing Workspaces, got {bm_top_after_hide_ws}px"
            );

            // Minimizing Bookmarks moves Tabs header flush to the sidebar top.
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);
            let tabs_top_after_hide =
                f32::from(window.find("sidebar-tabs-header").bounds().top());
            assert!(
                (tabs_top_after_hide - panel_top).abs() <= 1.0,
                "expected Tabs header flush with sidebar top ({panel_top}px) after minimizing Bookmarks, got {tabs_top_after_hide}px"
            );

            // Restoring Bookmarks brings it back to the top (since Workspaces is still hidden).
            window.click("rail-toggle-bookmarks", cx);
            window.render_frame(cx);
            let bm_top_after_restore =
                f32::from(window.find("sidebar-bookmarks-header").bounds().top());
            assert!(
                (bm_top_after_restore - panel_top).abs() <= 1.0,
                "expected Bookmarks header flush with sidebar top ({panel_top}px) after restore, got {bm_top_after_restore}px"
            );

            assert_eq!(saved_sessions.borrow().len(), 3);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
