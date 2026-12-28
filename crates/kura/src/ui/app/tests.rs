use super::KuraApp;
use crate::ui::dir_loader::test_utils::ManualGate;
use crate::ui::dir_loader::{DirectoryReader, LOADING_INDICATOR_DELAY, default_directory_reader};
use crate::ui::dir_watcher::{
    WATCH_DEBOUNCE_DELAY, WATCH_MAX_DEBOUNCE_WAIT, WatchBackend, WatcherFactory,
};
use crate::ui::file_list::DirectoryLoadStatus;
use crate::ui::test_helpers::{
    flush_async, open_test_app_with_reader, temp_fixture_dir, workspace_from_paths,
};
use gpui_kit::base::Root;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use kura_core::model::FileEntry;
use kura_core::path::paths_equal;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct ErrorTestHarness {
    app: Entity<KuraApp>,
    fail_save: Rc<Cell<bool>>,
    fail_open: Rc<Cell<bool>>,
    opened_files: Rc<RefCell<Vec<PathBuf>>>,
    vcx: VisualTestContext,
}

fn open_test_app_with_error_controls(cx: &mut TestAppContext, paths: &[&Path]) -> ErrorTestHarness {
    cx.update(gpui_kit::init);
    let fail_save = Rc::new(Cell::new(false));
    let fail_save_for_closure = Rc::clone(&fail_save);
    let fail_open = Rc::new(Cell::new(false));
    let fail_open_for_closure = Rc::clone(&fail_open);
    let opened_files = Rc::new(RefCell::new(Vec::new()));
    let opened_files_for_closure = Rc::clone(&opened_files);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_saver(
                workspaces,
                Box::new(move |_| {
                    if fail_save_for_closure.get() {
                        Err("simulated disk full".to_string())
                    } else {
                        Ok(())
                    }
                }),
                Box::new(move |path| {
                    opened_files_for_closure
                        .borrow_mut()
                        .push(path.to_path_buf());
                    if fail_open_for_closure.get() {
                        Err(std::io::Error::other("simulated opener failure"))
                    } else {
                        Ok(())
                    }
                }),
                window,
                cx,
            )
        });
        *app_slot_for_closure.borrow_mut() = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = app_slot.borrow_mut().take().expect("missing KuraApp view");
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    flush_async(&mut visual_cx);
    ErrorTestHarness {
        app: view,
        fail_save,
        fail_open,
        opened_files,
        vcx: visual_cx,
    }
}

#[gpui_kit::test]
fn session_save_error_displays_banner_and_clears_on_recovery(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("session_save_error");
    let ErrorTestHarness {
        app,
        fail_save,
        opened_files,
        mut vcx,
        ..
    } = open_test_app_with_error_controls(cx, &[fixture.path()]);

    vcx.update(|window, cx| {
        assert!(window.try_find("app-error-banner").is_none());
        assert_eq!(app.read(cx).error_banner(), None);
    });

    // Trigger a session save failure via bookmark toggle.
    fail_save.set(true);
    vcx.update(|window, cx| {
        window.click("toolbar-bookmark", cx);
        window.render_frame(cx);

        assert!(window.find("app-error-banner").visible());
        assert!(window.find("app-error-dismiss").visible());
        assert_eq!(
            app.read(cx).error_banner(),
            Some("Failed to save session: simulated disk full")
        );
        assert!(app.read(cx).workspaces().is_active_bookmarked());
    });

    // A subsequent successful session save clears the session-save banner automatically.
    fail_save.set(false);
    vcx.update(|window, cx| {
        window.click("toolbar-bookmark", cx);
        window.render_frame(cx);

        assert!(window.try_find("app-error-banner").is_none());
        assert_eq!(app.read(cx).error_banner(), None);
        assert!(!app.read(cx).workspaces().is_active_bookmarked());
    });
    assert!(opened_files.borrow().is_empty());
}

