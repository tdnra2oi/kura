use super::{
    COL_MODIFIED_WIDTH, COL_NAME_WIDTH, COL_SIZE_WIDTH, COL_TYPE_WIDTH, FileColumn,
    FileTableDelegate, TabFileViewState, TabViewStateStore,
};
use crate::ui::app::KuraApp;
use crate::ui::dir_loader::test_utils::ManualGate;
use crate::ui::file_icons::IconBatchResolver;
use crate::ui::test_helpers::{
    flush_async, open_test_app, open_test_app_with_icon_resolver, open_test_app_with_options,
    open_test_app_with_session, open_test_app_with_session_and_size, temp_fixture_dir,
};
use gpui_kit::component::table::TableDelegate as _;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    App, Entity, InputEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, TestAppContext, Window, px, size,
};
use kura_core::file_icon::{IconCacheKey, IconRequest, ShellIconBitmap};
use kura_core::model::{FileEntry, TabId};
use kura_core::path::{display_name_for_path, paths_equal};
use kura_core::session::{PersistedTab, PersistedWorkspace, SessionData};
use kura_core::sidebar::SidebarState;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[test]
fn default_columns_have_expected_order_and_widths() {
    let cols = FileColumn::default_columns();
    let keys: Vec<&str> = cols.iter().map(|c| c.key()).collect();
    let labels: Vec<&str> = cols.iter().map(|c| c.label()).collect();
    let widths: Vec<f32> = cols.iter().map(|c| f32::from(c.width())).collect();

    assert_eq!(keys, vec!["type", "name", "modified", "size"]);
    assert_eq!(labels, vec!["Type", "Name", "Modified", "Size"]);
    assert_eq!(
        widths,
        vec![
            COL_TYPE_WIDTH,
            COL_NAME_WIDTH,
            COL_MODIFIED_WIDTH,
            COL_SIZE_WIDTH,
        ]
    );
}

#[test]
fn delegate_updates_entries_and_error_state() {
    let mut delegate = FileTableDelegate::new_detached();
    assert_eq!(delegate.entries_len(), 0);
    assert_eq!(delegate.error_message(), None);
    assert!(delegate.entry(0).is_none());

    let entry = FileEntry {
        name: "notes.txt".to_string(),
        path: PathBuf::from("fixtures/notes.txt"),
        is_dir: false,
        size: 42,
        modified: None,
    };
    delegate.set_loaded(vec![entry]);
    assert_eq!(delegate.entries_len(), 1);
    assert_eq!(
        delegate.entry(0).map(|e| e.name.as_str()),
        Some("notes.txt")
    );
    assert!(delegate.entry(1).is_none());

    delegate.set_error("Access denied".to_string());
    assert_eq!(delegate.entries_len(), 0);
    assert_eq!(delegate.error_message(), Some("Access denied"));
}

#[test]
fn delegate_find_row_by_path_matches_normalized_paths() {
    let mut delegate = FileTableDelegate::new_detached();
    delegate.set_loaded(vec![
        FileEntry {
            name: "alpha".to_string(),
            path: PathBuf::from("fixtures/alpha"),
            is_dir: true,
            size: 0,
            modified: None,
        },
        FileEntry {
            name: "notes.txt".to_string(),
            path: PathBuf::from("fixtures/notes.txt"),
            is_dir: false,
            size: 42,
            modified: None,
        },
    ]);

    assert_eq!(
        delegate.find_row_by_path(Path::new("fixtures/./notes.txt")),
        Some(1)
    );
    assert_eq!(
        delegate.find_row_by_path(Path::new("fixtures/missing")),
        None
    );

    #[cfg(windows)]
    assert_eq!(
        delegate.find_row_by_path(Path::new(r"FIXTURES\NOTES.TXT")),
        Some(1)
    );
}

#[test]
fn delegate_filters_entries_and_reapplies_filter_on_data_reload() {
    let mut delegate = FileTableDelegate::new_detached();
    let entries = vec![
        FileEntry {
            name: "Docs".to_string(),
            path: PathBuf::from("fixtures/Docs"),
            is_dir: true,
            size: 0,
            modified: None,
        },
        FileEntry {
            name: "README.md".to_string(),
            path: PathBuf::from("fixtures/README.md"),
            is_dir: false,
            size: 10,
            modified: None,
        },
        FileEntry {
            name: "report.txt".to_string(),
            path: PathBuf::from("fixtures/report.txt"),
            is_dir: false,
            size: 20,
            modified: None,
        },
    ];
    delegate.set_loaded(entries);
    assert_eq!(delegate.entries_len(), 3);
    assert_eq!(delegate.total_entries_len(), 3);
    assert!(!delegate.is_filtered());

    assert!(delegate.set_filter_query("RE".to_string()));
    assert!(!delegate.set_filter_query("RE".to_string()));
    assert!(delegate.is_filtered());
    assert_eq!(delegate.entries_len(), 2);
    assert_eq!(delegate.total_entries_len(), 3);
    assert_eq!(
        delegate.entry(0).map(|e| e.name.as_str()),
        Some("README.md")
    );
    assert_eq!(
        delegate.entry(1).map(|e| e.name.as_str()),
        Some("report.txt")
    );
    assert_eq!(
        delegate.find_row_by_path(Path::new("fixtures/report.txt")),
        Some(1)
    );
    assert_eq!(delegate.find_row_by_path(Path::new("fixtures/Docs")), None);

    // Reloading data preserves and re-applies the active filter query.
    delegate.set_loaded(vec![
        FileEntry {
            name: "release.zip".to_string(),
            path: PathBuf::from("fixtures/release.zip"),
            is_dir: false,
            size: 50,
            modified: None,
        },
        FileEntry {
            name: "notes.txt".to_string(),
            path: PathBuf::from("fixtures/notes.txt"),
            is_dir: false,
            size: 5,
            modified: None,
        },
    ]);
    assert_eq!(delegate.total_entries_len(), 2);
    assert_eq!(delegate.entries_len(), 1);
    assert_eq!(
        delegate.entry(0).map(|e| e.name.as_str()),
        Some("release.zip")
    );

    assert!(delegate.set_filter_query(String::new()));
    assert!(!delegate.is_filtered());
    assert_eq!(delegate.entries_len(), 2);
}

#[test]
fn tab_view_state_store_saves_reads_and_cleans_up_entries() {
    let mut store = TabViewStateStore::default();
    assert_eq!(store.len(), 0);

    let t1 = TabId(1);
    let t2 = TabId(2);
    let t3 = TabId(3);
    let state1 = TabFileViewState {
        selected_path: Some(PathBuf::from("a/file.txt")),
        scroll_offset: Point {
            x: px(-40.0),
            y: px(-240.0),
        },
        filter_query: "file".to_string(),
    };
    store.save(t1, state1.clone());
    store.save(t2, TabFileViewState::default());
    store.save(t3, TabFileViewState::default());

    assert_eq!(store.len(), 3);
    assert_eq!(store.get(t1), Some(&state1));
    assert!(store.contains(t2));

    store.remove(t1);
    assert!(!store.contains(t1));
    assert_eq!(store.len(), 2);

    store.remove_all([t2, t3]);
    assert_eq!(store.len(), 0);
}

