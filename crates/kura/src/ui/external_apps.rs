use super::app::KuraApp;
use super::icons::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{Context, WeakEntity};
use kura_core::external_app::{
    ExternalApp, ExternalAppError, ExternalAppTarget, launch_external_app,
};
use kura_core::model::FileEntry;

pub(super) type ExternalAppLauncher =
    Box<dyn Fn(ExternalApp, &ExternalAppTarget) -> Result<(), ExternalAppError>>;

pub(super) fn default_external_app_launcher() -> ExternalAppLauncher {
    Box::new(launch_external_app)
}

/// Appends the standard external-tool launch items (`Zed`, `Terminal`, `Explorer`) for `target`.
pub(super) fn append_external_app_menu_items(
    menu: PopupMenu,
    target: ExternalAppTarget,
    app: WeakEntity<KuraApp>,
) -> PopupMenu {
    let zed_target = target.clone();
    let zed_app = app.clone();

    let terminal_target = target.clone();
    let terminal_app = app.clone();

    let explorer_label = if target.is_dir() {
        "Open in Explorer (Alt+Shift+E)"
    } else {
        "Reveal in Explorer (Alt+Shift+E)"
    };
    let explorer_target = target;
    let explorer_app = app;

    menu.item(
        PopupMenuItem::new("Open in Zed (Alt+Shift+Z)")
            .icon(IconName::Code)
            .on_click(move |_ev, _window, cx| {
                if let Some(app) = zed_app.upgrade() {
                    app.update(cx, |app, cx| {
                        app.open_in_external_app(ExternalApp::Zed, &zed_target, cx);
                    });
                }
            }),
    )
    .item(
        PopupMenuItem::new("Open in Terminal (Alt+Shift+T)")
            .icon(IconName::SquareTerminal)
            .on_click(move |_ev, _window, cx| {
                if let Some(app) = terminal_app.upgrade() {
                    app.update(cx, |app, cx| {
                        app.open_in_external_app(ExternalApp::Terminal, &terminal_target, cx);
                    });
                }
            }),
    )
    .item(
        PopupMenuItem::new(explorer_label)
            .icon(IconName::FolderOpen)
            .on_click(move |_ev, _window, cx| {
                if let Some(app) = explorer_app.upgrade() {
                    app.update(cx, |app, cx| {
                        app.open_in_external_app(ExternalApp::Explorer, &explorer_target, cx);
                    });
                }
            }),
    )
}

/// Builds the file-list row context menu for `entry`.
pub(super) fn build_entry_context_menu(
    mut menu: PopupMenu,
    entry: &FileEntry,
    app: WeakEntity<KuraApp>,
) -> PopupMenu {
    let open_icon = if entry.is_dir {
        IconName::FolderOpen
    } else {
        IconName::File
    };
    let open_entry = entry.clone();
    let open_app = app.clone();
    menu = menu.item(PopupMenuItem::new("Open").icon(open_icon).on_click(
        move |_ev, window, cx| {
            if let Some(app) = open_app.upgrade() {
                app.update(cx, |app, cx| {
                    app.activate_entry(&open_entry, window, cx);
                });
            }
        },
    ));

    if entry.is_dir {
        let tab_path = entry.path.clone();
        let tab_app = app.clone();
        menu = menu.item(
            PopupMenuItem::new("Open in New Tab")
                .icon(IconName::Plus)
                .on_click(move |_ev, window, cx| {
                    if let Some(app) = tab_app.upgrade() {
                        app.update(cx, |app, cx| {
                            app.open_or_focus_path(&tab_path, window, cx);
                        });
                    }
                }),
        );
    }

    menu = menu.separator();
    append_external_app_menu_items(menu, ExternalAppTarget::from_entry(entry), app)
}

impl KuraApp {
    /// Launches an external developer tool for `target` and surfaces failures in the error banner.
    pub(super) fn open_in_external_app(
        &mut self,
        app: ExternalApp,
        target: &ExternalAppTarget,
        cx: &mut Context<Self>,
    ) {
        match self.run_external_app_launcher(app, target) {
            Ok(()) => {
                tracing::debug!(
                    app = app.display_name(),
                    path = %target.path().display(),
                    is_dir = target.is_dir(),
                    "Launched external application"
                );
                self.clear_external_app_error(cx);
            }
            Err(err) => {
                if err.is_not_found() {
                    tracing::warn!(
                        app = app.display_name(),
                        path = %target.path().display(),
                        error = %err,
                        "External application not found"
                    );
                } else {
                    tracing::error!(
                        app = app.display_name(),
                        path = %target.path().display(),
                        error = %err,
                        "Failed to launch external application"
                    );
                }
                self.set_external_app_error(&err, cx);
            }
        }
    }