#[gpui_kit::test]
fn file_open_error_displays_banner_survives_session_save_and_clears_on_open_recovery(
    cx: &mut TestAppContext,
) {
    let fixture = temp_fixture_dir("file_open_error_banner");
    let file_path = fixture.path().join("broken.txt");
    fs::write(&file_path, b"data").expect("write file");

    let ErrorTestHarness {
        app,
        fail_open,
        opened_files,
        mut vcx,
        ..
    } = open_test_app_with_error_controls(cx, &[fixture.path()]);

    fail_open.set(true);
    vcx.update(|window, cx| {
        window.double_click(("file-row", 0usize), cx);
    });
    vcx.update(|window, cx| {
        window.render_frame(cx);

        assert_eq!(opened_files.borrow().len(), 1);
        assert!(window.find("app-error-banner").visible());
        assert_eq!(
            app.read(cx).error_banner(),
            Some("Failed to open \"broken.txt\": simulated opener failure")
        );
    });

    // An unrelated successful session save must not silently wipe an unread file-open error.
    vcx.update(|window, cx| {
        window.click("toolbar-bookmark", cx);
        window.render_frame(cx);

        assert!(window.find("app-error-banner").visible());
        assert_eq!(
            app.read(cx).error_banner(),
            Some("Failed to open \"broken.txt\": simulated opener failure")
        );
    });

    // Once opening a file succeeds, the file-open error banner clears automatically.
    fail_open.set(false);
    vcx.update(|window, cx| {
        window.double_click(("file-row", 0usize), cx);
    });
    vcx.update(|window, cx| {
        window.render_frame(cx);

        assert_eq!(opened_files.borrow().len(), 2);
        assert!(window.try_find("app-error-banner").is_none());
        assert_eq!(app.read(cx).error_banner(), None);
    });
}

#[gpui_kit::test]
fn error_banner_dismiss_button_clears_banner_and_preserves_keyboard_navigation(
    cx: &mut TestAppContext,
) {
    let fixture = temp_fixture_dir("error_banner_dismiss");
    fs::write(fixture.path().join("alpha.txt"), b"a").expect("write alpha");
    fs::write(fixture.path().join("beta.txt"), b"b").expect("write beta");

    let ErrorTestHarness {
        app,
        fail_open,
        opened_files,
        mut vcx,
        ..
    } = open_test_app_with_error_controls(cx, &[fixture.path()]);

    fail_open.set(true);
    vcx.update(|window, cx| {
        window.press("down", cx);
        window.press("enter", cx);
        window.render_frame(cx);

        assert_eq!(opened_files.borrow().len(), 1);
        assert!(window.find("app-error-banner").visible());
        assert!(
            app.read(cx)
                .error_banner()
                .is_some_and(|msg| msg.contains("alpha.txt"))
        );
    });

    // Dismissing the banner removes it without breaking subsequent keyboard navigation.
    vcx.update(|window, cx| {
        window.click("app-error-dismiss", cx);
        window.render_frame(cx);

        assert!(window.try_find("app-error-banner").is_none());
        assert_eq!(app.read(cx).error_banner(), None);

        window.press("down", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(1));
    });
}

#[gpui_kit::test]
fn error_banner_renders_in_both_light_and_dark_themes(cx: &mut TestAppContext) {
    let fixture = temp_fixture_dir("error_banner_themes");
    let ErrorTestHarness {
        fail_save,
        opened_files,
        mut vcx,
        ..
    } = open_test_app_with_error_controls(cx, &[fixture.path()]);

    fail_save.set(true);
    vcx.update(|window, cx| {
        window.click("toolbar-bookmark", cx);
        Theme::change(ThemeMode::Light, Some(window), cx);
        window.render_frame(cx);

        let light_banner = window.find("app-error-banner");
        let light_dismiss = window.find("app-error-dismiss");
        assert!(light_banner.visible());
        assert!(light_dismiss.visible());
        assert!(light_banner.bounds().size.height > px(0.0));
        assert!(light_dismiss.bounds().size.width > px(0.0));

        Theme::change(ThemeMode::Dark, Some(window), cx);
        window.render_frame(cx);

        let dark_banner = window.find("app-error-banner");
        let dark_dismiss = window.find("app-error-dismiss");
        assert!(dark_banner.visible());
        assert!(dark_dismiss.visible());
        assert!(dark_banner.bounds().size.height > px(0.0));
        assert!(dark_dismiss.bounds().size.width > px(0.0));
    });
    assert!(opened_files.borrow().is_empty());
}

type PendingDirRead = (PathBuf, ManualGate<Result<Vec<FileEntry>, String>>);

fn manual_directory_reader() -> (DirectoryReader, Arc<Mutex<VecDeque<PendingDirRead>>>) {
    let pending: Arc<Mutex<VecDeque<PendingDirRead>>> = Arc::new(Mutex::new(VecDeque::new()));
    let pending_for_reader = Arc::clone(&pending);
    let reader: DirectoryReader = Arc::new(move |path, _executor| {
        let (gate, fut) = ManualGate::new();
        pending_for_reader
            .lock()
            .expect("pending dir reads lock")
            .push_back((path, gate));
        Box::pin(fut)
    });
    (reader, pending)
}

