use super::{MIN_SIDEBAR_SECTION_HEIGHT, SECTION_HEADER_HEIGHT};
use crate::ui::dir_loader::{DirectoryReader, default_directory_reader};
use crate::ui::drive_watcher::{
    DRIVE_WATCH_DEBOUNCE_DELAY, DRIVE_WATCH_MAX_DEBOUNCE_WAIT, DriveWatchBackend,
    DriveWatcherFactory,
};
use crate::ui::test_helpers::{
    flush_async, open_test_app_with_drive_lister, open_test_app_with_drive_watcher,
    open_test_app_with_session, open_test_app_with_session_and_size, open_test_app_with_workspace,
    temp_fixture_dir, workspace_from_paths,
};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ScrollDelta, TestAppContext, point, px, size};
use kura_core::path::{display_name_for_path, paths_equal};
use kura_core::session::{DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData};
use kura_core::sidebar::{
    DEFAULT_BOOKMARKS_RATIO, DEFAULT_FOLDERS_RATIO, DEFAULT_WORKSPACES_RATIO, SidebarSection,
    SidebarSectionRatios, SidebarState, SidebarVisibility,
};
use std::fs;
use std::path::PathBuf;

#[gpui_kit::test]
fn bookmark_click_opens_new_tab_or_focuses_existing_without_overwriting_active_tab(
    cx: &mut TestAppContext,
) {
    let dir_a = temp_fixture_dir("bm_a");
    let dir_b = temp_fixture_dir("bm_b");
    fs::write(dir_b.path().join("hello.txt"), b"hi").expect("write hello.txt");

    let ws = workspace_from_paths(&[dir_b.path()], &[dir_a.path()]);
    let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

    // Clicking an unopened bookmark opens a new tab without overwriting Tab 1
    vcx.update(|window, cx| {
        assert!(window.find(("bookmark-item", 0usize)).visible());
        window.click(("bookmark-item", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(paths_equal(
            &app_ref.workspaces().tabs()[0].current_path,
            dir_a.path()
        ));
        assert!(paths_equal(
            &app_ref
                .workspaces()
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
    let tab_a_id = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[0].id);
    let tab_b_id = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[1].id);
    vcx.update(|window, cx| {
        window.click(("tab-item", tab_a_id.0), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a_id);

        window.click(("bookmark-item", 0usize), cx);
        window.render_frame(cx);

        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert_eq!(app_ref.workspaces().active_tab_id(), tab_b_id);
        assert!(paths_equal(
            &app_ref.workspaces().tabs()[0].current_path,
            dir_a.path()
        ));
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn bookmark_remove_updates_only_bookmarks_and_does_not_close_or_open_tabs(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("rm_a");
    let dir_b = temp_fixture_dir("rm_b");

    let ws = workspace_from_paths(&[dir_a.path(), dir_b.path()], &[dir_a.path()]);
    let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

    vcx.update(|window, cx| {
        // Remove bookmark 1 (dir_b, not currently open): must NOT bubble and open dir_b as a tab
        window.click(("bookmark-remove", 1usize), cx);
        window.render_frame(cx);

        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().bookmarks().len(), 1);
        assert!(paths_equal(
            &app_ref.workspaces().bookmarks()[0],
            dir_a.path()
        ));
        assert_eq!(app_ref.workspaces().tab_count(), 1);
        assert!(paths_equal(
            &app_ref
                .workspaces()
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
        assert_eq!(app_ref.workspaces().bookmarks(), &[] as &[PathBuf]);
        assert_eq!(app_ref.workspaces().tab_count(), 1);
        assert!(paths_equal(
            &app_ref
                .workspaces()
                .active_tab()
                .expect("active tab")
                .current_path,
            dir_a.path()
        ));
        assert!(window.find("bookmarks-empty").visible());
        assert!(window.try_find(("bookmark-item", 0usize)).is_none());
        assert_eq!(saved_sessions.borrow().len(), 2);
        assert_eq!(
            saved_sessions.borrow()[1].workspaces[0].bookmarks,
            Vec::<PathBuf>::new()
        );
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn sidebar_omits_tabs_section_and_keeps_four_sections(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("sb_four_a");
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
    let dir_a = temp_fixture_dir("dense_a");
    let dir_b = temp_fixture_dir("dense_b");
    let bookmark_name = kura_core::path::display_name_for_path(dir_b.path());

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
    let dir = temp_fixture_dir("header_bars");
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
        sidebar: SidebarState::new(
            SidebarVisibility::default().with_visible(SidebarSection::Folders, folders_visible),
        ),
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

#[gpui_kit::test]
fn sidebar_sections_use_default_proportional_split_and_clamp_overflow(cx: &mut TestAppContext) {
    let root = temp_fixture_dir("sb_balance");
    let bm_dirs = create_child_dirs(root.path(), "bm", 20);
    let _folder_dirs = create_child_dirs(root.path(), "dir", 25);

    // Default split allocates 22% / 28% / 50% regardless of whether content is short or overflowing.
    let full_session = make_overflow_session(20, &bm_dirs, &bm_dirs[0], true);
    let (_app, _saved, opened_files, mut vcx) =
        open_test_app_with_session(cx, full_session, vec![root.path().to_path_buf()]);
    vcx.update(|window, cx| {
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
            (ws_h - upper_h * DEFAULT_WORKSPACES_RATIO).abs() <= 2.0,
            "expected Workspaces near {:.0}% of {upper_h}px, got {ws_h}px",
            DEFAULT_WORKSPACES_RATIO * 100.0
        );
        assert!(
            (bm_h - upper_h * DEFAULT_BOOKMARKS_RATIO).abs() <= 2.0,
            "expected Bookmarks near {:.0}% of {upper_h}px, got {bm_h}px",
            DEFAULT_BOOKMARKS_RATIO * 100.0
        );
        assert!(
            (ft_h - upper_h * DEFAULT_FOLDERS_RATIO).abs() <= 2.0,
            "expected Folders near {:.0}% of {upper_h}px, got {ft_h}px",
            DEFAULT_FOLDERS_RATIO * 100.0
        );
        assert!(window.find("sidebar-folders-header").visible());
        assert!(window.find("sidebar-resize-workspaces-bookmarks").visible());
        assert!(window.find("sidebar-resize-bookmarks-folders").visible());
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn sidebar_sections_scroll_independently_and_keep_layout_stable(cx: &mut TestAppContext) {
    let root = temp_fixture_dir("sb_indep_scroll");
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
        let last_ws_id = app.read(cx).workspaces().workspaces()[19].id();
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
        assert_eq!(app.read(cx).workspaces().active_workspace_id(), last_ws_id);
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
            .workspaces()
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
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path
            .clone();
        assert!(
            paths_equal(&active_after_tree, &root.path().join("dir_24")),
            "expected clicking last folder row to navigate to dir_24, got {active_after_tree:?}"
        );
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn sidebar_remains_usable_in_short_window(cx: &mut TestAppContext) {
    let root = temp_fixture_dir("sb_short_win");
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
fn hiding_folders_reallocates_space_proportionally_between_workspaces_and_bookmarks(
    cx: &mut TestAppContext,
) {
    let root = temp_fixture_dir("sb_no_folders");
    let bm_dirs = create_child_dirs(root.path(), "bm", 20);

    let session = make_overflow_session(20, &bm_dirs, &bm_dirs[0], false);
    let (_app, _saved, _opened, mut vcx) =
        open_test_app_with_session(cx, session, vec![root.path().to_path_buf()]);
    vcx.update(|window, cx| {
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
        let panel_bottom = f32::from(window.find("sidebar-panel").bounds().bottom());
        let drives_bottom = f32::from(window.find("sidebar-drives-section").bounds().bottom());

        let visible_sum = DEFAULT_WORKSPACES_RATIO + DEFAULT_BOOKMARKS_RATIO;
        let expected_ws = upper_h * (DEFAULT_WORKSPACES_RATIO / visible_sum);
        let expected_bm = upper_h * (DEFAULT_BOOKMARKS_RATIO / visible_sum);
        assert!(
            (ws_h - expected_ws).abs() <= 2.0,
            "expected Workspaces near {expected_ws}px, got {ws_h}px"
        );
        assert!(
            (bm_h - expected_bm).abs() <= 2.0,
            "expected Bookmarks near {expected_bm}px, got {bm_h}px"
        );
        assert!(
            (drives_bottom - panel_bottom).abs() <= 1.5,
            "expected Drives bottom-anchored ({panel_bottom}px), got {drives_bottom}px"
        );
        assert!(window.find("sidebar-resize-workspaces-bookmarks").visible());
        assert!(
            window
                .try_find("sidebar-resize-bookmarks-folders")
                .is_none()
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
    let root = temp_fixture_dir("sb_follow");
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
        let new_ws_id = app.read(cx).workspaces().active_workspace_id();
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
        assert_eq!(
            app.read(cx).workspaces().active_workspace().name(),
            "Created"
        );

        // 2. Adding a bookmark from the toolbar scrolls the Bookmarks list to the new item.
        window.click("toolbar-bookmark", cx);
        window.render_frame(cx);
        let bm_vp = window.find("sidebar-bookmarks-viewport").bounds();
        let last_bm_ix = app.read(cx).workspaces().bookmarks().len() - 1;
        let last_bm_bounds = window.find(("bookmark-item", last_bm_ix)).bounds();
        assert!(
            last_bm_bounds.bottom() <= bm_vp.bottom() + px(1.0)
                && last_bm_bounds.top() >= bm_vp.top() - px(1.0),
            "expected new bookmark {last_bm_bounds:?} visible within viewport {bm_vp:?}"
        );

        // 3. Deleting the active workspace resets Bookmarks scroll offset to 0.
        let active_ws_id = app.read(cx).workspaces().active_workspace_id();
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
    let root = temp_fixture_dir("sb_themes");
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
            assert!(window.find("sidebar-resize-workspaces-bookmarks").visible());
            assert!(window.find("sidebar-resize-bookmarks-folders").visible());
            assert!(window.find("sidebar-drives-section").visible());
            assert!(window.find("refresh-drives-btn").visible());
        }
    });
}

#[gpui_kit::test]
fn drives_refresh_button_and_toolbar_refresh_sync_attached_and_detached_drives(
    cx: &mut TestAppContext,
) {
    let drive_a = temp_fixture_dir("drv_a");
    let drive_b = temp_fixture_dir("drv_b");
    let drive_c = temp_fixture_dir("drv_c");
    let a_sub = drive_a.path().join("projects");
    fs::create_dir(&a_sub).expect("create drive_a/projects");

    let live_drives = std::rc::Rc::new(std::cell::RefCell::new(vec![
        drive_a.path().to_path_buf(),
        drive_b.path().to_path_buf(),
    ]));
    let live_drives_for_lister = std::rc::Rc::clone(&live_drives);
    let read_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let read_calls_for_reader = std::sync::Arc::clone(&read_calls);
    let reader: DirectoryReader = std::sync::Arc::new(move |path, executor| {
        read_calls_for_reader.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(executor.spawn(async move { kura_core::fs::read_directory(&path) }))
    });

    let session = SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: display_name_for_path(drive_a.path()),
                current_path: drive_a.path().to_path_buf(),
            }],
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let (app, mut vcx) = open_test_app_with_drive_lister(
        cx,
        session,
        Box::new(move || live_drives_for_lister.borrow().clone()),
        reader,
    );

    // Expand `drive_a` in Folders so we can verify its expanded subtree survives drive refresh.
    vcx.update(|window, cx| {
        assert!(window.find(("drive-chip", 0usize)).visible());
        assert!(window.find(("drive-chip", 1usize)).visible());
        assert!(window.try_find(("drive-chip", 2usize)).is_none());
        assert!(window.find("refresh-drives-btn").visible());
        window.click(("folder-tree-toggle", 0usize), cx);
    });
    flush_async(&mut vcx);

    let reads_before_drives_btn = read_calls.load(std::sync::atomic::Ordering::SeqCst);

    // 1. Attach `drive_c` and detach `drive_b`, then click `Drives` header refresh button.
    *live_drives.borrow_mut() = vec![drive_a.path().to_path_buf(), drive_c.path().to_path_buf()];
    vcx.update(|window, cx| {
        window.click("refresh-drives-btn", cx);
        window.render_frame(cx);

        let app_ref = app.read(cx);
        assert_eq!(app_ref.drives.len(), 2);
        assert!(paths_equal(&app_ref.drives[0], drive_a.path()));
        assert!(paths_equal(&app_ref.drives[1], drive_c.path()));

        // `Folders` tree synced roots while keeping `drive_a` expanded with `projects`.
        let tree_paths: Vec<PathBuf> = app_ref
            .folder_tree
            .read(cx)
            .visible_nodes()
            .iter()
            .map(|n| n.path.clone())
            .collect();
        assert_eq!(tree_paths.len(), 3);
        assert!(paths_equal(&tree_paths[0], drive_a.path()));
        assert!(paths_equal(&tree_paths[1], &a_sub));
        assert!(paths_equal(&tree_paths[2], drive_c.path()));

        // Refreshing drives alone must not reload the active directory file list.
        assert_eq!(
            read_calls.load(std::sync::atomic::Ordering::SeqCst),
            reads_before_drives_btn
        );
    });

    // 2. Re-attach `drive_b` and click the toolbar Refresh button -> both drives and file list refresh.
    *live_drives.borrow_mut() = vec![
        drive_a.path().to_path_buf(),
        drive_b.path().to_path_buf(),
        drive_c.path().to_path_buf(),
    ];
    vcx.update(|window, cx| {
        window.click("toolbar-refresh", cx);
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find(("drive-chip", 2usize)).visible());
        assert_eq!(app.read(cx).drives.len(), 3);
        assert!(
            read_calls.load(std::sync::atomic::Ordering::SeqCst) > reads_before_drives_btn,
            "toolbar refresh should reload active directory"
        );
    });

    // 3. Minimize `Drives`, detach `drive_c`, then re-open `Drives` via icon rail -> auto-syncs.
    vcx.update(|window, cx| {
        window.click("sidebar-drives-minimize", cx);
        window.render_frame(cx);
        assert!(window.try_find("sidebar-drives-section").is_none());
    });
    *live_drives.borrow_mut() = vec![drive_a.path().to_path_buf(), drive_b.path().to_path_buf()];
    vcx.update(|window, cx| {
        window.click("rail-toggle-drives", cx);
        window.render_frame(cx);

        assert!(window.find("sidebar-drives-section").visible());
        assert!(window.find(("drive-chip", 1usize)).visible());
        assert!(window.try_find(("drive-chip", 2usize)).is_none());
        assert_eq!(app.read(cx).drives.len(), 2);
    });
}

struct FakeDriveWatchHandle {
    tx: std::sync::Arc<std::sync::Mutex<Option<async_channel::Sender<()>>>>,
    dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct FakeDriveWatchBackend {
    dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl DriveWatchBackend for FakeDriveWatchBackend {}

impl Drop for FakeDriveWatchBackend {
    fn drop(&mut self) {
        self.dropped
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl FakeDriveWatchHandle {
    fn new() -> (Self, DriveWatcherFactory) {
        let tx_slot = std::sync::Arc::new(std::sync::Mutex::new(None));
        let tx_slot_for_factory = std::sync::Arc::clone(&tx_slot);
        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let dropped_for_factory = std::sync::Arc::clone(&dropped);

        let factory: DriveWatcherFactory = Box::new(move |tx| {
            *tx_slot_for_factory.lock().expect("tx slot lock") = Some(tx);
            Ok(Box::new(FakeDriveWatchBackend {
                dropped: dropped_for_factory,
            }))
        });

        (
            Self {
                tx: tx_slot,
                dropped,
            },
            factory,
        )
    }

    fn trigger(&self) {
        if let Some(tx) = self.tx.lock().expect("tx slot lock").as_ref() {
            assert!(
                !matches!(
                    tx.try_send(()),
                    Err(async_channel::TrySendError::Closed(()))
                ),
                "drive watcher channel unexpectedly closed"
            );
        }
    }

    fn is_dropped(&self) -> bool {
        self.dropped.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[gpui_kit::test]
fn drive_watcher_auto_updates_drives_and_preserves_existing_folder_tree_state(
    cx: &mut TestAppContext,
) {
    let drive_a = temp_fixture_dir("dw_a");
    let drive_b = temp_fixture_dir("dw_b");
    let drive_c = temp_fixture_dir("dw_c");
    let a_sub = drive_a.path().join("workspace_files");
    fs::create_dir(&a_sub).expect("create drive_a/workspace_files");

    let live_drives = std::rc::Rc::new(std::cell::RefCell::new(vec![
        drive_a.path().to_path_buf(),
        drive_b.path().to_path_buf(),
    ]));
    let live_drives_for_lister = std::rc::Rc::clone(&live_drives);
    let read_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let read_calls_for_reader = std::sync::Arc::clone(&read_calls);
    let reader: DirectoryReader = std::sync::Arc::new(move |path, executor| {
        read_calls_for_reader.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(executor.spawn(async move { kura_core::fs::read_directory(&path) }))
    });

    let session = SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: display_name_for_path(drive_a.path()),
                current_path: drive_a.path().to_path_buf(),
            }],
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let (watcher, factory) = FakeDriveWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_drive_watcher(
        cx,
        session,
        Box::new(move || live_drives_for_lister.borrow().clone()),
        factory,
        reader,
    );

    // Expand `drive_a` in Folders before any drive change occurs.
    vcx.update(|window, cx| {
        assert!(window.find(("drive-chip", 0usize)).visible());
        assert!(window.find(("drive-chip", 1usize)).visible());
        assert!(window.try_find(("drive-chip", 2usize)).is_none());
        window.click(("folder-tree-toggle", 0usize), cx);
    });
    flush_async(&mut vcx);

    let reads_before = read_calls.load(std::sync::atomic::Ordering::SeqCst);

    // Attach `drive_c` and detach `drive_b`, then emit a drive-change notification.
    *live_drives.borrow_mut() = vec![drive_a.path().to_path_buf(), drive_c.path().to_path_buf()];
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor
        .advance_clock(DRIVE_WATCH_DEBOUNCE_DELAY);
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert!(window.find(("drive-chip", 0usize)).visible());
        assert!(window.find(("drive-chip", 1usize)).visible());
        assert!(window.try_find(("drive-chip", 2usize)).is_none());

        let app_ref = app.read(cx);
        assert_eq!(app_ref.drives.len(), 2);
        assert!(paths_equal(&app_ref.drives[0], drive_a.path()));
        assert!(paths_equal(&app_ref.drives[1], drive_c.path()));

        // Existing `drive_a` stays expanded with its loaded child `workspace_files`.
        let tree_paths: Vec<PathBuf> = app_ref
            .folder_tree
            .read(cx)
            .visible_nodes()
            .iter()
            .map(|n| n.path.clone())
            .collect();
        assert_eq!(tree_paths.len(), 3);
        assert!(paths_equal(&tree_paths[0], drive_a.path()));
        assert!(paths_equal(&tree_paths[1], &a_sub));
        assert!(paths_equal(&tree_paths[2], drive_c.path()));

        // Automatic drive sync must not trigger active-directory file list reloads.
        assert_eq!(
            read_calls.load(std::sync::atomic::Ordering::SeqCst),
            reads_before
        );
    });
}

#[gpui_kit::test]
fn drive_watcher_coalesces_bursts_and_caps_continuous_events_at_max_wait(cx: &mut TestAppContext) {
    let drive_a = temp_fixture_dir("dw_burst_a");
    let drive_b = temp_fixture_dir("dw_burst_b");

    let live_drives = std::rc::Rc::new(std::cell::RefCell::new(vec![drive_a.path().to_path_buf()]));
    let live_drives_for_lister = std::rc::Rc::clone(&live_drives);
    let list_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let list_calls_for_lister = std::sync::Arc::clone(&list_calls);

    let session = SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: display_name_for_path(drive_a.path()),
                current_path: drive_a.path().to_path_buf(),
            }],
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let (watcher, factory) = FakeDriveWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_drive_watcher(
        cx,
        session,
        Box::new(move || {
            list_calls_for_lister.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            live_drives_for_lister.borrow().clone()
        }),
        factory,
        default_directory_reader(),
    );

    let calls_after_init = list_calls.load(std::sync::atomic::Ordering::SeqCst);

    // 1. Burst of rapid events within the debounce window coalesces into a single refresh.
    *live_drives.borrow_mut() = vec![drive_a.path().to_path_buf(), drive_b.path().to_path_buf()];
    watcher.trigger();
    watcher.trigger();
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor
        .advance_clock(std::time::Duration::from_millis(80));
    flush_async(&mut vcx);
    assert_eq!(
        list_calls.load(std::sync::atomic::Ordering::SeqCst),
        calls_after_init,
        "burst should still be debouncing before delay elapses"
    );

    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor
        .advance_clock(DRIVE_WATCH_DEBOUNCE_DELAY);
    flush_async(&mut vcx);
    assert_eq!(
        list_calls.load(std::sync::atomic::Ordering::SeqCst),
        calls_after_init + 1,
        "burst should coalesce into a single drive_lister refresh"
    );
    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).drives.len(), 2);
    });

    // 2. Continuous events spaced shorter than the debounce delay still fire at max wait.
    let calls_before_stream = list_calls.load(std::sync::atomic::Ordering::SeqCst);
    *live_drives.borrow_mut() = vec![drive_a.path().to_path_buf()];
    let step = std::time::Duration::from_millis(100);
    let mut elapsed = std::time::Duration::ZERO;
    while elapsed < DRIVE_WATCH_MAX_DEBOUNCE_WAIT {
        watcher.trigger();
        flush_async(&mut vcx);
        vcx.background_executor.advance_clock(step);
        flush_async(&mut vcx);
        elapsed += step;
    }

    assert!(
        list_calls.load(std::sync::atomic::Ordering::SeqCst) > calls_before_stream,
        "continuous bursts should still flush once max-wait elapses"
    );
    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).drives.len(), 1);
    });
}

#[gpui_kit::test]
fn drive_watcher_drops_backend_when_window_closes(cx: &mut TestAppContext) {
    let drive_a = temp_fixture_dir("dw_drop_a");
    let session = SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: display_name_for_path(drive_a.path()),
                current_path: drive_a.path().to_path_buf(),
            }],
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let (watcher, factory) = FakeDriveWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_drive_watcher(
        cx,
        session,
        Box::new({
            let path = drive_a.path().to_path_buf();
            move || vec![path.clone()]
        }),
        factory,
        default_directory_reader(),
    );
    assert!(!watcher.is_dropped());

    vcx.update(|window, _cx| {
        window.remove_window();
    });
    drop(app);
    drop(vcx);
    cx.update(|_cx| {});
    cx.run_until_parked();
    assert!(
        watcher.is_dropped(),
        "DriveWatchBackend should be dropped when the Kura window closes"
    );
}

#[gpui_kit::test]
fn drive_watcher_init_failure_falls_back_gracefully_to_manual_refresh(cx: &mut TestAppContext) {
    let drive_a = temp_fixture_dir("dw_fail_a");
    let drive_b = temp_fixture_dir("dw_fail_b");
    let live_drives = std::rc::Rc::new(std::cell::RefCell::new(vec![drive_a.path().to_path_buf()]));
    let live_drives_for_lister = std::rc::Rc::clone(&live_drives);

    let session = SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: display_name_for_path(drive_a.path()),
                current_path: drive_a.path().to_path_buf(),
            }],
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let failing_factory: DriveWatcherFactory =
        Box::new(|_tx| Err("simulated Win32 watcher error".to_string()));
    let (app, mut vcx) = open_test_app_with_drive_watcher(
        cx,
        session,
        Box::new(move || live_drives_for_lister.borrow().clone()),
        failing_factory,
        default_directory_reader(),
    );

    *live_drives.borrow_mut() = vec![drive_a.path().to_path_buf(), drive_b.path().to_path_buf()];
    vcx.update(|window, cx| {
        window.click("refresh-drives-btn", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).drives.len(), 2);
        assert!(window.find(("drive-chip", 1usize)).visible());
    });
}

