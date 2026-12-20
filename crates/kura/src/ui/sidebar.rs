use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{chip_button, ghost_action_button, section_header_icon_button, surface_colors};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, IntoElement, MouseButton, Point, ScrollHandle, Stateful,
    TestSupportExt as _, div, px, relative,
};
use kura_core::model::display_name_for_path;
use kura_core::sidebar::SidebarSection;
use std::path::Path;

pub(super) const SECTION_HEADER_HEIGHT: f32 = 30.0;

/// Scroll handles for non-virtualized left-sidebar sections (`Workspaces` and `Bookmarks`).
#[derive(Default)]
pub(super) struct SidebarScrollHandles {
    workspaces: ScrollHandle,
    bookmarks: ScrollHandle,
}

impl SidebarScrollHandles {
    pub(super) fn workspaces(&self) -> &ScrollHandle {
        &self.workspaces
    }

    pub(super) fn bookmarks(&self) -> &ScrollHandle {
        &self.bookmarks
    }

    pub(super) fn scroll_workspace_into_view(&self, index: usize) {
        self.workspaces.scroll_to_item(index);
    }

    pub(super) fn scroll_workspaces_to_bottom(&self) {
        self.workspaces.scroll_to_bottom();
    }

    pub(super) fn scroll_bookmarks_to_bottom(&self) {
        self.bookmarks.scroll_to_bottom();
    }