fn pop_pending_read(pending: &Arc<Mutex<VecDeque<PendingDirRead>>>) -> PendingDirRead {
    pending
        .lock()
        .expect("pending dir reads lock")
        .pop_front()
        .expect("expected a pending directory read")
}

fn fake_file(dir: &Path, name: &str) -> FileEntry {
    FileEntry {
        name: name.to_string(),
        path: dir.join(name),
        is_dir: false,
        size: 16,
        modified: None,
    }
}

#[gpui_kit::test]
fn async_load_hides_indicator_during_grace_period_shows_after_delay_and_renders_both_themes(
    cx: &mut TestAppContext,
) {
    let dir = temp_fixture_dir("async_grace");
    let (reader, pending) = manual_directory_reader();
    let (app, mut vcx) = open_test_app_with_reader(cx, &[dir.path()], reader);

    // Immediately after starting the load (within the 120ms grace period):
    // no loading spinner flash, no false "This folder is empty.", column headers stay mounted.
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find("table").visible());
        for col_ix in 0usize..4 {
            assert!(window.find(("col-header", col_ix)).visible());
        }
        assert!(window.try_find("file-list-loading").is_none());
        assert!(window.try_find("file-list-empty").is_none());
        assert!(window.try_find("file-list-error").is_none());
        assert!(window.try_find("status-bar-loading").is_none());
        assert_eq!(
            app.read(cx).file_table.read(cx).delegate().load_status(),
            &DirectoryLoadStatus::Loading {
                show_indicator: false,
                keep_existing: false,
            }
        );
    });

    // Just before the 120ms threshold: still hidden.
    vcx.background_executor.advance_clock(
        LOADING_INDICATOR_DELAY
            .checked_sub(Duration::from_millis(1))
            .expect("loading indicator delay >= 1ms"),
    );
    flush_async(&mut vcx);
    vcx.update(|window, _cx| {
        assert!(window.try_find("file-list-loading").is_none());
        assert!(window.try_find("status-bar-loading").is_none());
    });

    // Crossing the 120ms threshold reveals both the table loading view and status bar label
    // immediately (without requiring a full-window Theme::change refresh).
    vcx.background_executor
        .advance_clock(Duration::from_millis(1));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find("file-list-loading").visible());
        assert!(window.find("status-bar-loading").visible());
        assert!(window.try_find("file-list-empty").is_none());

        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            Theme::change(mode, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("file-list-loading").visible());
            assert!(window.find("status-bar-loading").visible());
            assert!(window.try_find("file-list-empty").is_none());
        }
    });

    // Completing the background read clears loading indicators and renders entries.
    let (_path, gate) = pop_pending_read(&pending);
    gate.resolve(Ok(vec![
        fake_file(dir.path(), "alpha.txt"),
        fake_file(dir.path(), "beta.txt"),
    ]));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.try_find("file-list-loading").is_none());
        assert!(window.try_find("status-bar-loading").is_none());
        assert_eq!(
            app.read(cx).file_table.read(cx).delegate().load_status(),
            &DirectoryLoadStatus::Loaded
        );
        assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);
        assert!(window.find(("file-row", 0usize)).visible());
    });
}

#[gpui_kit::test]
fn fast_async_load_completes_without_flashing_loading_indicator(cx: &mut TestAppContext) {
    let dir = temp_fixture_dir("async_fast");
    let (reader, pending) = manual_directory_reader();
    let (app, mut vcx) = open_test_app_with_reader(cx, &[dir.path()], reader);

    // Resolve before the 120ms grace period elapses.
    let (_path, gate) = pop_pending_read(&pending);
    gate.resolve(Ok(vec![fake_file(dir.path(), "fast.txt")]));
    flush_async(&mut vcx);

    // Advancing the clock past 120ms must not resurrect a stale loading indicator.
    vcx.background_executor
        .advance_clock(LOADING_INDICATOR_DELAY + Duration::from_millis(100));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.try_find("file-list-loading").is_none());
        assert!(window.try_find("status-bar-loading").is_none());
        assert_eq!(
            app.read(cx).file_table.read(cx).delegate().load_status(),
            &DirectoryLoadStatus::Loaded
        );
        assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
    });
}

