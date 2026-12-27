use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{rail_action_button, rail_icon_button, surface_colors};
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, IntoElement, TestSupportExt as _, div, px};
use kura_core::sidebar::SidebarSection;

pub(super) const ICON_RAIL_WIDTH: f32 = 40.0;

impl KuraApp {
    pub(super) fn render_icon_rail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let any_visible = self.sidebar.is_any_visible();
        let section_buttons: Vec<AnyElement> = SidebarSection::ALL
            .into_iter()
            .map(|section| self.render_rail_section_button(section, cx))
            .collect();

        let toggle_all_label = if any_visible {
            "Minimize all sidebar sections"
        } else {
            "Restore sidebar sections"
        };

        let theme = cx.theme();
        let rail_bg = surface_colors(cx).icon_rail;
        let rail_border = theme.sidebar_border;

        div()
            .id("icon-rail")
            .test_support()
            .flex_shrink_0()
            .w(px(ICON_RAIL_WIDTH))
            .h_full()
            .py_2()
            .bg(rail_bg)
            .border_r_1()
            .border_color(rail_border)
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1p5()
                    .children(section_buttons),
            )
            .child(
                rail_action_button("rail-toggle-all", cx)
                    .aria_label(toggle_all_label)
                    .test_support()
                    .on_click(cx.listener(|this, _ev, window, cx| {
                        this.toggle_all_sidebar_sections(window, cx);
                    }))
                    .child(ui_icon(collapse_all_icon(any_visible), Size::Medium)),
            )
    }

    fn render_rail_section_button(
        &self,
        section: SidebarSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let visible = self.sidebar.is_visible(section);
        rail_icon_button(section_rail_id(section), visible, cx)
            .aria_label(section_rail_aria_label(section, visible))
            .test_support()
            .on_click(cx.listener(move |this, _ev, window, cx| {
                this.toggle_sidebar_section(section, window, cx);
            }))
            .child(ui_icon(section_rail_icon(section), Size::Medium))
            .into_any_element()
    }
}

fn section_rail_icon(section: SidebarSection) -> IconName {
    match section {
        SidebarSection::Workspaces => IconName::SquareStack,
        SidebarSection::Bookmarks => IconName::Star,
        SidebarSection::Folders => IconName::FolderTree,
        SidebarSection::Drives => IconName::HardDrive,
    }
}

fn collapse_all_icon(any_visible: bool) -> IconName {
    if any_visible {
        IconName::PanelLeftClose
    } else {
        IconName::PanelLeftOpen
    }
}

fn section_rail_id(section: SidebarSection) -> &'static str {
    match section {
        SidebarSection::Workspaces => "rail-toggle-workspaces",
        SidebarSection::Bookmarks => "rail-toggle-bookmarks",
        SidebarSection::Folders => "rail-toggle-folders",
        SidebarSection::Drives => "rail-toggle-drives",
    }
}

fn section_rail_aria_label(section: SidebarSection, visible: bool) -> &'static str {
    match (section, visible) {
        (SidebarSection::Workspaces, true) => "Hide Workspaces",
        (SidebarSection::Workspaces, false) => "Show Workspaces",
        (SidebarSection::Bookmarks, true) => "Hide Bookmarks",
        (SidebarSection::Bookmarks, false) => "Show Bookmarks",
        (SidebarSection::Folders, true) => "Hide Folders",
        (SidebarSection::Folders, false) => "Show Folders",
        (SidebarSection::Drives, true) => "Hide Drives",
        (SidebarSection::Drives, false) => "Show Drives",
    }
}

#[cfg(test)]
mod tests {
    use super::ICON_RAIL_WIDTH;
    use crate::ui::test_helpers::{open_test_app_with_session, temp_fixture_dir};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use kura_core::path::display_name_for_path;
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::{SidebarSection, SidebarState};
    use std::path::{Path, PathBuf};

    const SIDEBAR_PANEL_WIDTH: f32 = 255.0;