#[gpui_kit::test]
fn renders_four_columns_and_fixture_rows(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("render_rows");
    fs::create_dir(fixture.path().join("alpha_dir")).expect("create dir");
    fs::write(fixture.path().join("beta.txt"), b"hello").expect("write file");

    let (app, _opened, mut vcx) = open_test_app(cx, &[fixture.path()]);

    vcx.update(|window, cx| {
        assert!(window.find("table").visible());
        for col_ix in 0usize..4 {
            assert!(window.find(("col-header", col_ix)).visible());
        }
        for header in ["Type", "Name", "Modified", "Size"] {
            assert!(window.find_by_label(header).visible());
        }

        // Directories sort before files: row 0 = alpha_dir, row 1 = beta.txt.
        assert!(window.find(("file-row", 0usize)).visible());
        assert!(window.find(("file-row", 1usize)).visible());
        assert!(window.find(("row-open-tab", 0usize)).visible());
        assert!(window.try_find(("row-open-tab", 1usize)).is_none());

        let table = app.read(cx).file_table.read(cx);
        assert!(!table.col_resizable);
        assert!(!table.col_movable);
        assert!(!table.col_selectable);
        assert!(!table.sortable);
        assert!(!table.loop_selection);

        assert_eq!(table.delegate().entries_len(), 2);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("alpha_dir")
        );
        assert_eq!(
            table.delegate().entry(1).map(|e| e.name.as_str()),
            Some("beta.txt")
        );
        assert_eq!(
            table.delegate().cell_label(0, 0, cx).as_deref(),
            Some("Folder")
        );
        assert_eq!(
            table.delegate().cell_label(0, 1, cx).as_deref(),
            Some("alpha_dir")
        );
        assert_eq!(
            table.delegate().cell_label(0, 3, cx).as_deref(),
            Some("Folder")
        );
        assert_eq!(
            table.delegate().cell_label(1, 0, cx).as_deref(),
            Some("File")
        );
        assert_eq!(
            table.delegate().cell_label(1, 1, cx).as_deref(),
            Some("beta.txt")
        );
        assert_eq!(
            table.delegate().cell_label(1, 3, cx).as_deref(),
            Some("5 B")
        );
        assert_eq!(table.delegate().cell_label(99, 0, cx), None);

        // Column selection is disabled in #42: clicking a header must not select a column.
        window.click(("col-header", 1usize), cx);
        assert_eq!(app.read(cx).file_table.read(cx).selected_col(), None);
    });
}

#[gpui_kit::test]
fn single_click_selects_row_and_escape_clears_selection(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("single_click");
    fs::create_dir(fixture.path().join("docs")).expect("create dir");
    fs::write(fixture.path().join("readme.md"), b"kura").expect("write file");

    let (app, _opened, mut vcx) = open_test_app(cx, &[fixture.path()]);

    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        window.click(("file-row", 1usize), cx);
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(1));

        window.press("escape", cx);
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
    });
}

#[gpui_kit::test]
fn double_click_navigates_into_directory_and_opens_file_via_opener(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("double_click");
    let sub_dir = fixture.path().join("nested");
    fs::create_dir(&sub_dir).expect("create subdir");
    let nested_file = sub_dir.join("inside.txt");
    fs::write(&nested_file, b"content").expect("write nested file");

    let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

    vcx.update(|window, cx| {
        // Double-click directory row 0 -> emits `TableEvent::DoubleClickedRow(0)`.
        window.double_click(("file-row", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let active_path = app
            .read(cx)
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path
            .clone();
        assert!(paths_equal(&active_path, &sub_dir));

        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("inside.txt")
        );
    });

    vcx.update(|window, cx| {
        // Double-click file row 0 -> invoke injected opener without launching an OS process.
        window.double_click(("file-row", 0usize), cx);
    });
    vcx.update(|_window, _cx| {
        let opened = opened_files.borrow();
        assert_eq!(opened.len(), 1);
        assert!(paths_equal(&opened[0], &nested_file));
    });
}

#[gpui_kit::test]
fn open_tab_button_opens_new_tab_without_reentrancy_or_row_navigation(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("open_tab_btn");
    let sub_dir = fixture.path().join("projects");
    fs::create_dir(&sub_dir).expect("create subdir");
    fs::write(sub_dir.join("child.txt"), b"ok").expect("write child file");

    let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).workspaces().tab_count(), 1);
        window.click(("row-open-tab", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(opened_files.borrow().is_empty());

        // Original tab must remain on `fixture.path()` (row navigation did not fire).
        let original_tab = app_ref.workspaces().tabs().first().expect("original tab");
        assert!(paths_equal(&original_tab.current_path, fixture.path()));

        // Newly opened tab is now active and displaying `sub_dir`.
        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &sub_dir));

        let table = app_ref.file_table.read(cx);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("child.txt")
        );
    });

    // Switch back to the original tab and click "+Tab" again: it must focus the existing
    // tab for `sub_dir` without creating duplicates, navigating the original tab, or opening files.
    let original_tab_id = vcx.update(|_window, cx| {
        app.read(cx)
            .workspaces()
            .tabs()
            .first()
            .expect("original tab")
            .id
    });
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(original_tab_id, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        window.click(("row-open-tab", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(opened_files.borrow().is_empty());
        let original_tab = app_ref.workspaces().tabs().first().expect("original tab");
        assert!(paths_equal(&original_tab.current_path, fixture.path()));
        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &sub_dir));
    });
}

#[gpui_kit::test]
fn renders_empty_and_error_states_while_keeping_table_mounted(cx: &mut TestAppContext) {
    let empty_dir = temp_fixture_dir("empty_dir");
    let missing_dir = empty_dir.path().join("does_not_exist");

    let (app, _opened, mut vcx) = open_test_app(cx, &[empty_dir.path(), missing_dir.as_path()]);

    vcx.update(|window, cx| {
        assert!(window.find("table").visible());
        assert!(window.find("file-list-empty").visible());
        assert!(window.try_find("file-list-error").is_none());
        assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 0);
    });

    let missing_tab_id = vcx.update(|_window, cx| {
        app.read(cx)
            .workspaces()
            .tabs()
            .get(1)
            .expect("second tab")
            .id
    });
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(missing_tab_id, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find("table").visible());
        assert!(window.find("file-list-error").visible());
        assert!(window.try_find("file-list-empty").is_none());
        assert!(
            app.read(cx)
                .file_table
                .read(cx)
                .delegate()
                .error_message()
                .is_some()
        );
    });
}

#[gpui_kit::test]
fn switching_tabs_syncs_entries_and_clears_stale_selection(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("tab_a");
    let dir_b = temp_fixture_dir("tab_b");
    fs::write(dir_a.path().join("a1.txt"), b"1").expect("write a1");
    fs::write(dir_a.path().join("a2.txt"), b"2").expect("write a2");
    fs::write(dir_b.path().join("b1.txt"), b"3").expect("write b1");

    let (app, _opened, mut vcx) = open_test_app(cx, &[dir_a.path(), dir_b.path()]);

    vcx.update(|window, cx| {
        window.click(("file-row", 1usize), cx);
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(1));
    });

    let tab_b_id = vcx.update(|_window, cx| {
        app.read(cx)
            .workspaces()
            .tabs()
            .get(1)
            .expect("second tab")
            .id
    });

    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(tab_b_id, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("b1.txt")
        );
        assert!(window.find(("file-row", 0usize)).visible());
        assert!(window.try_find(("file-row", 1usize)).is_none());
    });
}