#[gpui_kit::test]
fn stale_async_directory_responses_do_not_overwrite_newer_folder_or_tab(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("async_gen_a");
    let sub_a = dir_a.path().join("sub_a");
    let dir_b = temp_fixture_dir("async_gen_b");
    let (reader, pending) = manual_directory_reader();
    let (app, mut vcx) = open_test_app_with_reader(cx, &[dir_a.path(), dir_b.path()], reader);

    // Request 1: initial Tab A (`dir_a`).
    let (_p1, gate_tab_a) = pop_pending_read(&pending);

    // Navigate Tab A into `sub_a` (Request 2) while Request 1 is still pending.
    let tab_b_id = vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.navigate_active(&sub_a, window, cx);
        });
        app.read(cx).workspaces().tabs()[1].id
    });
    let (_p2, gate_sub_a) = pop_pending_read(&pending);

    // Switch to Tab B (Request 3) while Requests 1 and 2 are still pending.
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.select_tab(tab_b_id, window, cx);
        });
    });
    let (_p3, gate_tab_b) = pop_pending_read(&pending);

    // Tab B finishes first.
    gate_tab_b.resolve(Ok(vec![fake_file(dir_b.path(), "b_fresh.txt")]));
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("b_fresh.txt")
        );
    });

    // Late completion of Request 1 (Ok) and Request 2 (Err) must be ignored completely.
    gate_tab_a.resolve(Ok(vec![fake_file(dir_a.path(), "a_stale.txt")]));
    gate_sub_a.resolve(Err("stale network timeout".to_string()));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.try_find("file-list-error").is_none());
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.delegate().load_status(), &DirectoryLoadStatus::Loaded);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("b_fresh.txt")
        );
    });
}

#[gpui_kit::test]
fn async_directory_error_displays_and_recovers_on_next_load(cx: &mut TestAppContext) {
    let dir = temp_fixture_dir("async_err_recover");
    let (reader, pending) = manual_directory_reader();
    let (app, mut vcx) = open_test_app_with_reader(cx, &[dir.path()], reader);

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Err("Network share unavailable".to_string()));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find("file-list-error").visible());
        assert!(window.try_find("file-list-loading").is_none());
        assert!(window.try_find("status-bar-loading").is_none());
        assert_eq!(
            app.read(cx).file_table.read(cx).delegate().error_message(),
            Some("Network share unavailable")
        );

        // Retry via Refresh -> resolves cleanly and clears the error view.
        window.click("toolbar-refresh", cx);
    });

    let (_p2, gate2) = pop_pending_read(&pending);
    gate2.resolve(Ok(vec![fake_file(dir.path(), "recovered.txt")]));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.try_find("file-list-error").is_none());
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.delegate().error_message(), None);
        assert_eq!(table.delegate().entries_len(), 1);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("recovered.txt")
        );
    });
}

#[gpui_kit::test]
fn switching_away_from_loading_tab_preserves_previously_saved_view_state(cx: &mut TestAppContext) {
    let dir_a = temp_fixture_dir("async_preserve_a");
    let dir_b = temp_fixture_dir("async_preserve_b");
    let (reader, pending) = manual_directory_reader();
    let (app, mut vcx) = open_test_app_with_reader(cx, &[dir_a.path(), dir_b.path()], reader);

    let entries_a: Vec<FileEntry> = (0..15)
        .map(|i| fake_file(dir_a.path(), &format!("item_{i:02}.txt")))
        .collect();
    let entries_b = vec![fake_file(dir_b.path(), "b.txt")];

    // 1. Load Tab A, select row 10 (`item_10.txt`), then switch to Tab B so Tab A's state is saved.
    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(entries_a.clone()));
    flush_async(&mut vcx);

    let (tab_a_id, tab_b_id) = vcx.update(|window, cx| {
        let tabs = app.read(cx).workspaces().tabs();
        let (a_id, b_id) = (tabs[0].id, tabs[1].id);
        let table = app.read(cx).file_table.clone();
        table.update(cx, |table, cx| table.set_selected_row(10, cx));
        app.update(cx, |app, cx| app.select_tab(b_id, window, cx));
        (a_id, b_id)
    });
    let (_p2, gate2) = pop_pending_read(&pending);
    gate2.resolve(Ok(entries_b.clone()));
    flush_async(&mut vcx);

    // 2. Switch back to Tab A, but switch back to Tab B BEFORE Tab A finishes loading.
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    let (_p3, _abandoned_tab_a_gate) = pop_pending_read(&pending);

    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_b_id, window, cx));
    });
    let (_p4, gate4) = pop_pending_read(&pending);
    gate4.resolve(Ok(entries_b));
    flush_async(&mut vcx);

    // 3. Return to Tab A and let it finish loading -> previously saved row 10 is still restored.
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| app.select_tab(tab_a_id, window, cx));
    });
    let (_p5, gate5) = pop_pending_read(&pending);
    gate5.resolve(Ok(entries_a));
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.selected_row(), Some(10));
        assert_eq!(
            table.delegate().entry(10).map(|e| e.name.as_str()),
            Some("item_10.txt")
        );
    });
}