#[gpui_kit::test]
fn dragging_sidebar_section_handles_resizes_clamps_persists_and_resets_on_double_click(
    cx: &mut TestAppContext,
) {
    let root = temp_fixture_dir("sb_drag_resize");
    let bm_dirs = create_child_dirs(root.path(), "bm", 6);
    let session = make_overflow_session(4, &bm_dirs, &bm_dirs[0], true);
    let (app, saved_sessions, opened_files, mut vcx) =
        open_test_app_with_session(cx, session, vec![root.path().to_path_buf()]);

    // 1. Drag Workspaces | Bookmarks downward by 60px -> Workspaces grows, Bookmarks shrinks,
    //    Folders stays unchanged, and session is persisted once on mouse up.
    vcx.update(|window, cx| {
        let ws_before = f32::from(
            window
                .find("sidebar-workspaces-section")
                .bounds()
                .size
                .height,
        );
        let bm_before = f32::from(
            window
                .find("sidebar-bookmarks-section")
                .bounds()
                .size
                .height,
        );
        let ft_before = f32::from(window.find("sidebar-folders-section").bounds().size.height);

        let handle_center = window
            .find("sidebar-resize-workspaces-bookmarks")
            .bounds()
            .center();
        window.drag(
            handle_center,
            point(handle_center.x, handle_center.y + px(60.0)),
            cx,
        );
        window.render_frame(cx);

        let ws_after = f32::from(
            window
                .find("sidebar-workspaces-section")
                .bounds()
                .size
                .height,
        );
        let bm_after = f32::from(
            window
                .find("sidebar-bookmarks-section")
                .bounds()
                .size
                .height,
        );
        let ft_after = f32::from(window.find("sidebar-folders-section").bounds().size.height);

        assert!(
            ((ws_after - ws_before) - 60.0).abs() <= 4.0,
            "expected Workspaces to grow by ~60px (before={ws_before}, after={ws_after})"
        );
        assert!(
            ((bm_before - bm_after) - 60.0).abs() <= 4.0,
            "expected Bookmarks to shrink by ~60px (before={bm_before}, after={bm_after})"
        );
        assert!(
            (ft_after - ft_before).abs() <= 2.0,
            "expected Folders unchanged (before={ft_before}, after={ft_after})"
        );
        assert_eq!(
            saved_sessions.borrow().len(),
            1,
            "expected exactly one session persist on drag completion"
        );
        assert!(opened_files.borrow().is_empty());
    });

    // 2. Extreme downward drag on Bookmarks | Folders clamps Folders at MIN_SIDEBAR_SECTION_HEIGHT.
    vcx.update(|window, cx| {
        let handle_center = window
            .find("sidebar-resize-bookmarks-folders")
            .bounds()
            .center();
        window.drag(
            handle_center,
            point(handle_center.x, handle_center.y + px(600.0)),
            cx,
        );
        window.render_frame(cx);

        let ft_clamped = f32::from(window.find("sidebar-folders-section").bounds().size.height);
        assert!(
            ft_clamped >= MIN_SIDEBAR_SECTION_HEIGHT - 1.0,
            "expected Folders clamped >= {MIN_SIDEBAR_SECTION_HEIGHT}px, got {ft_clamped}px"
        );
        assert!(window.find("sidebar-folders-header").visible());
        assert_eq!(saved_sessions.borrow().len(), 2);
    });

    // 3. Restart restores the persisted section ratios accurately.
    let saved_after_drag = saved_sessions
        .borrow()
        .last()
        .expect("saved session after drag")
        .clone();
    assert_ne!(
        saved_after_drag.sidebar.section_ratios(),
        SidebarSectionRatios::default()
    );
    let expected_ratios = saved_after_drag.sidebar.section_ratios();

    let (app_restarted, _saved_restarted, _opened_restarted, mut vcx_restarted) =
        open_test_app_with_session(cx, saved_after_drag, vec![root.path().to_path_buf()]);
    vcx_restarted.update(|window, cx| {
        assert_eq!(
            app_restarted.read(cx).sidebar.section_ratios(),
            expected_ratios
        );
        let upper_h = f32::from(window.find("sidebar-upper-body").bounds().size.height);
        let ws_h = f32::from(
            window
                .find("sidebar-workspaces-section")
                .bounds()
                .size
                .height,
        );
        let expected_ws_h = upper_h * expected_ratios.workspaces;
        assert!(
            (ws_h - expected_ws_h).abs() <= 2.5,
            "expected restored Workspaces height ~{expected_ws_h}px, got {ws_h}px"
        );
    });

    // 4. Double-clicking a resize handle resets ratios back to default and persists.
    vcx.update(|window, cx| {
        window.double_click("sidebar-resize-workspaces-bookmarks", cx);
        window.render_frame(cx);
        assert_eq!(
            app.read(cx).sidebar.section_ratios(),
            SidebarSectionRatios::default()
        );
        assert_eq!(saved_sessions.borrow().len(), 3);
    });
}