    pub(super) fn reset_bookmarks(&self) {
        self.bookmarks.set_offset(Point::default());
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SidebarHeightLimits {
    workspaces: Option<f32>,
    bookmarks: Option<f32>,
}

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
        let show_folders = self.sidebar.is_visible(SidebarSection::Folders);
        let show_drives = self.sidebar.is_visible(SidebarSection::Drives);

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
                        .child(ui_icon(IconName::HardDrive, Size::XSmall))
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
        let limits = sidebar_height_limits(show_workspaces, show_bookmarks, show_folders);

        let bookmark_body_items = if bookmark_items.is_empty() {
            vec![
                div()
                    .id("bookmarks-empty")
                    .test_support()
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(muted_fg)
                    .child("No bookmarks yet")
                    .into_any_element(),
            ]
        } else {
            bookmark_items
        };

        div()
            .id("sidebar-panel")
            .test_support()
            .flex_shrink_0()
            .w(px(255.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(sidebar_border)
            // Upper body: always kept flex_1 so Drives remains bottom-anchored even when
            // upper sections are minimized.
            .child(
                div()
                    .id("sidebar-upper-body")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(show_workspaces, |d| {
                        d.child(self.render_workspaces_section(limits.workspaces, cx))
                    })
                    .when(show_bookmarks, |d| {
                        d.child(
                            apply_sidebar_section_height(
                                div().id("sidebar-bookmarks-section"),
                                limits.bookmarks,
                            )
                            .test_support()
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
                            .child(render_scrollable_section_body(
                                "sidebar-bookmarks-viewport",
                                "sidebar-bookmarks-list",
                                "sidebar-bookmarks-scrollbar",
                                self.sidebar_scroll.bookmarks(),
                                bookmark_body_items,
                            )),
                        )
                    })
                    .when(show_folders, |d| {
                        d.child(
                            div()
                                .id("sidebar-folders-section")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .child(self.render_section_header(
                                    SectionHeaderConfig {
                                        bar_id: "sidebar-folders-header",
                                        heading_id: "sidebar-folders-heading",
                                        title: "Folders",
                                        minimize_id: "sidebar-folders-minimize",
                                        minimize_aria_label: "Minimize Folders",
                                        section: SidebarSection::Folders,
                                        show_top_border: show_workspaces || show_bookmarks,
                                        extra_action: None,
                                    },
                                    cx,
                                ))
                                .child(
                                    div()
                                        .id("sidebar-folders-viewport")
                                        .test_support()
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .child(self.folder_tree.clone()),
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
                        .flex_shrink_0()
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
            .flex_shrink_0()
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
            .child(ui_icon(IconName::Minus, Size::XSmall))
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
        let icon_color = theme.muted_foreground;

        div()
            .id(("bookmark-item", ix))
            .aria_label(title_text.clone())
            .test_support()
            .flex_shrink_0()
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
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui_icon(IconName::StarFill, Size::Small).text_color(icon_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(label_color)
                            .child(title_text),
                    ),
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
                    .child(ui_icon(IconName::Close, Size::XSmall)),
            )
            .into_any_element()
    }
}

/// Applies content-hugging vertical sizing and an optional proportional ceiling to a sidebar section.
pub(super) fn apply_sidebar_section_height(
    el: Stateful<Div>,
    max_height_ratio: Option<f32>,
) -> Stateful<Div> {
    let base = el.min_h_0().overflow_hidden().flex().flex_col();
    match max_height_ratio {
        Some(ratio) => base.flex_shrink_0().max_h(relative(ratio)),
        None => base.flex_initial(),
    }
}

/// Renders an independently vertically scrollable sidebar list with an explicit scrollbar ID.
///
/// Using `Scrollbar::vertical` with an explicit ID avoids element ID collisions caused by
/// `ScrollableElement::vertical_scrollbar`, which derives IDs from `Location::caller()`.
pub(super) fn render_scrollable_section_body(
    viewport_id: &'static str,
    list_id: &'static str,
    scrollbar_id: &'static str,
    scroll_handle: &ScrollHandle,
    items: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(viewport_id)
        .test_support()
        .relative()
        .flex_initial()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .id(list_id)
                .test_support()
                .flex_initial()
                .min_h_0()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(scroll_handle)
                // Right padding of 12px (+ 8px row padding = 20px) keeps trailing buttons clear
                // of the 16px overlay scrollbar track.
                .pl_2()
                .pr_3()
                .py_1p5()
                .flex()
                .flex_col()
                .gap_0p5()
                .children(items),
        )
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(scroll_handle)
                    .id(scrollbar_id)
                    .viewport_from_layout(),
            ),
        )
        .into_any_element()
}

fn sidebar_height_limits(
    show_workspaces: bool,
    show_bookmarks: bool,
    show_folders: bool,
) -> SidebarHeightLimits {
    match (show_workspaces, show_bookmarks, show_folders) {
        // Reserve at least 45% of the upper body for Folders when all three sections are visible.
        (true, true, true) => SidebarHeightLimits {
            workspaces: Some(0.25),
            bookmarks: Some(0.30),
        },
        (true, false, true) => SidebarHeightLimits {
            workspaces: Some(0.35),
            bookmarks: None,
        },
        (false, true, true) => SidebarHeightLimits {
            workspaces: None,
            bookmarks: Some(0.40),
        },
        // When Folders is minimized, cap Workspaces at 35% so an overflowing Bookmarks list cannot
        // squish it, while letting Bookmarks absorb all remaining height without dead space.
        (true, true, false) => SidebarHeightLimits {
            workspaces: Some(0.35),
            bookmarks: None,
        },
        _ => SidebarHeightLimits {
            workspaces: None,
            bookmarks: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{SECTION_HEADER_HEIGHT, SidebarHeightLimits, sidebar_height_limits};
    use crate::ui::test_helpers::{
        TempFixtureDir, open_test_app_with_session, open_test_app_with_session_and_size,
        open_test_app_with_workspace, workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{ScrollDelta, TestAppContext, point, px, size};
    use kura_core::model::{display_name_for_path, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::{SidebarState, SidebarVisibility};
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
    fn sidebar_omits_tabs_section_and_keeps_four_sections(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("sb_four_a");
        let ws = workspace_from_paths(&[dir_a.path()], &[dir_a.path()]);
        let (_app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, _cx| {
            assert!(window.find_by_label("Workspaces").visible());
            assert!(window.find_by_label("Bookmarks").visible());
            assert!(window.find_by_label("Folders").visible());
            assert!(window.find_by_label("Drives").visible());
            assert!(window.try_find("sidebar-tabs-section").is_none());
            assert!(window.try_find("sidebar-tabs-header").is_none());
            assert!(window.try_find_by_label("Tabs").is_none());
            assert!(window.try_find("toolbar-home").is_none());
            assert!(window.try_find("toolbar-pin").is_none());
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn sidebar_bookmarks_use_plain_names_and_compact_row_density(cx: &mut TestAppContext) {
        let dir_a = TempFixtureDir::new("dense_a");
        let dir_b = TempFixtureDir::new("dense_b");
        let bookmark_name = kura_core::model::display_name_for_path(dir_b.path());

        let ws = workspace_from_paths(&[dir_b.path()], &[dir_a.path()]);
        let (_app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, _cx| {
            // Bookmark label is plain display name without leading star prefix
            let prefixed_name = format!("★ {bookmark_name}");
            assert!(window.find_by_label(bookmark_name.as_str()).visible());
            assert!(window.try_find_by_label(prefixed_name.as_str()).is_none());

            // Bookmark row (with `×`) stays compact (24-28px)
            let bookmark_h = f32::from(window.find(("bookmark-item", 0usize)).bounds().size.height);
            assert!(
                (24.0..=28.0).contains(&bookmark_h),
                "expected compact bookmark row height in 24..=28px, got {bookmark_h}px"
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
                let folders_header = window.find("sidebar-folders-header").bounds();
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
                    ("Folders", folders_header),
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
                let folders_heading_left =
                    f32::from(window.find("sidebar-folders-heading").bounds().left());
                let drives_heading_left =
                    f32::from(window.find("sidebar-drives-heading").bounds().left());
                for (name, left) in [
                    ("Bookmarks", bm_heading_left),
                    ("Folders", folders_heading_left),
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
                let folders_min_right =
                    f32::from(window.find("sidebar-folders-minimize").bounds().right());
                let drives_min_right =
                    f32::from(window.find("sidebar-drives-minimize").bounds().right());
                for (name, right) in [
                    ("Bookmarks", bm_min_right),
                    ("Folders", folders_min_right),
                    ("Drives", drives_min_right),
                ] {
                    assert!(
                        (ws_min_right - right).abs() <= 0.5,
                        "minimize right mismatch: Workspaces={ws_min_right}px vs {name}={right}px"
                    );
                }

                // `+ New` aligns uniformly with its adjacent minimize button.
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

            // Minimizing Bookmarks leaves Drives header visible and still pinned at bottom.
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);
            assert!(window.try_find("sidebar-bookmarks-header").is_none());
            assert!(window.find("sidebar-drives-header").visible());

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

    fn make_overflow_session(
        workspace_count: usize,
        bookmark_paths: &[PathBuf],
        active_tab_path: &std::path::Path,
        folders_visible: bool,
    ) -> SessionData {
        let workspaces = (0..workspace_count)
            .map(|i| PersistedWorkspace {
                name: format!("WS {i:02}"),
                bookmarks: bookmark_paths.to_vec(),
                tabs: vec![PersistedTab {
                    title: display_name_for_path(active_tab_path),
                    current_path: active_tab_path.to_path_buf(),
                }],
                active_index: 0,
            })
            .collect();
        SessionData {
            workspaces,
            active_workspace_index: 0,
            sidebar: SidebarState::new(SidebarVisibility {
                workspaces: true,
                bookmarks: true,
                folders: folders_visible,
                drives: true,
            }),
        }
    }

    fn create_child_dirs(root: &std::path::Path, prefix: &str, count: usize) -> Vec<PathBuf> {
        (0..count)
            .map(|i| {
                let p = root.join(format!("{prefix}_{i:02}"));
                fs::create_dir(&p).expect("create child dir");
                p
            })
            .collect()
    }

    #[test]
    fn sidebar_height_limits_cover_all_visibility_combinations() {
        let cases = [
            (
                (true, true, true),
                SidebarHeightLimits {
                    workspaces: Some(0.25),
                    bookmarks: Some(0.30),
                },
            ),
            (
                (true, false, true),
                SidebarHeightLimits {
                    workspaces: Some(0.35),
                    bookmarks: None,
                },
            ),
            (
                (false, true, true),
                SidebarHeightLimits {
                    workspaces: None,
                    bookmarks: Some(0.40),
                },
            ),
            (
                (true, true, false),
                SidebarHeightLimits {
                    workspaces: Some(0.35),
                    bookmarks: None,
                },
            ),
            (
                (true, false, false),
                SidebarHeightLimits {
                    workspaces: None,
                    bookmarks: None,
                },
            ),
            (
                (false, true, false),
                SidebarHeightLimits {
                    workspaces: None,
                    bookmarks: None,
                },
            ),
            (
                (false, false, true),
                SidebarHeightLimits {
                    workspaces: None,
                    bookmarks: None,
                },
            ),
            (
                (false, false, false),
                SidebarHeightLimits {
                    workspaces: None,
                    bookmarks: None,
                },
            ),
        ];

        for ((w, b, f), expected) in cases {
            let actual = sidebar_height_limits(w, b, f);
            assert_eq!(actual, expected, "mismatch for ({w}, {b}, {f})");
            let total = actual.workspaces.unwrap_or(0.0) + actual.bookmarks.unwrap_or(0.0);
            assert!(
                total <= 1.0,
                "combined cap exceeded 1.0 for ({w}, {b}, {f}): {total}"
            );
            if f {
                let folders_guaranteed = 1.0 - total;
                assert!(
                    folders_guaranteed >= 0.449,
                    "expected Folders guaranteed >= 45% for ({w}, {b}, {f}), got {folders_guaranteed}"
                );
            }
        }
    }

    #[gpui_kit::test]
    fn sidebar_sections_hug_short_content_and_clamp_when_overflowing(cx: &mut TestAppContext) {
        let root = TempFixtureDir::new("sb_balance");
        let bm_dirs = create_child_dirs(root.path(), "bm", 20);
        let folder_dirs = create_child_dirs(root.path(), "dir", 25);

        // 1. Short content: Workspaces (1) and Bookmarks (1) hug their content.
        let short_session = make_overflow_session(1, &bm_dirs[..1], &bm_dirs[0], true);
        let (_app_short, _saved_short, _opened_short, mut vcx_short) =
            open_test_app_with_session(cx, short_session, vec![root.path().to_path_buf()]);
        vcx_short.update(|window, cx| {
            let upper_h = f32::from(window.find("sidebar-upper-body").bounds().size.height);
            let ws_h = f32::from(
                window
                    .find("sidebar-workspaces-section")
                    .bounds()
                    .size
                    .height,
            );
            let bm_h = f32::from(
                window
                    .find("sidebar-bookmarks-section")
                    .bounds()
                    .size
                    .height,
            );
            let ft_h = f32::from(window.find("sidebar-folders-section").bounds().size.height);

            assert!(
                ws_h < upper_h * 0.15,
                "expected 1-row Workspaces to hug content (< 15% of {upper_h}px), got {ws_h}px"
            );
            assert!(
                bm_h < upper_h * 0.15,
                "expected 1-row Bookmarks to hug content (< 15% of {upper_h}px), got {bm_h}px"
            );
            assert!(
                ft_h > upper_h * 0.70,
                "expected Folders to take remaining height (> 70% of {upper_h}px), got {ft_h}px"
            );
            let _ = &folder_dirs;
            let _ = cx;
        });

        // 2. Overflowing content: Workspaces (20) <= 25%, Bookmarks (20) <= 30%, Folders >= 45%.
        let full_session = make_overflow_session(20, &bm_dirs, &bm_dirs[0], true);
        let (_app, _saved, opened_files, mut vcx) =
            open_test_app_with_session(cx, full_session, vec![root.path().to_path_buf()]);
        vcx.update(|window, cx| {
            // Expand root node so Folders also overflows.
            window.click(("folder-tree-toggle", 0usize), cx);
            window.render_frame(cx);

            let upper_h = f32::from(window.find("sidebar-upper-body").bounds().size.height);
            let ws_h = f32::from(
                window
                    .find("sidebar-workspaces-section")
                    .bounds()
                    .size
                    .height,
            );
            let bm_h = f32::from(
                window
                    .find("sidebar-bookmarks-section")
                    .bounds()
                    .size
                    .height,
            );
            let ft_h = f32::from(window.find("sidebar-folders-section").bounds().size.height);

            assert!(
                ws_h <= upper_h * 0.25 + 1.0,
                "expected Workspaces clamped to 25% of {upper_h}px, got {ws_h}px"
            );
            assert!(
                bm_h <= upper_h * 0.30 + 1.0,
                "expected Bookmarks clamped to 30% of {upper_h}px, got {bm_h}px"
            );
            assert!(
                ft_h >= 260.0,
                "expected Folders not crushed (>= 260px), got {ft_h}px"
            );
            assert!(window.find("sidebar-folders-header").visible());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn sidebar_sections_scroll_independently_and_keep_layout_stable(cx: &mut TestAppContext) {
        let root = TempFixtureDir::new("sb_indep_scroll");
        let bm_dirs = create_child_dirs(root.path(), "bm", 20);
        let _folder_dirs = create_child_dirs(root.path(), "dir", 25);

        let session = make_overflow_session(20, &bm_dirs, &bm_dirs[0], true);
        let (app, _saved, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, vec![root.path().to_path_buf()]);

        vcx.update(|window, cx| {
            window.click(("folder-tree-toggle", 0usize), cx);
            window.render_frame(cx);

            let rail_before = window.find("icon-rail").bounds();
            let drives_before = window.find("sidebar-drives-section").bounds();
            let tab_bar_before = window.find("tab-bar").bounds();
            let ws_sec_before = window.find("sidebar-workspaces-section").bounds();
            let bm_sec_before = window.find("sidebar-bookmarks-section").bounds();
            let ft_sec_before = window.find("sidebar-folders-section").bounds();

            // Pre-scroll Bookmarks partway down so we can confirm workspace switching resets it.
            window.scroll(
                "sidebar-bookmarks-list",
                ScrollDelta::Lines(point(0.0, -5.0)),
                cx,
            );
            window.render_frame(cx);
            let bm_offset_before_ws_switch =
                f32::from(app.read(cx).sidebar_scroll.bookmarks().offset().y);
            assert!(
                bm_offset_before_ws_switch < -1.0,
                "expected Bookmarks list to scroll down, got offset {bm_offset_before_ws_switch}"
            );

            // Scroll Workspaces all the way down and select the last workspace.
            let last_ws_id = app.read(cx).workspaces.workspaces()[19].id();
            window.scroll(
                "sidebar-workspaces-list",
                ScrollDelta::Lines(point(0.0, -60.0)),
                cx,
            );
            window.render_frame(cx);
            assert_eq!(window.find("icon-rail").bounds(), rail_before);
            assert_eq!(
                window.find("sidebar-drives-section").bounds(),
                drives_before
            );
            assert_eq!(window.find("tab-bar").bounds(), tab_bar_before);
            assert_eq!(
                window.find("sidebar-bookmarks-section").bounds(),
                bm_sec_before
            );
            assert_eq!(
                window.find("sidebar-folders-section").bounds(),
                ft_sec_before
            );

            window.click(("workspace-item", last_ws_id.0), cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces.active_workspace_id(), last_ws_id);
            let bm_offset_after_ws_switch =
                f32::from(app.read(cx).sidebar_scroll.bookmarks().offset().y);
            assert!(
                bm_offset_after_ws_switch.abs() <= 0.5,
                "expected Bookmarks scroll reset to 0 after workspace switch, got {bm_offset_after_ws_switch}"
            );

            // Scroll Bookmarks all the way down and click the last bookmark.
            window.scroll(
                "sidebar-bookmarks-list",
                ScrollDelta::Lines(point(0.0, -60.0)),
                cx,
            );
            window.render_frame(cx);
            assert_eq!(
                window.find("sidebar-workspaces-section").bounds(),
                ws_sec_before
            );
            assert_eq!(
                window.find("sidebar-folders-section").bounds(),
                ft_sec_before
            );
            assert_eq!(window.find("icon-rail").bounds(), rail_before);
            assert_eq!(
                window.find("sidebar-drives-section").bounds(),
                drives_before
            );
            assert_eq!(window.find("tab-bar").bounds(), tab_bar_before);

            window.click(("bookmark-item", 19usize), cx);
            window.render_frame(cx);
            let active_path = app
                .read(cx)
                .workspaces
                .active_tab()
                .expect("active tab")
                .current_path
                .clone();
            assert!(
                paths_equal(&active_path, &bm_dirs[19]),
                "expected clicking last bookmark to open {:?}, got {:?}",
                bm_dirs[19],
                active_path
            );

            // Scroll Folders down and verify other sections and chrome stay fixed.
            window.scroll("folder-tree", ScrollDelta::Lines(point(0.0, -60.0)), cx);
            window.render_frame(cx);
            assert_eq!(
                window.find("sidebar-workspaces-section").bounds(),
                ws_sec_before
            );
            assert_eq!(
                window.find("sidebar-bookmarks-section").bounds(),
                bm_sec_before
            );
            assert_eq!(window.find("icon-rail").bounds(), rail_before);
            assert_eq!(
                window.find("sidebar-drives-section").bounds(),
                drives_before
            );
            assert_eq!(window.find("tab-bar").bounds(), tab_bar_before);

            // The virtualized bottom folder row is now rendered and clickable.
            let last_row_ix = app
                .read(cx)
                .folder_tree
                .read(cx)
                .visible_nodes()
                .len()
                .saturating_sub(1);
            assert!(
                window.try_find(("folder-tree-row", last_row_ix)).is_some(),
                "expected last folder tree row ({last_row_ix}) to be visible after scroll"
            );
            window.click(("folder-tree-row", last_row_ix), cx);
        });
        // Wait for FolderTreeEvent::Navigate emitted by FolderTreePanel to propagate to KuraApp.
        vcx.update(|window, cx| {
            window.render_frame(cx);
            let active_after_tree = app
                .read(cx)
                .workspaces
                .active_tab()
                .expect("active tab")
                .current_path
                .clone();
            assert!(
                paths_equal(&active_after_tree, &root.path().join("dir_24")),
                "expected clicking last folder row to navigate to dir_24, got {:?}",
                active_after_tree
            );
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn sidebar_remains_usable_in_short_window(cx: &mut TestAppContext) {
        let root = TempFixtureDir::new("sb_short_win");
        let bm_dirs = create_child_dirs(root.path(), "bm", 20);
        let _folder_dirs = create_child_dirs(root.path(), "dir", 25);

        let session = make_overflow_session(20, &bm_dirs, &bm_dirs[0], true);
        let (_app, _saved, _opened_files, mut vcx) = open_test_app_with_session_and_size(
            cx,
            session,
            vec![root.path().to_path_buf()],
            size(px(1180.0), px(480.0)),
        );

        vcx.update(|window, cx| {
            window.click(("folder-tree-toggle", 0usize), cx);
            window.render_frame(cx);

            let panel_bottom = f32::from(window.find("sidebar-panel").bounds().bottom());
            let drives_bottom = f32::from(window.find("sidebar-drives-section").bounds().bottom());
            assert!(
                (drives_bottom - panel_bottom).abs() <= 1.5,
                "expected Drives pinned to sidebar bottom ({panel_bottom}px), got {drives_bottom}px"
            );

            for (id, label) in [
                ("sidebar-workspaces-viewport", "Workspaces"),
                ("sidebar-bookmarks-viewport", "Bookmarks"),
                ("sidebar-folders-viewport", "Folders"),
            ] {
                let h = f32::from(window.find(id).bounds().size.height);
                assert!(
                    h > 50.0,
                    "expected {label} viewport usable height (> 50px) in 480px window, got {h}px"
                );
            }
        });
    }

    #[gpui_kit::test]
    fn hiding_folders_reallocates_space_cleanly_to_bookmarks_and_protects_workspaces(
        cx: &mut TestAppContext,
    ) {
        let root = TempFixtureDir::new("sb_no_folders");
        let bm_dirs = create_child_dirs(root.path(), "bm", 20);

        // Case A: 1 workspace + 20 bookmarks => Bookmarks uses > 65% of upper body.
        let session_a = make_overflow_session(1, &bm_dirs, &bm_dirs[0], false);
        let (_app_a, _saved_a, _opened_a, mut vcx_a) =
            open_test_app_with_session(cx, session_a, vec![root.path().to_path_buf()]);
        vcx_a.update(|window, _cx| {
            let upper_h = f32::from(window.find("sidebar-upper-body").bounds().size.height);
            let bm_h = f32::from(
                window
                    .find("sidebar-bookmarks-section")
                    .bounds()
                    .size
                    .height,
            );
            let panel_bottom = f32::from(window.find("sidebar-panel").bounds().bottom());
            let drives_bottom = f32::from(window.find("sidebar-drives-section").bounds().bottom());
            assert!(
                bm_h > upper_h * 0.65,
                "expected Bookmarks to expand past 65% of {upper_h}px when Workspaces is short, got {bm_h}px"
            );
            assert!(
                (drives_bottom - panel_bottom).abs() <= 1.5,
                "expected Drives bottom-anchored ({panel_bottom}px), got {drives_bottom}px"
            );
        });

        // Case B: 20 workspaces + 20 bookmarks => Workspaces stays near 35% and is not squished.
        let session_b = make_overflow_session(20, &bm_dirs, &bm_dirs[0], false);
        let (_app_b, _saved_b, _opened_b, mut vcx_b) =
            open_test_app_with_session(cx, session_b, vec![root.path().to_path_buf()]);
        vcx_b.update(|window, cx| {
            let upper_h = f32::from(window.find("sidebar-upper-body").bounds().size.height);
            let ws_h = f32::from(
                window
                    .find("sidebar-workspaces-section")
                    .bounds()
                    .size
                    .height,
            );
            let bm_h = f32::from(
                window
                    .find("sidebar-bookmarks-section")
                    .bounds()
                    .size
                    .height,
            );
            assert!(
                (ws_h - upper_h * 0.35).abs() <= 2.0,
                "expected Workspaces clamped near 35% of {upper_h}px, got {ws_h}px"
            );
            assert!(
                (bm_h - upper_h * 0.65).abs() <= 2.0,
                "expected Bookmarks to occupy remaining ~65% of {upper_h}px, got {bm_h}px"
            );

            // Both remain independently scrollable.
            window.scroll(
                "sidebar-bookmarks-list",
                ScrollDelta::Lines(point(0.0, -60.0)),
                cx,
            );
            window.render_frame(cx);
            assert!(window.find(("bookmark-item", 19usize)).visible());
        });
    }

    #[gpui_kit::test]
    fn programmatic_scroll_follows_new_workspace_rename_and_added_bookmark_and_delete(
        cx: &mut TestAppContext,
    ) {
        let root = TempFixtureDir::new("sb_follow");
        let bm_dirs = create_child_dirs(root.path(), "bm", 20);
        let extra_dir = root.path().join("extra_bookmark");
        fs::create_dir(&extra_dir).expect("create extra_dir");

        let session = make_overflow_session(20, &bm_dirs, &extra_dir, true);
        let (app, _saved, _opened_files, mut vcx) =
            open_test_app_with_session(cx, session, vec![root.path().to_path_buf()]);

        // 1. Clicking + New scrolls the newly created rename row into view and accepts input.
        vcx.update(|window, cx| {
            window.click("new-workspace-btn", cx);
            window.render_frame(cx);
            let new_ws_id = app.read(cx).workspaces.active_workspace_id();
            let vp_bounds = window.find("sidebar-workspaces-viewport").bounds();
            let rename_bounds = window.find(("workspace-rename-row", new_ws_id.0)).bounds();
            assert!(
                rename_bounds.bottom() <= vp_bounds.bottom() + px(1.0)
                    && rename_bounds.top() >= vp_bounds.top() - px(1.0),
                "expected rename row {rename_bounds:?} visible within viewport {vp_bounds:?}"
            );
            window.input("Created", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces.active_workspace().name(), "Created");

            // 2. Adding a bookmark from the toolbar scrolls the Bookmarks list to the new item.
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);
            let bm_vp = window.find("sidebar-bookmarks-viewport").bounds();
            let last_bm_ix = app.read(cx).workspaces.bookmarks().len() - 1;
            let last_bm_bounds = window.find(("bookmark-item", last_bm_ix)).bounds();
            assert!(
                last_bm_bounds.bottom() <= bm_vp.bottom() + px(1.0)
                    && last_bm_bounds.top() >= bm_vp.top() - px(1.0),
                "expected new bookmark {last_bm_bounds:?} visible within viewport {bm_vp:?}"
            );

            // 3. Deleting the active workspace resets Bookmarks scroll offset to 0.
            let active_ws_id = app.read(cx).workspaces.active_workspace_id();
            window.click(("workspace-delete", active_ws_id.0), cx);
            window.render_frame(cx);
            let bm_offset = f32::from(app.read(cx).sidebar_scroll.bookmarks().offset().y);
            assert!(
                bm_offset.abs() <= 0.5,
                "expected Bookmarks scroll reset after workspace deletion, got {bm_offset}"
            );
        });
    }

    #[gpui_kit::test]
    fn overflowing_sidebar_renders_in_light_and_dark_themes(cx: &mut TestAppContext) {
        let root = TempFixtureDir::new("sb_themes");
        let bm_dirs = create_child_dirs(root.path(), "bm", 20);
        let _folder_dirs = create_child_dirs(root.path(), "dir", 20);

        let session = make_overflow_session(20, &bm_dirs, &bm_dirs[0], true);
        let (_app, _saved, _opened_files, mut vcx) =
            open_test_app_with_session(cx, session, vec![root.path().to_path_buf()]);

        vcx.update(|window, cx| {
            window.click(("folder-tree-toggle", 0usize), cx);
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("sidebar-workspaces-viewport").visible());
                assert!(window.find("sidebar-bookmarks-viewport").visible());
                assert!(window.find("sidebar-folders-viewport").visible());
                assert!(window.find("sidebar-drives-section").visible());
            }
        });
    }
}