#[gpui_kit::test]
fn refresh_in_place_keeps_existing_rows_visible_and_shows_refreshing_after_delay(
    cx: &mut TestAppContext,
) {
    let dir = temp_fixture_dir("async_refresh_keep");
    let (reader, pending) = manual_directory_reader();
    let (app, mut vcx) = open_test_app_with_reader(cx, &[dir.path()], reader);

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(vec![fake_file(dir.path(), "before.txt")]));
    flush_async(&mut vcx);

    // Trigger manual refresh: existing row must remain visible instead of flashing blank.
    vcx.update(|window, cx| {
        window.click("toolbar-refresh", cx);
    });
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.find(("file-row", 0usize)).visible());
        assert!(window.try_find("file-list-loading").is_none());
        assert!(window.try_find("status-bar-loading").is_none());
        assert_eq!(
            app.read(cx).file_table.read(cx).delegate().load_status(),
            &DirectoryLoadStatus::Loading {
                show_indicator: false,
                keep_existing: true,
            }
        );
    });

    // After 120ms, status bar shows refreshing indicator while rows remain visible.
    vcx.background_executor
        .advance_clock(LOADING_INDICATOR_DELAY);
    flush_async(&mut vcx);
    vcx.update(|window, _cx| {
        assert!(window.find(("file-row", 0usize)).visible());
        assert!(window.find("status-bar-loading").visible());
    });

    // Completion replaces rows in place and clears the status bar indicator.
    let (_p2, gate2) = pop_pending_read(&pending);
    gate2.resolve(Ok(vec![fake_file(dir.path(), "after.txt")]));
    flush_async(&mut vcx);
    vcx.update(|window, cx| {
        assert!(window.try_find("status-bar-loading").is_none());
        let table = app.read(cx).file_table.read(cx);
        assert_eq!(table.delegate().load_status(), &DirectoryLoadStatus::Loaded);
        assert_eq!(
            table.delegate().entry(0).map(|e| e.name.as_str()),
            Some("after.txt")
        );
    });
}

#[derive(Default)]
struct FakeWatchState {
    current: Option<PathBuf>,
    watched: Vec<PathBuf>,
    unwatched: Vec<PathBuf>,
}

#[derive(Clone)]
struct FakeWatchHandle {
    state: Rc<RefCell<FakeWatchState>>,
    tx: Rc<RefCell<Option<async_channel::Sender<()>>>>,
}

impl FakeWatchHandle {
    fn new() -> (Self, WatcherFactory) {
        let state = Rc::new(RefCell::new(FakeWatchState::default()));
        let tx = Rc::new(RefCell::new(None));
        let handle = Self {
            state: Rc::clone(&state),
            tx: Rc::clone(&tx),
        };
        let factory: WatcherFactory = Box::new(move |sender| {
            *tx.borrow_mut() = Some(sender);
            Ok(Box::new(FakeWatchBackend { state }))
        });
        (handle, factory)
    }

    fn trigger(&self) {
        if let Some(sender) = self.tx.borrow().as_ref() {
            assert!(!matches!(
                sender.try_send(()),
                Err(async_channel::TrySendError::Closed(()))
            ));
        }
    }

    fn current_watched(&self) -> Option<PathBuf> {
        self.state.borrow().current.clone()
    }

    fn watched_history(&self) -> Vec<PathBuf> {
        self.state.borrow().watched.clone()
    }

    fn unwatched_history(&self) -> Vec<PathBuf> {
        self.state.borrow().unwatched.clone()
    }
}

struct FakeWatchBackend {
    state: Rc<RefCell<FakeWatchState>>,
}

impl WatchBackend for FakeWatchBackend {
    fn watch(&mut self, path: &Path) -> Result<(), String> {
        let mut state = self.state.borrow_mut();
        state.current = Some(path.to_path_buf());
        state.watched.push(path.to_path_buf());
        Ok(())
    }