    /// Launches `app` for the currently selected file-list row, falling back to the active folder.
    pub(super) fn open_active_target_in_external_app(
        &mut self,
        app: ExternalApp,
        cx: &mut Context<Self>,
    ) {
        let selected_entry = {
            let table = self.file_table.read(cx);
            table
                .selected_row()
                .and_then(|row_ix| table.delegate().entry(row_ix))
                .cloned()
        };

        let target = if let Some(entry) = selected_entry {
            ExternalAppTarget::from_entry(&entry)
        } else if let Some(active_tab) = self.workspaces().active_tab() {
            ExternalAppTarget::directory(active_tab.current_path.clone())
        } else {
            return;
        };

        self.open_in_external_app(app, &target, cx);
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{
        flush_async, open_test_app_with_external_apps, temp_fixture_dir,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, Pixels, Point, TestAppContext, VisualTestContext, px};
    use kura_core::external_app::{ExternalApp, ExternalAppError};
    use kura_core::path::paths_equal;
    use std::fs;

    fn right_click_point(vcx: &mut VisualTestContext, point: Point<Pixels>) {
        vcx.update(|window, cx| {
            window.pointer_down(point, MouseButton::Right, cx);
            window.pointer_up(point, MouseButton::Right, cx);
            window.render_frame(cx);
        });
    }

    fn click_popup_menu_item(vcx: &mut VisualTestContext, label: &str) {
        vcx.update(|window, cx| {
            assert!(window.find("popup-menu").visible(), "popup-menu not open");
            let item = window.within("popup-menu").find_by_label(label);
            assert!(item.visible(), "menu item `{label}` not visible");
            let center = item.bounds().center();
            window.pointer_down(center, MouseButton::Left, cx);
            window.pointer_up(center, MouseButton::Left, cx);
        });
        flush_async(vcx);
    }

    #[gpui_kit::test]
    fn file_row_context_menu_launches_external_apps_and_open(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("ext_file_menu");
        let file_path = dir.path().join("notes.txt");
        fs::write(&file_path, "hello").expect("write file");

        let (_app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| Ok(()));

        let row_center = vcx.update(|window, _cx| {
            let row = window.find(("file-row", 0usize));
            assert!(row.visible());
            row.bounds().center()
        });

        right_click_point(&mut vcx, row_center);
        vcx.update(|window, _cx| {
            assert!(window.find("popup-menu").visible());
            assert!(
                window
                    .within("popup-menu")
                    .try_find_by_label("Open in New Tab")
                    .is_none(),
                "files should not show Open in New Tab"
            );
        });
        click_popup_menu_item(&mut vcx, "Open in Zed (Alt+Shift+Z)");

        right_click_point(&mut vcx, row_center);
        click_popup_menu_item(&mut vcx, "Open in Terminal (Alt+Shift+T)");

        right_click_point(&mut vcx, row_center);
        click_popup_menu_item(&mut vcx, "Reveal in Explorer (Alt+Shift+E)");

        right_click_point(&mut vcx, row_center);
        click_popup_menu_item(&mut vcx, "Open");

        let recorded = launched.borrow();
        assert_eq!(recorded.len(), 3);
        assert_eq!(recorded[0].0, ExternalApp::Zed);
        assert!(!recorded[0].1.is_dir());
        assert!(paths_equal(recorded[0].1.path(), &file_path));

        assert_eq!(recorded[1].0, ExternalApp::Terminal);
        assert!(!recorded[1].1.is_dir());
        assert!(paths_equal(
            &recorded[1].1.terminal_working_dir(),
            dir.path()
        ));

        assert_eq!(recorded[2].0, ExternalApp::Explorer);
        assert!(!recorded[2].1.is_dir());
        assert!(paths_equal(recorded[2].1.path(), &file_path));

        let opened = opened_files.borrow();
        assert_eq!(opened.len(), 1);
        assert!(paths_equal(&opened[0], &file_path));
    }

    #[gpui_kit::test]
    fn right_click_on_unselected_row_updates_selection_and_targets_clicked_row(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("ext_right_click_select");
        let alpha = dir.path().join("alpha.txt");
        let beta = dir.path().join("beta.txt");
        let gamma = dir.path().join("gamma.txt");
        fs::write(&alpha, "a").expect("write alpha");
        fs::write(&beta, "b").expect("write beta");
        fs::write(&gamma, "c").expect("write gamma");

        let (app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| Ok(()));

        let (row0_center, row1_center, row2_center) = vcx.update(|window, _cx| {
            let r0 = window.find(("file-row", 0usize));
            let r1 = window.find(("file-row", 1usize));
            let r2 = window.find(("file-row", 2usize));
            assert!(r0.visible() && r1.visible() && r2.visible());
            (
                r0.bounds().center(),
                r1.bounds().center(),
                r2.bounds().center(),
            )
        });

        // Case 1: No row selected yet -> right-clicking row 2 selects row 2 and opens gamma.txt.
        vcx.update(|_window, cx| {
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);
        });
        right_click_point(&mut vcx, row2_center);
        vcx.update(|_window, cx| {
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(2));
        });
        click_popup_menu_item(&mut vcx, "Open in Zed (Alt+Shift+Z)");