#[gpui_kit::test]
fn refresh_syncs_filesystem_changes_and_recovers_from_error(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("refresh_sync");
    let initial_file = fixture.path().join("first.txt");
    fs::write(&initial_file, b"1").expect("write initial file");
    let missing_dir = fixture.path().join("created_later");

    let (app, _opened, mut vcx) = open_test_app(cx, &[fixture.path(), missing_dir.as_path()]);

    vcx.update(|window, cx| {
        window.click(("file-row", 0usize), cx);
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
    });

    // Mutate directory on disk and trigger reload.
    fs::remove_file(&initial_file).expect("remove initial file");
    fs::write(fixture.path().join("second.txt"), b"2").expect("write second file");

    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("second.txt")
        );
    });

    // Switch to missing directory -> error state, then create directory and refresh -> empty state.
    let missing_tab_id = vcx.update(|_window, cx| {
        app.read(cx)
            .workspaces()
            .tabs()
            .get(1)
            .expect("second tab")
            .id
    });
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(missing_tab_id, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, _cx| {
        assert!(window.find("file-list-error").visible());
    });

    fs::create_dir(&missing_dir).expect("create previously missing dir");
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.try_find("file-list-error").is_none());
        assert!(window.find("file-list-empty").visible());
        assert_eq!(
            app.read(cx).file_table.read(cx).delegate().error_message(),
            None
        );
    });
}

#[gpui_kit::test]
fn long_folder_name_keeps_open_tab_within_name_column_and_narrow_window_scrolls(
    cx: &mut TestAppContext,
) {
    let fixture = temp_fixture_dir("long_and_narrow");
    let long_name = "very_long_folder_name_".repeat(6);
    fs::create_dir(fixture.path().join(&long_name)).expect("create long dir");

    let (_app, _opened, mut vcx) = open_test_app(cx, &[fixture.path()]);
    vcx.update(|window, _cx| {
        let name_header = window.find(("col-header", 1usize));
        let open_tab_btn = window.find(("row-open-tab", 0usize));
        assert!(open_tab_btn.visible());
        assert!(
            open_tab_btn.bounds().right() <= name_header.bounds().right(),
            "+Tab button ({:?}) overflowed Name column ({:?})",
            open_tab_btn.bounds(),
            name_header.bounds()
        );
    });

    // Narrow window (700x500): file area (445px) < total column width (870px) -> horizontal scroll.
    let (narrow_app, _opened, mut narrow_vcx) =
        open_test_app_with_options(cx, &[fixture.path()], size(px(700.0), px(500.0)), false);
    narrow_vcx.update(|window, cx| {
        assert!(window.find("table").visible());
        assert!(window.find(("file-row", 0usize)).visible());
        let max_scroll_x = narrow_app
            .read(cx)
            .file_table
            .read(cx)
            .horizontal_scroll_handle
            .max_offset()
            .x;
        assert!(
            max_scroll_x > px(0.0),
            "expected horizontal overflow in narrow window, got max_offset.x = {max_scroll_x:?}"
        );
    });
}

#[gpui_kit::test]
fn file_opener_error_leaves_app_state_intact(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("opener_error");
    let file_path = fixture.path().join("broken.txt");
    fs::write(&file_path, b"data").expect("write file");

    let (app, opened_files, mut vcx) =
        open_test_app_with_options(cx, &[fixture.path()], size(px(1180.0), px(760.0)), true);

    vcx.update(|window, cx| {
        window.double_click(("file-row", 0usize), cx);
    });
    vcx.update(|window, cx| {
        window.render_frame(cx);

        let opened = opened_files.borrow();
        assert_eq!(opened.len(), 1);
        assert!(paths_equal(&opened[0], &file_path));

        let app_ref = app.read(cx);
        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, fixture.path()));
        assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 1);
    });
}

#[gpui_kit::test]
fn double_clicking_open_tab_does_not_activate_destination_file_or_mutate_origin_tab(
    cx: &mut TestAppContext,
) {
    let fixture = temp_fixture_dir("open_tab_dblclick_file");
    let sub_dir = fixture.path().join("projects");
    fs::create_dir(&sub_dir).expect("create subdir");
    let child_file = sub_dir.join("child.txt");
    fs::write(&child_file, b"ok").expect("write child file");

    let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

    // Pattern A: destination tab's row 0 is a file (no "+Tab" button at the same coordinates).
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).workspaces().tab_count(), 1);
        window.double_click(("row-open-tab", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(
            opened_files.borrow().is_empty(),
            "destination file must not be launched on +Tab double-click: {:?}",
            opened_files.borrow()
        );

        let original_tab = app_ref.workspaces().tabs().first().expect("original tab");
        assert!(paths_equal(&original_tab.current_path, fixture.path()));

        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &sub_dir));

        let table = app_ref.file_table.read(cx);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("child.txt")
        );
    });

    // Focusing an already-open tab via +Tab double-click must also leave destination untouched.
    let original_tab_id = vcx.update(|_window, cx| {
        app.read(cx)
            .workspaces()
            .tabs()
            .first()
            .expect("original tab")
            .id
    });
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(original_tab_id, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        window.double_click(("row-open-tab", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(opened_files.borrow().is_empty());
        let original_tab = app_ref.workspaces().tabs().first().expect("original tab");
        assert!(paths_equal(&original_tab.current_path, fixture.path()));
        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &sub_dir));
        assert_eq!(app_ref.file_table.read(cx).selected_row(), None);
    });

    // A subsequent deliberate double-click on the destination file row must still open it.
    vcx.update(|window, cx| {
        window.double_click(("file-row", 0usize), cx);
    });
    vcx.update(|_window, _cx| {
        let opened = opened_files.borrow();
        assert_eq!(opened.len(), 1);
        assert!(paths_equal(&opened[0], &child_file));
    });
}

#[gpui_kit::test]
fn double_clicking_open_tab_does_not_advance_into_destination_subfolder(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("open_tab_dblclick_dir");
    let sub_dir = fixture.path().join("projects");
    let deep_dir = sub_dir.join("deep_dir");
    fs::create_dir_all(&deep_dir).expect("create nested subdirs");
    fs::write(deep_dir.join("leaf.txt"), b"leaf").expect("write leaf file");

    let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

    // Pattern B1: destination row 0 is also a folder with "+Tab" at the same coordinates.
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).workspaces().tab_count(), 1);
        window.double_click(("row-open-tab", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(opened_files.borrow().is_empty());

        let original_tab = app_ref.workspaces().tabs().first().expect("original tab");
        assert!(paths_equal(&original_tab.current_path, fixture.path()));

        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &sub_dir));

        let table = app_ref.file_table.read(cx);
        assert_eq!(table.selected_row(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("deep_dir")
        );
    });

    // Pattern B2: follow-up click_count == 2 drifts slightly off "+Tab" onto destination row body.
    let original_tab_id = vcx.update(|_window, cx| {
        app.read(cx)
            .workspaces()
            .tabs()
            .first()
            .expect("original tab")
            .id
    });
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(original_tab_id, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        window.click(("row-open-tab", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        let row_pos = window.find(("file-row", 0usize)).bounds().center();
        window.dispatch_event(
            MouseMoveEvent {
                position: row_pos,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: row_pos,
                modifiers: Modifiers::default(),
                click_count: 2,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: row_pos,
                modifiers: Modifiers::default(),
                click_count: 2,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let app_ref = app.read(cx);
        assert_eq!(app_ref.workspaces().tab_count(), 2);
        assert!(opened_files.borrow().is_empty());
        let active_path = &app_ref
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &sub_dir));
        assert_eq!(app_ref.file_table.read(cx).selected_row(), None);
    });

    // A subsequent deliberate double-click on the destination subfolder row must still navigate.
    vcx.update(|window, cx| {
        window.double_click(("file-row", 0usize), cx);
    });
    vcx.update(|window, cx| {
        window.render_frame(cx);

        let active_path = &app
            .read(cx)
            .workspaces()
            .active_tab()
            .expect("active tab")
            .current_path;
        assert!(paths_equal(active_path, &deep_dir));
        assert!(opened_files.borrow().is_empty());
    });
}

