use super::KuraApp;
use crate::ui::test_helpers::{temp_fixture_dir, workspace_from_paths};
use gpui_kit::base::Root;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, px, size};
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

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
    visual_cx.update(|window, cx| window.render_frame(cx));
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