        // Case 2: Left-click row 0, then right-click row 1 without left-clicking it ->
        // selection must move to row 1 and open beta.txt (not alpha.txt).
        vcx.update(|window, cx| {
            window.pointer_down(row0_center, MouseButton::Left, cx);
            window.pointer_up(row0_center, MouseButton::Left, cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
        });

        right_click_point(&mut vcx, row1_center);
        vcx.update(|_window, cx| {
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(1));
        });
        click_popup_menu_item(&mut vcx, "Open in Zed (Alt+Shift+Z)");

        let recorded = launched.borrow();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].0, ExternalApp::Zed);
        assert!(paths_equal(recorded[0].1.path(), &gamma));
        assert_eq!(recorded[1].0, ExternalApp::Zed);
        assert!(paths_equal(recorded[1].1.path(), &beta));
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn folder_row_context_menu_supports_open_new_tab_and_external_apps(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("ext_folder_menu");
        let subdir = dir.path().join("alpha");
        fs::create_dir(&subdir).expect("create subdir");

        let (app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| Ok(()));

        let row_center = vcx.update(|window, _cx| {
            let row = window.find(("file-row", 0usize));
            assert!(row.visible());
            row.bounds().center()
        });

        right_click_point(&mut vcx, row_center);
        click_popup_menu_item(&mut vcx, "Open in Explorer (Alt+Shift+E)");

        {
            let recorded = launched.borrow();
            assert_eq!(recorded.len(), 1);
            assert_eq!(recorded[0].0, ExternalApp::Explorer);
            assert!(recorded[0].1.is_dir());
            assert!(paths_equal(recorded[0].1.path(), &subdir));
        }

        // Open in New Tab opens a second tab focused on `subdir`.
        right_click_point(&mut vcx, row_center);
        click_popup_menu_item(&mut vcx, "Open in New Tab");
        vcx.update(|_window, cx| {
            let ws = app.read(cx).workspaces();
            assert_eq!(ws.tab_count(), 2);
            assert!(paths_equal(
                &ws.active_tab().expect("active tab").current_path,
                &subdir
            ));
        });

        // Switch back to the first tab and use Open from the folder row context menu.
        let first_tab_id = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[0].id);
        vcx.update(|window, cx| {
            app.update(cx, |app, cx| app.select_tab(first_tab_id, window, cx));
        });
        flush_async(&mut vcx);

        right_click_point(&mut vcx, row_center);
        click_popup_menu_item(&mut vcx, "Open");
        vcx.update(|_window, cx| {
            let ws = app.read(cx).workspaces();
            assert!(paths_equal(
                &ws.active_tab().expect("active tab").current_path,
                &subdir
            ));
        });
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn empty_area_context_menu_targets_active_directory(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("ext_empty_area");

        let (_app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| Ok(()));

        let area_point = vcx.update(|window, _cx| {
            let area = window.find("file-list-area");
            assert!(area.visible());
            let bounds = area.bounds();
            Point {
                x: bounds.origin.x + px(120.0),
                y: bounds.origin.y + px(160.0),
            }
        });

        right_click_point(&mut vcx, area_point);
        click_popup_menu_item(&mut vcx, "Open in Terminal (Alt+Shift+T)");

        let recorded = launched.borrow();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, ExternalApp::Terminal);
        assert!(recorded[0].1.is_dir());
        assert!(paths_equal(recorded[0].1.path(), dir.path()));
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn toolbar_open_in_menu_always_targets_active_directory_even_when_file_selected(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("ext_toolbar");
        let file_path = dir.path().join("readme.md");
        fs::write(&file_path, "# hi").expect("write file");

        let (app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| Ok(()));

        // Select the file row first.
        vcx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.file_table.update(cx, |table, cx| {
                    table.set_selected_row(0, cx);
                });
            });
            window.render_frame(cx);
        });

        vcx.update(|window, cx| {
            window.click("toolbar-file-ops", cx);
            window.render_frame(cx);
        });
        click_popup_menu_item(&mut vcx, "Open in Zed (Alt+Shift+Z)");

        let recorded = launched.borrow();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, ExternalApp::Zed);
        assert!(recorded[0].1.is_dir());
        assert!(paths_equal(recorded[0].1.path(), dir.path()));
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn keyboard_shortcuts_use_selected_entry_or_active_dir_and_ignore_inputs(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("ext_shortcuts");
        let file_path = dir.path().join("app.rs");
        fs::write(&file_path, "fn main() {}").expect("write file");

        let (app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| Ok(()));

        // No selection -> targets active directory.
        vcx.simulate_keystrokes("alt-shift-z");
        vcx.simulate_keystrokes("alt-shift-t");
        vcx.simulate_keystrokes("alt-shift-e");
        flush_async(&mut vcx);

        {
            let recorded = launched.borrow();
            assert_eq!(recorded.len(), 3);
            assert_eq!(recorded[0].0, ExternalApp::Zed);
            assert!(recorded[0].1.is_dir());
            assert!(paths_equal(recorded[0].1.path(), dir.path()));
            assert_eq!(recorded[1].0, ExternalApp::Terminal);
            assert!(recorded[1].1.is_dir());
            assert_eq!(recorded[2].0, ExternalApp::Explorer);
            assert!(recorded[2].1.is_dir());
        }

        // Select the file row -> targets the selected file.
        vcx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.file_table.update(cx, |table, cx| {
                    table.set_selected_row(0, cx);
                });
            });
            window.render_frame(cx);
        });
        vcx.simulate_keystrokes("alt-shift-z");
        flush_async(&mut vcx);

        {
            let recorded = launched.borrow();
            assert_eq!(recorded.len(), 4);
            assert_eq!(recorded[3].0, ExternalApp::Zed);
            assert!(!recorded[3].1.is_dir());
            assert!(paths_equal(recorded[3].1.path(), &file_path));
        }

        // Focus address bar input -> shortcuts must not fire while typing in Input.
        vcx.simulate_keystrokes("ctrl-l");
        flush_async(&mut vcx);
        vcx.simulate_keystrokes("alt-shift-z");
        flush_async(&mut vcx);
        assert_eq!(launched.borrow().len(), 4);
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn missing_external_app_shows_dismissible_error_banner_and_clears_on_success(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("ext_error_banner");

        let (app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |ext_app, _| {
                if ext_app == ExternalApp::Zed {
                    Err(ExternalAppError::NotFound {
                        app: ExternalApp::Zed,
                        detail:
                            "Zed was not found. Make sure Zed is installed or available in PATH."
                                .to_string(),
                    })
                } else {
                    Ok(())
                }
            });

        vcx.simulate_keystrokes("alt-shift-z");
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.find("app-error-banner").visible());
            assert!(
                app.read(cx)
                    .error_banner()
                    .is_some_and(|msg| msg.contains("Zed was not found"))
            );
            window.click("app-error-dismiss", cx);
            window.render_frame(cx);
            assert!(window.try_find("app-error-banner").is_none());
            assert!(app.read(cx).error_banner().is_none());
        });

        // Trigger error again, then verify a subsequent successful launch clears it.
        vcx.simulate_keystrokes("alt-shift-z");
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(window.find("app-error-banner").visible());
            assert!(app.read(cx).error_banner().is_some());
        });

        vcx.simulate_keystrokes("alt-shift-e");
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(window.try_find("app-error-banner").is_none());
            assert!(app.read(cx).error_banner().is_none());
        });
        assert_eq!(launched.borrow().len(), 3);
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn spawn_failure_shows_error_banner_and_recovers_on_success(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("ext_spawn_failure");

        let (app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |ext_app, _| {
                if ext_app == ExternalApp::Terminal {
                    Err(ExternalAppError::SpawnFailed {
                        app: ExternalApp::Terminal,
                        message: "access denied".to_string(),
                    })
                } else {
                    Ok(())
                }
            });

        vcx.simulate_keystrokes("alt-shift-t");
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.find("app-error-banner").visible());
            assert_eq!(
                app.read(cx).error_banner(),
                Some("Failed to launch Terminal: access denied")
            );
        });

        vcx.simulate_keystrokes("alt-shift-e");
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.try_find("app-error-banner").is_none());
            assert!(app.read(cx).error_banner().is_none());
        });
        assert_eq!(launched.borrow().len(), 2);
        assert!(opened_files.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn renders_open_in_menu_and_error_banner_in_light_and_dark_themes(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("ext_themes");

        let (_app, opened_files, launched, mut vcx) =
            open_test_app_with_external_apps(cx, &[dir.path()], |_, _| {
                Err(ExternalAppError::NotFound {
                    app: ExternalApp::Zed,
                    detail: "Zed was not found.".to_string(),
                })
            });

        vcx.simulate_keystrokes("alt-shift-z");
        flush_async(&mut vcx);

        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            vcx.update(|window, cx| {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("app-error-banner").visible());
                window.click("toolbar-file-ops", cx);
                window.render_frame(cx);
                assert!(window.find("popup-menu").visible());
            });
            vcx.simulate_keystrokes("escape");
            flush_async(&mut vcx);
        }

        assert_eq!(launched.borrow().len(), 1);
        assert!(opened_files.borrow().is_empty());
    }
}