fn populate_numbered_files(dir: &Path, prefix: &str, count: usize) {
    for i in 0..count {
        fs::write(dir.join(format!("{prefix}_{i:02}.txt")), b"data")
            .expect("write numbered fixture file");
    }
}

fn file_table_vertical_offset_y(app: &Entity<KuraApp>, cx: &App) -> Pixels {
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

fn file_table_horizontal_offset_x(app: &Entity<KuraApp>, cx: &App) -> Pixels {
    app.read(cx)
        .file_table
        .read(cx)
        .horizontal_scroll_handle
        .offset()
        .x
}

fn select_file_table_row(app: &Entity<KuraApp>, row_ix: usize, cx: &mut App) {
    let table = app.read(cx).file_table.clone();
    table.update(cx, |table, cx| table.set_selected_row(row_ix, cx));
}

fn scroll_file_table(
    app: &Entity<KuraApp>,
    y: Pixels,
    x: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let table = app.read(cx).file_table.clone();
    table.update(cx, |table, cx| {
        table
            .vertical_scroll_handle
            .0
            .borrow()
            .base_handle
            .set_offset(Point { x: px(0.0), y });
        table
            .horizontal_scroll_handle
            .set_offset(Point { x, y: px(0.0) });
        cx.notify();
    });
    window.render_frame(cx);
}

#[gpui_kit::test]
fn folder_navigation_resets_scroll_position_including_empty_and_error(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("nav_scroll_reset");
    let sub_dir = fixture.path().join("sub_dir");
    let empty_dir = fixture.path().join("empty_dir");
    let missing_dir = fixture.path().join("does_not_exist");
    fs::create_dir(&sub_dir).expect("create sub_dir");
    fs::create_dir(&empty_dir).expect("create empty_dir");
    populate_numbered_files(fixture.path(), "root", 60);
    populate_numbered_files(&sub_dir, "sub", 60);

    let (app, opened_files, mut vcx) =
        open_test_app_with_options(cx, &[fixture.path()], size(px(700.0), px(500.0)), false);

    vcx.update(|window, cx| {
        // Navigate into sub_dir -> resets both vertical and horizontal scroll to origin.
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        assert!(file_table_horizontal_offset_x(&app, cx) < px(0.0));

        app.update(cx, |app, cx| {
            app.navigate_active(&sub_dir, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
        assert!(window.find(("file-row", 0usize)).visible());

        // Go Back -> resets scroll.
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        app.update(cx, |app, cx| app.go_back(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Go Forward -> resets scroll.
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        app.update(cx, |app, cx| app.go_forward(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Go Up -> resets scroll.
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        app.update(cx, |app, cx| app.go_up(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Navigate to empty folder -> resets scroll immediately even without uniform_list mounted.
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        app.update(cx, |app, cx| {
            app.navigate_active(&empty_dir, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find("file-list-empty").visible());
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Return to root, scroll down, then navigate to missing folder (error view) -> resets scroll.
        app.update(cx, |app, cx| app.go_back(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        app.update(cx, |app, cx| {
            app.navigate_active(&missing_dir, window, cx);
        });
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find("file-list-error").visible());
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn tab_and_workspace_switches_restore_saved_scroll_while_new_views_start_at_top(
    cx: &mut TestAppContext,
) {
    let dir_a = temp_fixture_dir("scroll_tab_a");
    let dir_b = temp_fixture_dir("scroll_tab_b");
    let dir_c = temp_fixture_dir("scroll_ws_c");
    populate_numbered_files(dir_a.path(), "a", 60);
    populate_numbered_files(dir_b.path(), "b", 60);
    populate_numbered_files(dir_c.path(), "c", 60);

    let persisted_tab = |path: &Path| PersistedTab {
        title: display_name_for_path(path),
        current_path: path.to_path_buf(),
    };
    let session = SessionData {
        workspaces: vec![
            PersistedWorkspace {
                name: "Work".to_string(),
                bookmarks: vec![dir_a.path().to_path_buf()],
                tabs: vec![persisted_tab(dir_a.path()), persisted_tab(dir_b.path())],
                active_index: 0,
            },
            PersistedWorkspace {
                name: "Other".to_string(),
                bookmarks: Vec::new(),
                tabs: vec![persisted_tab(dir_c.path())],
                active_index: 0,
            },
        ],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };
    let (app, saved_sessions, opened_files, mut vcx) =
        open_test_app_with_session(cx, session, Vec::new());

    let (ws1_id, ws2_id, tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
        let ws_mgr = app.read(cx).workspaces();
        let ws1 = ws_mgr.workspaces()[0].id();
        let ws2 = ws_mgr.workspaces()[1].id();
        let tabs = ws_mgr.tabs();
        (ws1, ws2, tabs[0].id, tabs[1].id)
    });

    let (scrolled_y, saves_before) = vcx.update(|window, cx| {
        // Re-selecting the already-active tab or focusing its path must preserve scroll.
        scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
        let scrolled_y = file_table_vertical_offset_y(&app, cx);
        assert!(scrolled_y < px(0.0));

        let saves_before = saved_sessions.borrow().len();
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
        window.render_frame(cx);
        assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_y);

        app.update(cx, |app, cx| {
            app.open_or_focus_path(dir_a.path(), window, cx);
        });
        window.render_frame(cx);
        assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_y);
        assert_eq!(saved_sessions.borrow().len(), saves_before);

        // Switching to unvisited Tab B starts at top and saves Tab A's scroll.
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
        (scrolled_y, saves_before)
    });
    let _ = scrolled_y;
    flush_async(&mut vcx);

    let scrolled_b_y = vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(saved_sessions.borrow().len(), saves_before + 1);
        assert!(app.read(cx).tab_view_states.contains(tab_a_id));
        assert!(window.find(("file-row", 0usize)).visible());

        // Opening a new tab starts at top while saving Tab B's scroll.
        scroll_file_table(&app, px(-540.0), px(0.0), window, cx);
        let scrolled_b_y = file_table_vertical_offset_y(&app, cx);
        assert!(scrolled_b_y < px(0.0));
        app.update(cx, |app, cx| app.open_new_tab(window, cx));
        scrolled_b_y
    });
    flush_async(&mut vcx);

    let tab_c_id = vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        let tab_c_id = app.read(cx).workspaces().active_tab_id();

        // Closing inactive Tab A preserves Tab C's scroll and discards Tab A's saved state.
        scroll_file_table(&app, px(-480.0), px(0.0), window, cx);
        let scrolled_c_y = file_table_vertical_offset_y(&app, cx);
        assert!(scrolled_c_y < px(0.0));
        app.update(cx, |app, cx| app.close_tab(tab_a_id, window, cx));
        window.render_frame(cx);
        assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_c_y);
        assert!(!app.read(cx).tab_view_states.contains(tab_a_id));

        // Closing active Tab C switches back to Tab B, restores Tab B's scroll, and does not leak Tab C.
        app.update(cx, |app, cx| app.close_tab(tab_c_id, window, cx));
        tab_c_id
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b_id);
        assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_b_y);
        assert!(!app.read(cx).tab_view_states.contains(tab_c_id));

        // Switching workspace to unvisited WS2 starts at top and saves Tab B's state.
        app.update(cx, |app, cx| app.select_workspace(ws2_id, window, cx));
    });
    flush_async(&mut vcx);

    let scrolled_ws2_y = vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert!(app.read(cx).tab_view_states.contains(tab_b_id));

        // Deleting inactive WS1 preserves WS2's scroll and cleans up WS1's tab view state.
        scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
        let scrolled_ws2_y = file_table_vertical_offset_y(&app, cx);
        assert!(scrolled_ws2_y < px(0.0));
        app.update(cx, |app, cx| app.delete_workspace(ws1_id, window, cx));
        window.render_frame(cx);
        assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_ws2_y);
        assert!(!app.read(cx).tab_view_states.contains(tab_b_id));

        // Creating WS3 starts at top; deleting active WS3 switches back to WS2 and restores WS2's scroll.
        app.update(cx, |app, cx| app.create_new_workspace(window, cx));
        scrolled_ws2_y
    });
    flush_async(&mut vcx);

    let ws3_tab_id = vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        let ws3_id = app.read(cx).workspaces().active_workspace_id();
        let ws3_tab_id = app.read(cx).workspaces().active_tab_id();

        scroll_file_table(&app, px(-360.0), px(0.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
        app.update(cx, |app, cx| app.delete_workspace(ws3_id, window, cx));
        ws3_tab_id
    });
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).workspaces().active_workspace_id(), ws2_id);
        assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_ws2_y);
        assert!(!app.read(cx).tab_view_states.contains(ws3_tab_id));
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn refresh_preserves_scroll_clamps_on_shrink_and_resets_after_empty(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("refresh_scroll");
    populate_numbered_files(fixture.path(), "item", 60);

    let (app, opened_files, mut vcx) =
        open_test_app_with_options(cx, &[fixture.path()], size(px(700.0), px(500.0)), false);

    let (y_before, x_before) = vcx.update(|window, cx| {
        // In-place refresh with unchanged list length preserves both vertical and horizontal scroll.
        scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
        let y_before = file_table_vertical_offset_y(&app, cx);
        let x_before = file_table_horizontal_offset_x(&app, cx);
        assert!(y_before < px(0.0));
        assert!(x_before < px(0.0));

        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
        (y_before, x_before)
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), y_before);
        assert_eq!(file_table_horizontal_offset_x(&app, cx), x_before);

        // Shrinking the folder below viewport height clamps vertical scroll cleanly to 0.
        for i in 5..60 {
            fs::remove_file(fixture.path().join(format!("item_{i:02}.txt")))
                .expect("remove fixture file");
        }
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert!(window.find(("file-row", 0usize)).visible());

        // Repopulate, scroll down, then empty the folder -> vertical scroll resets to 0
        // so stale offset does not resurface when files are later added back.
        populate_numbered_files(fixture.path(), "item", 60);
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
        assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));

        for i in 0..60 {
            fs::remove_file(fixture.path().join(format!("item_{i:02}.txt")))
                .expect("remove all fixture files");
        }
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert!(window.find("file-list-empty").visible());
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));

        populate_numbered_files(fixture.path(), "item", 60);
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert!(window.find(("file-row", 0usize)).visible());
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn tab_switches_preserve_and_restore_selection_and_both_scroll_axes(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("restore_tab_a");
    let dir_b = temp_fixture_dir("restore_tab_b");
    populate_numbered_files(dir_a.path(), "a", 60);
    populate_numbered_files(dir_b.path(), "b", 60);

    let (app, opened_files, mut vcx) = open_test_app_with_options(
        cx,
        &[dir_a.path(), dir_b.path()],
        size(px(700.0), px(500.0)),
        false,
    );

    let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
        let tabs = app.read(cx).workspaces().tabs();
        (tabs[0].id, tabs[1].id)
    });

    let (a_y, a_x) = vcx.update(|window, cx| {
        // Tab A: select row 18 (`a_18.txt`) and scroll both axes.
        select_file_table_row(&app, 18, cx);
        scroll_file_table(&app, px(-420.0), px(-160.0), window, cx);
        let a_y = file_table_vertical_offset_y(&app, cx);
        let a_x = file_table_horizontal_offset_x(&app, cx);
        assert!(a_y < px(0.0));
        assert!(a_x < px(0.0));

        // Switch to Tab B via select_tab -> unvisited tab starts at origin with no selection.
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
        (a_y, a_x)
    });
    flush_async(&mut vcx);

    let (b_y, b_x) = vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Tab B: select row 32 (`b_32.txt`) and scroll both axes differently.
        select_file_table_row(&app, 32, cx);
        scroll_file_table(&app, px(-700.0), px(-120.0), window, cx);
        let b_y = file_table_vertical_offset_y(&app, cx);
        let b_x = file_table_horizontal_offset_x(&app, cx);
        assert!(b_y < px(0.0));
        assert!(b_x < px(0.0));
        assert_ne!(b_y, a_y);
        assert_ne!(b_x, a_x);

        // Return to Tab A via Ctrl+Tab -> restores row 18 (`a_18.txt`) and both scroll axes.
        window.press("ctrl-tab", cx);
        (b_y, b_x)
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a_id);
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), Some(18));
        assert_eq!(
            table.delegate().entry(18).map(|e| e.name.as_str()),
            Some("a_18.txt")
        );
        assert_eq!(file_table_vertical_offset_y(&app, cx), a_y);
        assert_eq!(file_table_horizontal_offset_x(&app, cx), a_x);

        // Return to Tab B via open_or_focus_path -> restores row 32 (`b_32.txt`) and both scroll axes.
        app.update(cx, |app, cx| {
            app.open_or_focus_path(dir_b.path(), window, cx);
        });
    });
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b_id);
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), Some(32));
        assert_eq!(
            table.delegate().entry(32).map(|e| e.name.as_str()),
            Some("b_32.txt")
        );
        assert_eq!(file_table_vertical_offset_y(&app, cx), b_y);
        assert_eq!(file_table_horizontal_offset_x(&app, cx), b_x);
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn workspace_switches_preserve_and_restore_selection_and_scroll(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("restore_ws_a");
    let dir_b = temp_fixture_dir("restore_ws_b");
    populate_numbered_files(dir_a.path(), "ws1", 60);
    populate_numbered_files(dir_b.path(), "ws2", 60);

    let persisted_tab = |path: &Path| PersistedTab {
        title: display_name_for_path(path),
        current_path: path.to_path_buf(),
    };
    let session = SessionData {
        workspaces: vec![
            PersistedWorkspace {
                name: "Dev".to_string(),
                bookmarks: Vec::new(),
                tabs: vec![persisted_tab(dir_a.path())],
                active_index: 0,
            },
            PersistedWorkspace {
                name: "Docs".to_string(),
                bookmarks: Vec::new(),
                tabs: vec![persisted_tab(dir_b.path())],
                active_index: 0,
            },
        ],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let (app, _saved, opened_files, mut vcx) =
        open_test_app_with_session_and_size(cx, session, Vec::new(), size(px(700.0), px(500.0)));
    let (ws1_id, ws2_id) = vcx.update(|_window, cx| {
        let list = app.read(cx).workspaces().workspaces();
        (list[0].id(), list[1].id())
    });

    let (ws1_y, ws1_x) = vcx.update(|window, cx| {
        select_file_table_row(&app, 14, cx);
        scroll_file_table(&app, px(-360.0), px(-110.0), window, cx);
        let ws1_y = file_table_vertical_offset_y(&app, cx);
        let ws1_x = file_table_horizontal_offset_x(&app, cx);

        app.update(cx, |app, cx| app.select_workspace(ws2_id, window, cx));
        (ws1_y, ws1_x)
    });
    flush_async(&mut vcx);

    let (ws2_y, ws2_x) = vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));

        select_file_table_row(&app, 27, cx);
        scroll_file_table(&app, px(-620.0), px(-150.0), window, cx);
        let ws2_y = file_table_vertical_offset_y(&app, cx);
        let ws2_x = file_table_horizontal_offset_x(&app, cx);

        // Switch back to WS1 -> restores WS1 selection and scroll.
        app.update(cx, |app, cx| app.select_workspace(ws1_id, window, cx));
        (ws2_y, ws2_x)
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(14));
        assert_eq!(file_table_vertical_offset_y(&app, cx), ws1_y);
        assert_eq!(file_table_horizontal_offset_x(&app, cx), ws1_x);

        // Switch back to WS2 -> restores WS2 selection and scroll.
        app.update(cx, |app, cx| app.select_workspace(ws2_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(27));
        assert_eq!(file_table_vertical_offset_y(&app, cx), ws2_y);
        assert_eq!(file_table_horizontal_offset_x(&app, cx), ws2_x);
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn in_tab_navigation_resets_view_state_without_resurrecting_stale_snapshot(
    cx: &mut TestAppContext,
) {
    let dir_a = temp_fixture_dir("nav_reset_a");
    let sub_a = dir_a.path().join("sub_a");
    fs::create_dir(&sub_a).expect("create sub_a");
    populate_numbered_files(dir_a.path(), "root", 60);
    populate_numbered_files(&sub_a, "child", 60);

    let dir_b = temp_fixture_dir("nav_reset_b");
    populate_numbered_files(dir_b.path(), "b", 10);

    let (app, opened_files, mut vcx) = open_test_app_with_options(
        cx,
        &[dir_a.path(), dir_b.path()],
        size(px(700.0), px(500.0)),
        false,
    );

    let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
        let tabs = app.read(cx).workspaces().tabs();
        (tabs[0].id, tabs[1].id)
    });

    vcx.update(|window, cx| {
        // Save a non-zero view state for Tab A by switching away and back.
        select_file_table_row(&app, 12, cx);
        scroll_file_table(&app, px(-450.0), px(-120.0), window, cx);
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(12));
        assert!(app.read(cx).tab_view_states.contains(tab_a_id));

        // Navigate into sub_a -> resets selection & scroll and clears Tab A's stale snapshot.
        app.update(cx, |app, cx| app.navigate_active(&sub_a, window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
        assert!(!app.read(cx).tab_view_states.contains(tab_a_id));

        // Go Back -> resets again even if sub_a was selected/scrolled.
        select_file_table_row(&app, 8, cx);
        scroll_file_table(&app, px(-300.0), px(-90.0), window, cx);
        app.update(cx, |app, cx| app.go_back(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Go Forward -> resets again.
        select_file_table_row(&app, 5, cx);
        scroll_file_table(&app, px(-240.0), px(-80.0), window, cx);
        app.update(cx, |app, cx| app.go_forward(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Go Up -> resets again.
        select_file_table_row(&app, 7, cx);
        scroll_file_table(&app, px(-240.0), px(-80.0), window, cx);
        app.update(cx, |app, cx| app.go_up(window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Switching away and back now restores the post-navigation clean state, not row 12.
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn restoring_tab_tracks_selected_path_across_mutations_and_clears_when_missing(
    cx: &mut TestAppContext,
) {
    let dir_a = temp_fixture_dir("path_track_a");
    let dir_b = temp_fixture_dir("path_track_b");
    populate_numbered_files(dir_a.path(), "m", 25);
    populate_numbered_files(dir_b.path(), "b", 5);

    let (app, opened_files, mut vcx) = open_test_app(cx, &[dir_a.path(), dir_b.path()]);
    let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
        let tabs = app.read(cx).workspaces().tabs();
        (tabs[0].id, tabs[1].id)
    });

    vcx.update(|window, cx| {
        // Select `m_10.txt` (row 10) on Tab A, then switch to Tab B.
        select_file_table_row(&app, 10, cx);
        assert_eq!(
            app.read(cx)
                .file_table
                .read(cx)
                .delegate()
                .entry(10)
                .map(|e| e.name.as_str()),
            Some("m_10.txt")
        );
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);

    // Insert two files sorting before `m_10.txt` while Tab B is active.
    fs::write(dir_a.path().join("a_00_inserted.txt"), b"x").expect("write inserted 1");
    fs::write(dir_a.path().join("a_01_inserted.txt"), b"x").expect("write inserted 2");

    // Return to Tab A -> `m_10.txt` is re-selected at its new row index (12).
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), Some(12));
        assert_eq!(
            table.delegate().entry(12).map(|e| e.name.as_str()),
            Some("m_10.txt")
        );

        // Switch to Tab B, delete `m_10.txt`, then return to Tab A -> selection clears cleanly.
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);

    fs::remove_file(dir_a.path().join("m_10.txt")).expect("remove m_10.txt");
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn restoring_tab_clamps_scroll_on_shrink_and_resets_on_empty_or_error(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("clamp_a");
    let removable_a = dir_a.path().join("sub");
    fs::create_dir(&removable_a).expect("create sub");
    populate_numbered_files(&removable_a, "item", 60);

    let dir_b = temp_fixture_dir("clamp_b");
    populate_numbered_files(dir_b.path(), "b", 5);

    let (app, opened_files, mut vcx) = open_test_app_with_options(
        cx,
        &[removable_a.as_path(), dir_b.path()],
        size(px(700.0), px(500.0)),
        false,
    );
    let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
        let tabs = app.read(cx).workspaces().tabs();
        (tabs[0].id, tabs[1].id)
    });

    let deep_y = vcx.update(|window, cx| {
        // Scroll deep on Tab A (60 items), switch to Tab B.
        scroll_file_table(&app, px(-1200.0), px(-150.0), window, cx);
        let deep_y = file_table_vertical_offset_y(&app, cx);
        assert!(deep_y < px(-500.0));
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
        deep_y
    });
    flush_async(&mut vcx);

    // Partial shrink (60 -> 25 items): returning clamps vertical offset to the new valid max.
    for i in 25..60 {
        fs::remove_file(removable_a.join(format!("item_{i:02}.txt"))).expect("remove file");
    }
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        let clamped_y = file_table_vertical_offset_y(&app, cx);
        let max_y = app
            .read(cx)
            .file_table
            .read(cx)
            .vertical_scroll_handle
            .0
            .borrow()
            .base_handle
            .max_offset()
            .y;
        assert!(max_y > px(0.0));
        assert!(
            clamped_y < px(0.0) && clamped_y >= -max_y && clamped_y > deep_y,
            "expected clamped offset in [-{max_y:?}, 0) above {deep_y:?}, got {clamped_y:?}"
        );

        // Full shrink below viewport (25 -> 3 items): returning clamps vertical offset to 0.
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);

    for i in 3..25 {
        fs::remove_file(removable_a.join(format!("item_{i:02}.txt"))).expect("remove file");
    }
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));

        // Repopulate, select & scroll, then empty folder while away -> returning resets to 0 & None.
        populate_numbered_files(&removable_a, "item", 60);
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        select_file_table_row(&app, 10, cx);
        scroll_file_table(&app, px(-600.0), px(-150.0), window, cx);
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);

    for i in 0..60 {
        fs::remove_file(removable_a.join(format!("item_{i:02}.txt"))).expect("remove all");
    }
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert!(window.find("file-list-empty").visible());
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

        // Repopulate, select & scroll, then delete folder (error view) while away -> resets to 0 & None.
        populate_numbered_files(&removable_a, "item", 60);
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        select_file_table_row(&app, 5, cx);
        scroll_file_table(&app, px(-500.0), px(-150.0), window, cx);
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    flush_async(&mut vcx);

    fs::remove_dir_all(&removable_a).expect("remove dir");
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        assert!(window.find("file-list-error").visible());
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
        assert!(opened_files.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn tab_view_state_is_not_persisted_across_restart(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("volatile_a");
    let dir_b = temp_fixture_dir("volatile_b");
    populate_numbered_files(dir_a.path(), "a", 60);
    populate_numbered_files(dir_b.path(), "b", 60);

    let persisted_tab = |path: &Path| PersistedTab {
        title: display_name_for_path(path),
        current_path: path.to_path_buf(),
    };
    let initial = SessionData {
        workspaces: vec![PersistedWorkspace {
            name: "Default".to_string(),
            bookmarks: Vec::new(),
            tabs: vec![persisted_tab(dir_a.path()), persisted_tab(dir_b.path())],
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    };

    let (app1, saved_sessions, opened1, mut vcx1) =
        open_test_app_with_session_and_size(cx, initial, Vec::new(), size(px(700.0), px(500.0)));
    let tab_b_id = vcx1.update(|_window, cx| app1.read(cx).workspaces().tabs()[1].id);

    vcx1.update(|window, cx| {
        select_file_table_row(&app1, 15, cx);
        scroll_file_table(&app1, px(-480.0), px(-140.0), window, cx);
        // Switch to Tab B to persist session.
        app1.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
        window.render_frame(cx);
        assert!(opened1.borrow().is_empty());
    });

    let saved = saved_sessions
        .borrow()
        .last()
        .expect("saved session")
        .clone();

    let (app2, _saved2, opened2, mut vcx2) =
        open_test_app_with_session_and_size(cx, saved, Vec::new(), size(px(700.0), px(500.0)));
    let restored_tab_a_id = vcx2.update(|_window, cx| app2.read(cx).workspaces().tabs()[0].id);

    vcx2.update(|window, cx| {
        assert_eq!(app2.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app2, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app2, cx), px(0.0));

        // Switching back to Tab A in the restarted app also starts clean at origin.
        app2.update(cx, |app, cx| app.select_tab(restored_tab_a_id, window, cx));
        window.render_frame(cx);
        assert_eq!(app2.read(cx).file_table.read(cx).selected_row(), None);
        assert_eq!(file_table_vertical_offset_y(&app2, cx), px(0.0));
        assert_eq!(file_table_horizontal_offset_x(&app2, cx), px(0.0));
        assert!(opened2.borrow().is_empty());
    });
}

#[gpui_kit::test]
fn refresh_preserves_selection_by_path_across_row_shift_and_clears_when_deleted(
    cx: &mut TestAppContext,
) {
    let fixture = temp_fixture_dir("refresh_path_sel");
    populate_numbered_files(fixture.path(), "item", 20);

    let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

    vcx.update(|window, cx| {
        select_file_table_row(&app, 10, cx);
        assert_eq!(
            app.read(cx)
                .file_table
                .read(cx)
                .delegate()
                .entry(10)
                .map(|e| e.name.as_str()),
            Some("item_10.txt")
        );

        // Add a file sorting before `item_10.txt` and refresh -> selection follows `item_10.txt` to row 11.
        fs::write(fixture.path().join("aaa_before.txt"), b"x").expect("write aaa_before.txt");
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), Some(11));
        assert_eq!(
            table.delegate().entry(11).map(|e| e.name.as_str()),
            Some("item_10.txt")
        );

        // Delete `item_10.txt` and refresh -> selection clears without mis-selecting row 11.
        fs::remove_file(fixture.path().join("item_10.txt")).expect("remove item_10.txt");
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        assert!(opened_files.borrow().is_empty());
    });
}

fn test_icon_bitmap() -> ShellIconBitmap {
    ShellIconBitmap::new(4, 4, vec![255; 4 * 4 * 4]).expect("valid 4x4 BGRA bitmap")
}

#[gpui_kit::test]
fn file_icons_render_fallback_while_loading_and_switch_to_native_on_completion(
    cx: &mut TestAppContext,
) {
    let fixture = temp_fixture_dir("icon_async");
    fs::create_dir(fixture.path().join("alpha_dir")).expect("create alpha_dir");
    fs::write(fixture.path().join("notes.txt"), b"hello").expect("write notes.txt");

    let recorded: Arc<Mutex<Vec<IconRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_for_resolver = Arc::clone(&recorded);
    let (gate, future) = ManualGate::<Vec<Option<ShellIconBitmap>>>::new();
    let future_slot = Arc::new(Mutex::new(Some(future)));
    let future_for_resolver = Arc::clone(&future_slot);

    let resolver: IconBatchResolver = Arc::new(move |requests, _executor| {
        recorded_for_resolver
            .lock()
            .expect("recorded lock")
            .extend(requests.iter().cloned());
        if let Some(fut) = future_for_resolver.lock().expect("future lock").take() {
            Box::pin(fut)
        } else {
            Box::pin(std::future::ready(vec![None; requests.len()]))
        }
    });

    let (_app, mut vcx) = open_test_app_with_icon_resolver(cx, &[fixture.path()], resolver);

    // Row 0 = alpha_dir (folder vector icon), Row 1 = notes.txt (fallback while icon load is pending).
    vcx.update(|window, _cx| {
        assert!(
            window.find(("file-row-icon-folder", 0usize)).visible(),
            "folder row should keep vector folder icon"
        );
        assert!(
            window.find(("file-row-icon-fallback", 1usize)).visible(),
            "file row should show fallback icon while async resolution is pending"
        );
        assert!(
            window.try_find(("file-row-icon-native", 1usize)).is_none(),
            "native icon must not appear before background batch completes"
        );
    });

    // Complete the background icon batch; TableState must notify and re-render native icon
    // without requiring any external theme change or full-window refresh.
    gate.resolve(vec![Some(test_icon_bitmap())]);
    flush_async(&mut vcx);

    vcx.update(|window, _cx| {
        assert!(
            window.find(("file-row-icon-native", 1usize)).visible(),
            "file row should render native icon after async resolution completes"
        );
        assert!(
            window
                .try_find(("file-row-icon-fallback", 1usize))
                .is_none(),
            "fallback icon should be replaced by native icon"
        );
    });

    // Directory must never be passed to the file icon resolver.
    let requested = recorded.lock().expect("recorded lock");
    assert_eq!(requested.len(), 1);
    assert_eq!(requested[0].key, IconCacheKey::Extension("txt".to_string()));
}

#[gpui_kit::test]
fn file_icons_cache_by_extension_and_path_and_invalidate_paths_on_refresh(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("icon_cache");
    fs::write(fixture.path().join("a.rs"), b"").expect("write a.rs");
    fs::write(fixture.path().join("b.RS"), b"").expect("write b.RS");
    fs::write(fixture.path().join("app1.exe"), b"").expect("write app1.exe");
    fs::write(fixture.path().join("app2.exe"), b"").expect("write app2.exe");
    fs::write(fixture.path().join("broken.ico"), b"").expect("write broken.ico");

    let recorded: Arc<Mutex<Vec<IconRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_for_resolver = Arc::clone(&recorded);
    let resolver: IconBatchResolver = Arc::new(move |requests, _executor| {
        recorded_for_resolver
            .lock()
            .expect("recorded lock")
            .extend(requests.iter().cloned());
        let results = requests
            .into_iter()
            .map(|req| {
                if req.path.file_name().and_then(|n| n.to_str()) == Some("broken.ico") {
                    None
                } else {
                    Some(test_icon_bitmap())
                }
            })
            .collect();
        Box::pin(std::future::ready(results))
    });

    let (app, mut vcx) = open_test_app_with_icon_resolver(cx, &[fixture.path()], resolver);
    // One extra flush ensures the coalesced icon batch settles and repaints.
    flush_async(&mut vcx);

    // Entries sort alphabetically: a.rs (0), app1.exe (1), app2.exe (2), b.RS (3), broken.ico (4).
    vcx.update(|window, _cx| {
        for row in [0usize, 1, 2, 3] {
            assert!(
                window.find(("file-row-icon-native", row)).visible(),
                "expected native icon on row {row}"
            );
        }
        assert!(
            window.find(("file-row-icon-fallback", 4usize)).visible(),
            "failed icon lookup should stay on fallback vector icon"
        );
    });

    // Verify exact initial resolver call counts:
    // - a.rs + b.RS share 1 Extension("rs") lookup
    // - app1.exe, app2.exe, broken.ico each get 1 Path lookup
    {
        let requested = recorded.lock().expect("recorded lock");
        let ext_calls = requested
            .iter()
            .filter(|req| req.key == IconCacheKey::Extension("rs".to_string()))
            .count();
        let path_calls = requested
            .iter()
            .filter(|req| matches!(req.key, IconCacheKey::Path(_)))
            .count();
        assert_eq!(ext_calls, 1, "shared .rs/.RS extension must resolve once");
        assert_eq!(
            path_calls, 3,
            "each .exe/.ico file must resolve individually by path"
        );
    }

    // Re-rendering without refresh must not re-query even the failed icon.
    let count_before_rerender = recorded.lock().expect("recorded lock").len();
    vcx.update(|window, cx| {
        window.render_frame(cx);
    });
    flush_async(&mut vcx);
    assert_eq!(
        recorded.lock().expect("recorded lock").len(),
        count_before_rerender,
        "cached native and failed icons must not be re-queried on re-render"
    );

    // Manual Refresh invalidates path-scoped icons in this folder, keeping .rs cached.
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);
    flush_async(&mut vcx);

    {
        let requested = recorded.lock().expect("recorded lock");
        let ext_calls = requested
            .iter()
            .filter(|req| req.key == IconCacheKey::Extension("rs".to_string()))
            .count();
        let path_calls = requested
            .iter()
            .filter(|req| matches!(req.key, IconCacheKey::Path(_)))
            .count();
        assert_eq!(
            ext_calls, 1,
            "extension icon should remain cached across refresh"
        );
        assert_eq!(
            path_calls, 6,
            "path-scoped icons in refreshed folder should be re-resolved on refresh"
        );
    }

    // Light and Dark theme rendering smoke check with native + fallback icons present.
    vcx.update(|window, cx| {
        Theme::change(ThemeMode::Light, Some(window), cx);
        window.render_frame(cx);
        assert!(window.find(("file-row-icon-native", 0usize)).visible());
        assert!(window.find(("file-row-icon-fallback", 4usize)).visible());

        Theme::change(ThemeMode::Dark, Some(window), cx);
        window.render_frame(cx);
        assert!(window.find(("file-row-icon-native", 0usize)).visible());
        assert!(window.find(("file-row-icon-fallback", 4usize)).visible());
    });
}