    fn unwatch(&mut self, path: &Path) -> Result<(), String> {
        let mut state = self.state.borrow_mut();
        state.unwatched.push(path.to_path_buf());
        if state
            .current
            .as_deref()
            .is_some_and(|cur| paths_equal(cur, path))
        {
            state.current = None;
        }
        Ok(())
    }
}

fn fake_dir(dir: &Path, name: &str) -> FileEntry {
    FileEntry {
        name: name.to_string(),
        path: dir.join(name),
        is_dir: true,
        size: 0,
        modified: None,
    }
}

fn open_test_app_with_watcher(
    cx: &mut TestAppContext,
    paths: &[&Path],
    drives: Vec<PathBuf>,
    directory_reader: DirectoryReader,
    watcher_factory: WatcherFactory,
) -> (Entity<KuraApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_watcher(
                workspaces,
                drives,
                directory_reader,
                watcher_factory,
                window,
                cx,
            )
        });
        *app_slot_for_closure.borrow_mut() = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = app_slot.borrow_mut().take().expect("missing KuraApp view");
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    visual_cx.update(gpui_kit::test::TestWindowExt::render_frame);
    (view, visual_cx)
}

#[gpui_kit::test]
fn auto_reload_updates_entries_after_debounce_and_preserves_selection_filter_and_focus(
    cx: &mut TestAppContext,
) {
    let dir = temp_fixture_dir("watch_auto_reload");
    let (reader, pending) = manual_directory_reader();
    let (watcher, factory) = FakeWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_watcher(cx, &[dir.path()], Vec::new(), reader, factory);

    assert!(
        watcher
            .current_watched()
            .as_deref()
            .is_some_and(|p| paths_equal(p, dir.path()))
    );

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(vec![
        fake_file(dir.path(), "alpha.txt"),
        fake_file(dir.path(), "beta.txt"),
    ]));
    flush_async(&mut vcx);

    // Open the filter bar with `"txt"`, select `beta.txt`, and keep focus in the filter input.
    vcx.update(|window, cx| {
        window.press("ctrl-f", cx);
        window.render_frame(cx);
        window.input("txt", cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        app.update(cx, |app, cx| {
            app.file_table
                .update(cx, |table, cx| table.set_selected_row(1, cx));
        });
    });
    flush_async(&mut vcx);

    // Trigger a filesystem change event and verify nothing reloads before the debounce window elapses.
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor
        .advance_clock(WATCH_DEBOUNCE_DELAY.saturating_sub(Duration::from_millis(1)));
    flush_async(&mut vcx);
    assert!(pending.lock().expect("pending lock").is_empty());

    // Advancing the final millisecond fires the debounced auto-reload.
    vcx.background_executor
        .advance_clock(Duration::from_millis(1));
    flush_async(&mut vcx);

    let (_p2, gate2) = pop_pending_read(&pending);
    gate2.resolve(Ok(vec![
        fake_file(dir.path(), "alpha.txt"),
        fake_file(dir.path(), "beta.txt"),
        fake_file(dir.path(), "gamma.txt"),
        fake_file(dir.path(), "ignored.md"),
    ]));
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        let app_ref = app.read(cx);
        let table = app_ref.file_table.read(cx);
        assert_eq!(table.delegate().total_entries_len(), 4);
        assert_eq!(table.delegate().entries_len(), 3);
        assert_eq!(table.delegate().filter_query(), "txt");
        assert_eq!(table.selected_row(), Some(1));
        assert_eq!(
            table.delegate().entry(1).map(|e| e.name.as_str()),
            Some("beta.txt")
        );
        assert!(app_ref.inputs.is_file_filter_focused(window, cx));
    });
}

#[gpui_kit::test]
fn auto_reload_coalesces_burst_events_into_single_reload(cx: &mut TestAppContext) {
    let dir = temp_fixture_dir("watch_burst_coalesce");
    let (reader, pending) = manual_directory_reader();
    let (watcher, factory) = FakeWatchHandle::new();
    let (_app, mut vcx) =
        open_test_app_with_watcher(cx, &[dir.path()], Vec::new(), reader, factory);

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(vec![fake_file(dir.path(), "one.txt")]));
    flush_async(&mut vcx);

    // Emit 3 events spaced 100ms apart (< 200ms debounce delay).
    for _ in 0..3 {
        watcher.trigger();
        flush_async(&mut vcx);
        vcx.background_executor
            .advance_clock(Duration::from_millis(100));
        flush_async(&mut vcx);
        assert!(pending.lock().expect("pending lock").is_empty());
    }

    // After another 100ms (total 200ms since last event), exactly one reload fires.
    vcx.background_executor
        .advance_clock(Duration::from_millis(100));
    flush_async(&mut vcx);
    assert_eq!(pending.lock().expect("pending lock").len(), 1);
}