#[gpui_kit::test]
fn resizing_with_minimized_section_preserves_hidden_ratio_and_hides_unused_handles(
    cx: &mut TestAppContext,
) {
    let root = temp_fixture_dir("sb_drag_hidden");
    let bm_dirs = create_child_dirs(root.path(), "bm", 4);
    let session = make_overflow_session(3, &bm_dirs, &bm_dirs[0], true);
    let (app, saved_sessions, opened_files, mut vcx) =
        open_test_app_with_session(cx, session, vec![root.path().to_path_buf()]);

    vcx.update(|window, cx| {
        // Minimize Bookmarks -> handle appears directly between Workspaces and Folders.
        window.click("sidebar-bookmarks-minimize", cx);
        window.render_frame(cx);

        assert!(window.try_find("sidebar-resize-workspaces-bookmarks").is_none());
        assert!(window.try_find("sidebar-resize-bookmarks-folders").is_none());
        assert!(window.find("sidebar-resize-workspaces-folders").visible());

        let bm_ratio_before = app.read(cx).sidebar.section_ratios().bookmarks;
        let ws_before = f32::from(
            window
                .find("sidebar-workspaces-section")
                .bounds()
                .size
                .height,
        );
        let handle_center = window
            .find("sidebar-resize-workspaces-folders")
            .bounds()
            .center();
        window.drag(
            handle_center,
            point(handle_center.x, handle_center.y + px(80.0)),
            cx,
        );
        window.render_frame(cx);

        let ws_after = f32::from(
            window
                .find("sidebar-workspaces-section")
                .bounds()
                .size
                .height,
        );
        assert!(
            ((ws_after - ws_before) - 80.0).abs() <= 4.0,
            "expected Workspaces to grow by ~80px while Bookmarks is hidden (before={ws_before}, after={ws_after})"
        );
        assert!(
            (app.read(cx).sidebar.section_ratios().bookmarks - bm_ratio_before).abs() < 1e-4,
            "expected hidden Bookmarks ratio to remain untouched"
        );

        // Re-expand Bookmarks -> both standard handles return and Bookmarks restores its share.
        window.click("rail-toggle-bookmarks", cx);
        window.render_frame(cx);
        assert!(window.find("sidebar-resize-workspaces-bookmarks").visible());
        assert!(window.find("sidebar-resize-bookmarks-folders").visible());
        assert!(window.try_find("sidebar-resize-workspaces-folders").is_none());

        let upper_h = f32::from(window.find("sidebar-upper-body").bounds().size.height);
        let bm_h = f32::from(
            window
                .find("sidebar-bookmarks-section")
                .bounds()
                .size
                .height,
        );
        let expected_bm_h = upper_h * bm_ratio_before;
        assert!(
            (bm_h - expected_bm_h).abs() <= 2.5,
            "expected restored Bookmarks height ~{expected_bm_h}px, got {bm_h}px"
        );

        // Minimize Workspaces and Bookmarks leaving only Folders -> zero resize handles shown.
        window.click("sidebar-workspaces-minimize", cx);
        window.render_frame(cx);
        window.click("sidebar-bookmarks-minimize", cx);
        window.render_frame(cx);
        assert!(window.try_find("sidebar-resize-workspaces-bookmarks").is_none());
        assert!(window.try_find("sidebar-resize-bookmarks-folders").is_none());
        assert!(window.try_find("sidebar-resize-workspaces-folders").is_none());

        let ft_h = f32::from(window.find("sidebar-folders-section").bounds().size.height);
        assert!(
            (ft_h - upper_h).abs() <= 2.0,
            "expected lone Folders section to fill upper body ({upper_h}px), got {ft_h}px"
        );

        assert!(!saved_sessions.borrow().is_empty());
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn extreme_short_window_clamps_section_min_height_without_clipping_folders(
    cx: &mut TestAppContext,
) {
    let root = temp_fixture_dir("sb_tiny_win");
    let bm_dirs = create_child_dirs(root.path(), "bm", 4);
    let session = make_overflow_session(3, &bm_dirs, &bm_dirs[0], true);
    let (_app, _saved, _opened, mut vcx) = open_test_app_with_session_and_size(
        cx,
        session,
        vec![root.path().to_path_buf()],
        size(px(1180.0), px(240.0)),
    );

    vcx.update(|window, cx| {
        // Trigger a second frame so `effective_min_section_height` uses the measured tiny height.
        window.render_frame(cx);
        let upper_bounds = window.find("sidebar-upper-body").bounds();
        let ft_bounds = window.find("sidebar-folders-section").bounds();
        assert!(
            f32::from(upper_bounds.size.height) < MIN_SIDEBAR_SECTION_HEIGHT * 3.0,
            "test fixture should have upper body shorter than 3 * min height"
        );
        assert!(window.find("sidebar-workspaces-header").visible());
        assert!(window.find("sidebar-bookmarks-header").visible());
        assert!(window.find("sidebar-folders-header").visible());
        assert!(
            f32::from(ft_bounds.bottom()) <= f32::from(upper_bounds.bottom()) + 1.5,
            "expected Folders bottom ({}) not clipped past upper body bottom ({})",
            f32::from(ft_bounds.bottom()),
            f32::from(upper_bounds.bottom())
        );
    });
}