#[gpui_kit::test]
fn file_icons_discard_stale_inflight_batch_after_refresh_invalidation(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("icon_stale_refresh");
    fs::write(fixture.path().join("app.exe"), b"").expect("write app.exe");

    let (gate1, future1) = ManualGate::<Vec<Option<ShellIconBitmap>>>::new();
    let (gate2, future2) = ManualGate::<Vec<Option<ShellIconBitmap>>>::new();
    let futures: Arc<Mutex<Vec<crate::ui::file_icons::IconBatchFuture>>> =
        Arc::new(Mutex::new(vec![Box::pin(future2), Box::pin(future1)]));
    let futures_for_resolver = Arc::clone(&futures);

    let resolver: IconBatchResolver = Arc::new(move |requests, _executor| {
        if let Some(fut) = futures_for_resolver.lock().expect("futures lock").pop() {
            fut
        } else {
            Box::pin(std::future::ready(vec![None; requests.len()]))
        }
    });

    let (app, mut vcx) = open_test_app_with_icon_resolver(cx, &[fixture.path()], resolver);

    // Batch #1 is now in flight; trigger Refresh to invalidate `app.exe` and queue Batch #2.
    vcx.update(|window, cx| {
        assert!(window.find(("file-row-icon-fallback", 0usize)).visible());
        app.update(cx, |app, cx| app.refresh_active_directory(window, cx));
    });
    flush_async(&mut vcx);

    // Batch #1 completes late with a stale `None` failure. It must be ignored rather than
    // marking `app.exe` as Failed, allowing Batch #2 to run and deliver the fresh native icon.
    gate1.resolve(vec![None]);
    flush_async(&mut vcx);

    vcx.update(|window, _cx| {
        assert!(
            window.find(("file-row-icon-fallback", 0usize)).visible(),
            "stale batch #1 must not settle the re-queued entry before batch #2 completes"
        );
    });

    gate2.resolve(vec![Some(test_icon_bitmap())]);
    flush_async(&mut vcx);

    vcx.update(|window, _cx| {
        assert!(
            window.find(("file-row-icon-native", 0usize)).visible(),
            "fresh batch #2 should populate the native icon after stale batch #1 was discarded"
        );
    });
}