#[gpui_kit::test]
fn auto_reload_fires_at_max_wait_under_continuous_events(cx: &mut TestAppContext) {
    let dir = temp_fixture_dir("watch_max_wait");
    let (reader, pending) = manual_directory_reader();
    let (watcher, factory) = FakeWatchHandle::new();
    let (_app, mut vcx) =
        open_test_app_with_watcher(cx, &[dir.path()], Vec::new(), reader, factory);

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(vec![fake_file(dir.path(), "stream.log")]));
    flush_async(&mut vcx);

    // Continuously emit events every 100ms so the trailing 200ms debounce keeps resetting.
    let step = Duration::from_millis(100);
    let steps = (WATCH_MAX_DEBOUNCE_WAIT.as_millis() / step.as_millis()) as usize;
    for i in 0..steps {
        watcher.trigger();
        flush_async(&mut vcx);
        vcx.background_executor.advance_clock(step);
        flush_async(&mut vcx);
        if i + 1 < steps {
            assert!(
                pending.lock().expect("pending lock").is_empty(),
                "unexpected early reload at step {i}"
            );
        }
    }

    assert_eq!(pending.lock().expect("pending lock").len(), 1);
}

#[gpui_kit::test]
fn switching_tabs_and_navigating_unwatches_old_dir_and_cancels_pending_debounce(
    cx: &mut TestAppContext,
) {
    let dir_a = temp_fixture_dir("watch_switch_a");
    let dir_b = temp_fixture_dir("watch_switch_b");
    let dir_c = dir_b.path().join("child");
    fs::create_dir(&dir_c).expect("failed to create child dir");

    let (reader, pending) = manual_directory_reader();
    let (watcher, factory) = FakeWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_watcher(
        cx,
        &[dir_a.path(), dir_b.path()],
        Vec::new(),
        reader,
        factory,
    );

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(vec![fake_file(dir_a.path(), "a.txt")]));
    flush_async(&mut vcx);

    // Start a debounce on dir_a, then switch to tab 2 (dir_b) before debounce expires.
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor
        .advance_clock(Duration::from_millis(100));
    flush_async(&mut vcx);

    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let tab_b = app.workspaces().tabs()[1].id;
            app.select_tab(tab_b, window, cx);
        });
    });
    flush_async(&mut vcx);

    let (p2, gate2) = pop_pending_read(&pending);
    assert!(paths_equal(&p2, dir_b.path()));
    gate2.resolve(Ok(vec![fake_dir(dir_b.path(), "child")]));
    flush_async(&mut vcx);

    assert!(
        watcher
            .current_watched()
            .as_deref()
            .is_some_and(|p| paths_equal(p, dir_b.path()))
    );
    assert!(
        watcher
            .unwatched_history()
            .iter()
            .any(|p| paths_equal(p, dir_a.path()))
    );

    // Advancing past max-wait must NOT fire the cancelled dir_a debounce.
    vcx.background_executor
        .advance_clock(WATCH_MAX_DEBOUNCE_WAIT);
    flush_async(&mut vcx);
    assert!(pending.lock().expect("pending lock").is_empty());

    // Navigating into `child` unwatches dir_b and watches dir_c.
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.navigate_active(&dir_c, window, cx);
        });
    });
    flush_async(&mut vcx);
    let (p3, gate3) = pop_pending_read(&pending);
    assert!(paths_equal(&p3, &dir_c));
    gate3.resolve(Ok(Vec::new()));
    flush_async(&mut vcx);

    assert!(
        watcher
            .current_watched()
            .as_deref()
            .is_some_and(|p| paths_equal(p, &dir_c))
    );
    assert!(
        watcher
            .unwatched_history()
            .iter()
            .any(|p| paths_equal(p, dir_b.path()))
    );
    assert_eq!(watcher.watched_history().len(), 3);
}