    fn sample_session(dir: &Path) -> SessionData {
        SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: vec![dir.to_path_buf()],
                tabs: vec![PersistedTab {
                    title: display_name_for_path(dir),
                    current_path: dir.to_path_buf(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        }
    }

    fn sample_drives() -> Vec<PathBuf> {
        vec![PathBuf::from("drives/c"), PathBuf::from("drives/d")]
    }

    #[gpui_kit::test]
    fn sections_minimize_and_reexpand_independently_via_header_and_icon_rail(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("rail_indep");
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, sample_session(dir.path()), sample_drives());

        vcx.update(|window, cx| {
            assert!(window.find("icon-rail").visible());
            assert!(window.find("sidebar-panel").visible());
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.find("sidebar-bookmarks-heading").visible());
            assert!(window.find("sidebar-folders-heading").visible());
            assert!(window.find("sidebar-drives-heading").visible());
            assert!(window.try_find("rail-toggle-tabs").is_none());
            assert!(window.try_find("sidebar-tabs-heading").is_none());
            assert!(window.find_by_label("Hide Workspaces").visible());
            assert!(window.find_by_label("Hide Bookmarks").visible());
            assert!(window.find_by_label("Hide Folders").visible());

            // Minimize Workspaces via section header `−`
            window.click("sidebar-workspaces-minimize", cx);
            window.render_frame(cx);
            assert!(!app.read(cx).sidebar.is_visible(SidebarSection::Workspaces));
            assert!(window.try_find("sidebar-workspaces-heading").is_none());
            assert!(window.find_by_label("Show Workspaces").visible());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(
                !saved_sessions.borrow()[0]
                    .sidebar
                    .is_visible(SidebarSection::Workspaces)
            );

            // Re-expand Workspaces via icon rail
            window.click("rail-toggle-workspaces", cx);
            window.render_frame(cx);
            assert!(app.read(cx).sidebar.is_visible(SidebarSection::Workspaces));
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.find_by_label("Hide Workspaces").visible());
            assert_eq!(saved_sessions.borrow().len(), 2);

            // Minimize Bookmarks via section header `−`
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);

            assert!(!app.read(cx).sidebar.is_visible(SidebarSection::Bookmarks));
            assert!(window.try_find("sidebar-bookmarks-heading").is_none());
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.find("sidebar-drives-heading").visible());
            assert!(window.find_by_label("Show Bookmarks").visible());
            assert_eq!(saved_sessions.borrow().len(), 3);
            assert!(
                !saved_sessions.borrow()[2]
                    .sidebar
                    .is_visible(SidebarSection::Bookmarks)
            );

            // Re-expand Bookmarks via icon rail
            window.click("rail-toggle-bookmarks", cx);
            window.render_frame(cx);

            assert!(app.read(cx).sidebar.is_visible(SidebarSection::Bookmarks));
            assert!(window.find("sidebar-bookmarks-heading").visible());
            assert!(window.find_by_label("Hide Bookmarks").visible());
            assert_eq!(saved_sessions.borrow().len(), 4);

            // Minimize Folders via header `−` then re-expand via icon rail
            window.click("sidebar-folders-minimize", cx);
            window.render_frame(cx);
            assert!(!app.read(cx).sidebar.is_visible(SidebarSection::Folders));
            assert!(window.try_find("sidebar-folders-heading").is_none());
            assert!(window.find_by_label("Show Folders").visible());

            window.click("rail-toggle-folders", cx);
            window.render_frame(cx);
            assert!(app.read(cx).sidebar.is_visible(SidebarSection::Folders));
            assert!(window.find("sidebar-folders-heading").visible());
            assert!(window.find_by_label("Hide Folders").visible());

            // Minimize Drives via header `−` then re-expand via icon rail
            window.click("sidebar-drives-minimize", cx);
            window.render_frame(cx);
            assert!(window.try_find("sidebar-drives-heading").is_none());

            window.click("rail-toggle-drives", cx);
            window.render_frame(cx);
            assert!(window.find("sidebar-drives-heading").visible());