#[gpui_kit::test]
fn file_icons_reuse_extension_cache_across_folder_navigation(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("icon_nav_a");
    let dir_b = temp_fixture_dir("icon_nav_b");
    fs::write(dir_a.path().join("first.rs"), b"").expect("write first.rs");
    fs::write(dir_b.path().join("second.rs"), b"").expect("write second.rs");

    let recorded: Arc<Mutex<Vec<IconRequest>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_for_resolver = Arc::clone(&recorded);
    let resolver: IconBatchResolver = Arc::new(move |requests, _executor| {
        recorded_for_resolver
            .lock()
            .expect("recorded lock")
            .extend(requests.iter().cloned());
        let len = requests.len();
        Box::pin(std::future::ready(vec![Some(test_icon_bitmap()); len]))
    });

    let (app, mut vcx) = open_test_app_with_icon_resolver(cx, &[dir_a.path()], resolver);
    flush_async(&mut vcx);

    vcx.update(|window, _cx| {
        assert!(window.find(("file-row-icon-native", 0usize)).visible());
    });
    assert_eq!(recorded.lock().expect("recorded lock").len(), 1);

    // Navigate to a different folder containing another `.rs` file -> must reuse cached icon
    // immediately with zero additional resolver calls.
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.navigate_active(dir_b.path(), window, cx);
        });
    });
    flush_async(&mut vcx);

    vcx.update(|window, _cx| {
        assert!(
            window.find(("file-row-icon-native", 0usize)).visible(),
            "cached extension icon should render immediately in the navigated folder"
        );
    });
    assert_eq!(
        recorded.lock().expect("recorded lock").len(),
        1,
        "navigating to another folder with .rs must not re-query the resolver"
    );
}