#[gpui_kit::test]
fn watch_event_during_in_flight_load_defers_single_follow_up_reload(cx: &mut TestAppContext) {
    let dir = temp_fixture_dir("watch_in_flight");
    let (reader, pending) = manual_directory_reader();
    let (watcher, factory) = FakeWatchHandle::new();
    let (_app, mut vcx) =
        open_test_app_with_watcher(cx, &[dir.path()], Vec::new(), reader, factory);

    // Initial load is still in flight; trigger multiple watch events while waiting.
    let (_p1, gate1) = pop_pending_read(&pending);
    watcher.trigger();
    flush_async(&mut vcx);
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor
        .advance_clock(WATCH_MAX_DEBOUNCE_WAIT);
    flush_async(&mut vcx);

    // In-flight read must not be cancelled or duplicated while running.
    assert!(pending.lock().expect("pending lock").is_empty());

    // Once the first read resolves, a single debounced follow-up reload is scheduled.
    gate1.resolve(Ok(vec![fake_file(dir.path(), "v1.txt")]));
    flush_async(&mut vcx);
    assert!(pending.lock().expect("pending lock").is_empty());

    vcx.background_executor.advance_clock(WATCH_DEBOUNCE_DELAY);
    flush_async(&mut vcx);
    assert_eq!(pending.lock().expect("pending lock").len(), 1);
}

#[gpui_kit::test]
fn auto_reload_syncs_loaded_folder_tree_children(cx: &mut TestAppContext) {
    let root = temp_fixture_dir("watch_tree_sync");
    let existing_sub = root.path().join("alpha_dir");
    fs::create_dir(&existing_sub).expect("failed to create initial subdir");

    let (reader, pending) = manual_directory_reader();
    let (watcher, factory) = FakeWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_watcher(
        cx,
        &[root.path()],
        vec![root.path().to_path_buf()],
        reader,
        factory,
    );

    let (_p1, gate1) = pop_pending_read(&pending);
    gate1.resolve(Ok(vec![fake_dir(root.path(), "alpha_dir")]));
    flush_async(&mut vcx);

    // Expand the root node in Folders so it is loaded and visible.
    vcx.update(|window, cx| {
        window.click(("folder-tree-toggle", 0usize), cx);
    });
    flush_async(&mut vcx);
    vcx.update(|_window, cx| {
        let nodes = app.read(cx).folder_tree.read(cx).visible_nodes();
        assert_eq!(nodes.len(), 2);
        assert!(paths_equal(&nodes[1].path, &existing_sub));
    });

    // Simulate an external directory creation reported via auto-reload.
    let new_sub = root.path().join("beta_dir");
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor.advance_clock(WATCH_DEBOUNCE_DELAY);
    flush_async(&mut vcx);

    let (_p2, gate2) = pop_pending_read(&pending);
    gate2.resolve(Ok(vec![
        fake_dir(root.path(), "alpha_dir"),
        fake_dir(root.path(), "beta_dir"),
    ]));
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        let nodes = app.read(cx).folder_tree.read(cx).visible_nodes();
        assert_eq!(nodes.len(), 3);
        assert!(paths_equal(&nodes[1].path, &existing_sub));
        assert!(paths_equal(&nodes[2].path, &new_sub));
    });
}

#[gpui_kit::test]
fn auto_reload_unwatches_directory_when_removed_externally(cx: &mut TestAppContext) {
    let parent = temp_fixture_dir("watch_removed_parent");
    let target = parent.path().join("ephemeral");
    fs::create_dir(&target).expect("failed to create ephemeral dir");

    let (watcher, factory) = FakeWatchHandle::new();
    let (app, mut vcx) = open_test_app_with_watcher(
        cx,
        &[target.as_path()],
        Vec::new(),
        default_directory_reader(),
        factory,
    );
    flush_async(&mut vcx);

    assert!(
        watcher
            .current_watched()
            .as_deref()
            .is_some_and(|p| paths_equal(p, &target))
    );

    // Delete the watched directory externally and trigger an auto-reload.
    fs::remove_dir_all(&target).expect("failed to remove target dir");
    watcher.trigger();
    flush_async(&mut vcx);
    vcx.background_executor.advance_clock(WATCH_DEBOUNCE_DELAY);
    flush_async(&mut vcx);

    vcx.update(|_window, cx| {
        assert!(matches!(
            app.read(cx).file_table.read(cx).delegate().load_status(),
            DirectoryLoadStatus::Error(_)
        ));
    });
    assert!(watcher.current_watched().is_none());
    assert!(
        watcher
            .unwatched_history()
            .iter()
            .any(|p| paths_equal(p, &target))
    );
}