            assert_eq!(saved_sessions.borrow().len(), 8);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn minimizing_all_hides_sidebar_panel_and_expands_main_area_to_remaining_width(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("rail_full_width");
        let (_app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, sample_session(dir.path()), sample_drives());

        vcx.update(|window, cx| {
            let rail_w = f32::from(window.find("icon-rail").bounds().size.width);
            let sidebar_w = f32::from(window.find("sidebar-panel").bounds().size.width);
            let main_w_expanded = f32::from(window.find("main-content").bounds().size.width);

            assert!(
                (rail_w - ICON_RAIL_WIDTH).abs() <= 1.0,
                "expected icon rail width ~{ICON_RAIL_WIDTH}px, got {rail_w}px"
            );
            assert!(
                (sidebar_w - SIDEBAR_PANEL_WIDTH).abs() <= 1.0,
                "expected sidebar width ~{SIDEBAR_PANEL_WIDTH}px, got {sidebar_w}px"
            );

            // Collapse all via rail bottom button -> sidebar disappears and main content + tab-bar gain full width
            window.click("rail-toggle-all", cx);
            window.render_frame(cx);

            assert!(window.find("icon-rail").visible());
            assert!(window.try_find("sidebar-panel").is_none());
            assert!(window.find("tab-bar").visible());
            assert!(window.find_by_label("Restore sidebar sections").visible());

            let main_w_collapsed = f32::from(window.find("main-content").bounds().size.width);
            let gained = main_w_collapsed - main_w_expanded;
            assert!(
                (gained - SIDEBAR_PANEL_WIDTH).abs() <= 1.0,
                "expected main area to grow by ~{SIDEBAR_PANEL_WIDTH}px, got {gained}px"
            );

            // Re-expanding a single section from all-minimized restores sidebar panel with only that section
            window.click("rail-toggle-bookmarks", cx);
            window.render_frame(cx);

            assert!(window.find("sidebar-panel").visible());
            assert!(window.try_find("sidebar-workspaces-heading").is_none());
            assert!(window.find("sidebar-bookmarks-heading").visible());
            assert!(window.try_find("sidebar-folders-heading").is_none());
            assert!(window.try_find("sidebar-drives-heading").is_none());
            let main_w_after_single = f32::from(window.find("main-content").bounds().size.width);
            assert!(
                (main_w_after_single - main_w_expanded).abs() <= 1.0,
                "expected main width to return to ~{main_w_expanded}px, got {main_w_after_single}px"
            );

            // Minimizing the final remaining section individually also hides sidebar-panel
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);

            assert!(window.try_find("sidebar-panel").is_none());
            assert!(window.find("tab-bar").visible());
            let main_w_after_manual_all =
                f32::from(window.find("main-content").bounds().size.width);
            assert!(
                (main_w_after_manual_all - main_w_collapsed).abs() <= 1.0,
                "expected main width ~{main_w_collapsed}px after minimizing last section, got {main_w_after_manual_all}px"
            );
            assert_eq!(saved_sessions.borrow().len(), 3);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn collapse_all_restores_previous_subset_and_manual_all_minimize_restores_all(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("rail_restore");
        let (_app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, sample_session(dir.path()), sample_drives());

        vcx.update(|window, cx| {
            // Hide Drives so active subset is (Workspaces, Bookmarks, Folders)
            window.click("sidebar-drives-minimize", cx);
            window.render_frame(cx);
            assert!(window.try_find("sidebar-drives-heading").is_none());

            // Collapse all -> sidebar panel disappears
            window.click("rail-toggle-all", cx);
            window.render_frame(cx);
            assert!(window.try_find("sidebar-panel").is_none());

            // Restore all -> Workspaces, Bookmarks, and Folders return, Drives stays hidden
            window.click("rail-toggle-all", cx);
            window.render_frame(cx);
            assert!(window.find("sidebar-panel").visible());
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.find("sidebar-bookmarks-heading").visible());
            assert!(window.find("sidebar-folders-heading").visible());
            assert!(window.try_find("sidebar-drives-heading").is_none());

            // Manually minimize remaining sections one by one -> restore button expands all 4
            window.click("sidebar-workspaces-minimize", cx);
            window.render_frame(cx);
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);
            window.click("sidebar-folders-minimize", cx);
            window.render_frame(cx);
            assert!(window.try_find("sidebar-panel").is_none());

            window.click("rail-toggle-all", cx);
            window.render_frame(cx);
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.find("sidebar-bookmarks-heading").visible());
            assert!(window.find("sidebar-folders-heading").visible());
            assert!(window.find("sidebar-drives-heading").visible());
            assert_eq!(saved_sessions.borrow().len(), 7);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn drives_stays_bottom_anchored_when_upper_sections_are_hidden(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("rail_drives_bottom");
        let (_app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, sample_session(dir.path()), sample_drives());

        vcx.update(|window, cx| {
            // Workspaces + Bookmarks + Drives visible
            assert!(window.find("sidebar-bookmarks-section").visible());
            assert!(window.find("sidebar-drives-section").visible());

            let panel_bottom = f32::from(window.find("sidebar-panel").bounds().bottom());
            let bookmarks_bottom =
                f32::from(window.find("sidebar-bookmarks-section").bounds().bottom());
            let drives_bounds = window.find("sidebar-drives-section").bounds();
            let drives_top = f32::from(drives_bounds.top());
            let drives_bottom = f32::from(drives_bounds.bottom());

            assert!(
                (drives_bottom - panel_bottom).abs() <= 1.0,
                "expected Drives footer pinned to sidebar bottom ({panel_bottom}px), got {drives_bottom}px"
            );
            assert!(
                drives_top > bookmarks_bottom + 100.0,
                "expected Drives to stay at bottom below spacer rather than floating up under Bookmarks (bookmarks_bottom={bookmarks_bottom}px, drives_top={drives_top}px)"
            );

            // Hide Workspaces, Bookmarks, and Folders (only Drives visible) -> Drives must STILL stay pinned to bottom
            window.click("sidebar-workspaces-minimize", cx);
            window.render_frame(cx);
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);
            window.click("sidebar-folders-minimize", cx);
            window.render_frame(cx);

            assert!(window.try_find("sidebar-workspaces-section").is_none());
            assert!(window.try_find("sidebar-bookmarks-section").is_none());
            assert!(window.try_find("sidebar-folders-section").is_none());
            assert!(window.find("sidebar-drives-section").visible());

            let drives_only_bounds = window.find("sidebar-drives-section").bounds();
            let drives_only_bottom = f32::from(drives_only_bounds.bottom());
            let drives_only_top = f32::from(drives_only_bounds.top());
            assert!(
                (drives_only_bottom - panel_bottom).abs() <= 1.0,
                "expected Drives-only footer pinned to sidebar bottom ({panel_bottom}px), got {drives_only_bottom}px"
            );
            assert!(
                drives_only_top > 400.0,
                "expected Drives-only footer near bottom of 760px window, got top={drives_only_top}px"
            );
            assert_eq!(saved_sessions.borrow().len(), 3);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn sidebar_visibility_and_collapse_all_snapshot_restore_across_restart(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("rail_restart");
        let (_app1, saved_sessions_1, opened_files_1, mut vcx1) =
            open_test_app_with_session(cx, sample_session(dir.path()), sample_drives());

        // Session 1: hide Bookmarks, Folders, and Drives, leaving only Workspaces
        vcx1.update(|window, cx| {
            window.click("sidebar-bookmarks-minimize", cx);
            window.render_frame(cx);
            window.click("sidebar-folders-minimize", cx);
            window.render_frame(cx);
            window.click("sidebar-drives-minimize", cx);
            window.render_frame(cx);
        });
        assert!(opened_files_1.borrow().is_empty());
        let saved_partial = saved_sessions_1
            .borrow()
            .last()
            .expect("partial session saved")
            .clone();

        // Also capture an all-minimized session (with snapshot of Workspaces-only)
        vcx1.update(|window, cx| {
            window.click("rail-toggle-all", cx);
            window.render_frame(cx);
        });
        let saved_collapsed = saved_sessions_1
            .borrow()
            .last()
            .expect("collapsed session saved")
            .clone();

        // Restart 1: partial state restores Workspaces only
        let (_app2, saved_sessions_2, opened_files_2, mut vcx2) =
            open_test_app_with_session(cx, saved_partial, sample_drives());
        vcx2.update(|window, _cx| {
            assert!(window.find("sidebar-panel").visible());
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.try_find("sidebar-bookmarks-heading").is_none());
            assert!(window.try_find("sidebar-folders-heading").is_none());
            assert!(window.try_find("sidebar-drives-heading").is_none());
            assert!(saved_sessions_2.borrow().is_empty());
            assert!(opened_files_2.borrow().is_empty());
        });

        // Restart 2: all-minimized state restores hidden sidebar and expands Workspaces-only on restore click
        let (_app3, saved_sessions_3, opened_files_3, mut vcx3) =
            open_test_app_with_session(cx, saved_collapsed, sample_drives());
        vcx3.update(|window, cx| {
            assert!(window.find("icon-rail").visible());
            assert!(window.try_find("sidebar-panel").is_none());
            let main_w = f32::from(window.find("main-content").bounds().size.width);
            assert!(
                (main_w - (1180.0 - ICON_RAIL_WIDTH)).abs() <= 1.0,
                "expected full remaining width on collapsed restart, got {main_w}px"
            );

            window.click("rail-toggle-all", cx);
            window.render_frame(cx);

            assert!(window.find("sidebar-panel").visible());
            assert!(window.find("sidebar-workspaces-heading").visible());
            assert!(window.try_find("sidebar-bookmarks-heading").is_none());
            assert!(window.try_find("sidebar-folders-heading").is_none());
            assert!(window.try_find("sidebar-drives-heading").is_none());
            assert_eq!(saved_sessions_3.borrow().len(), 1);
            assert!(opened_files_3.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn renders_panes_in_light_and_dark_themes_including_collapsed_sidebar(cx: &mut TestAppContext) {
        use gpui_kit::component::{Theme, ThemeMode};

        let dir = temp_fixture_dir("rail_theme_modes");
        let (_app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, sample_session(dir.path()), sample_drives());

        vcx.update(|window, cx| {
            // Light mode
            Theme::change(ThemeMode::Light, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("icon-rail").visible());
            assert!(window.find("sidebar-panel").visible());
            assert!(window.find("main-content").visible());

            // Dark mode with sidebar expanded
            Theme::change(ThemeMode::Dark, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("icon-rail").visible());
            assert!(window.find("sidebar-panel").visible());
            assert!(window.find("main-content").visible());

            // Dark mode with sidebar collapsed (icon rail adjacent to file list)
            window.click("rail-toggle-all", cx);
            window.render_frame(cx);
            assert!(window.find("icon-rail").visible());
            assert!(window.try_find("sidebar-panel").is_none());
            assert!(window.find("main-content").visible());

            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
