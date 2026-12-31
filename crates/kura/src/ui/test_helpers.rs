use super::app::{DriveLister, KuraApp};
use super::dir_loader::DirectoryReader;
use super::drive_watcher::DriveWatcherFactory;
use super::external_apps::ExternalAppLauncher;
use super::file_icons::IconBatchResolver;
use super::file_ops::FileTrasher;
use gpui_kit::base::Root;
use gpui_kit::{
    AppContext as _, Entity, Pixels, Size, TestAppContext, VisualTestContext, px, size,
};
use kura_core::clipboard::FileClipboard;
use kura_core::external_app::{ExternalApp, ExternalAppError, ExternalAppTarget};
use kura_core::path::display_name_for_path;
use kura_core::session::{DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData};
use kura_core::sidebar::SidebarState;
use kura_core::workspace::WorkspaceManager;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use tempfile::TempDir;

pub(super) type SavedSessions = Rc<RefCell<Vec<SessionData>>>;
pub(super) type OpenedFiles = Rc<RefCell<Vec<PathBuf>>>;
pub(super) type LaunchedExternalApps = Rc<RefCell<Vec<(ExternalApp, ExternalAppTarget)>>>;

/// Creates an isolated temporary fixture directory whose basename includes `name`.
pub(super) fn temp_fixture_dir(name: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("kura_ui_test_{name}_"))
        .tempdir()
        .expect("failed to create temp fixture dir")
}

pub(super) fn workspace_from_paths(bookmarks: &[&Path], tabs: &[&Path]) -> WorkspaceManager {
    let bookmarks = bookmarks.iter().map(|p| p.to_path_buf()).collect();
    let tabs = tabs
        .iter()
        .map(|path| PersistedTab {
            title: display_name_for_path(path),
            current_path: path.to_path_buf(),
        })
        .collect();
    WorkspaceManager::from_session(SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks,
            tabs,
            active_index: 0,
        }],
        active_workspace_index: 0,
        sidebar: SidebarState::default(),
    })
}

/// Flushes all ready background/foreground async tasks and renders one frame.
pub(super) fn flush_async(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(gpui_kit::test::TestWindowExt::render_frame);
}

pub(super) fn open_test_app_with_reader(
    cx: &mut TestAppContext,
    paths: &[&Path],
    directory_reader: DirectoryReader,
) -> (Entity<KuraApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx
            .new(|cx| KuraApp::new_for_test_with_reader(workspaces, directory_reader, window, cx));
        *app_slot_for_closure.borrow_mut() = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = app_slot.borrow_mut().take().expect("missing KuraApp view");
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    visual_cx.update(gpui_kit::test::TestWindowExt::render_frame);
    (view, visual_cx)
}

pub(super) fn open_test_app_with_icon_resolver(
    cx: &mut TestAppContext,
    paths: &[&Path],
    icon_resolver: IconBatchResolver,
) -> (Entity<KuraApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_icon_resolver(workspaces, icon_resolver, window, cx)
        });
        *app_slot_for_closure.borrow_mut() = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = app_slot.borrow_mut().take().expect("missing KuraApp view");
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    flush_async(&mut visual_cx);
    (view, visual_cx)
}

pub(super) fn open_test_app(
    cx: &mut TestAppContext,
    paths: &[&Path],
) -> (Entity<KuraApp>, OpenedFiles, VisualTestContext) {
    open_test_app_with_options(cx, paths, size(px(1180.0), px(760.0)), false)
}

pub(super) fn open_test_app_with_options(
    cx: &mut TestAppContext,
    paths: &[&Path],
    window_size: Size<Pixels>,
    fail_file_open: bool,
) -> (Entity<KuraApp>, OpenedFiles, VisualTestContext) {
    cx.update(gpui_kit::init);
    let opened_files: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_files_for_closure = Rc::clone(&opened_files);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(window_size, move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test(
                workspaces,
                Box::new(move |path| {
                    opened_files_for_closure
                        .borrow_mut()
                        .push(path.to_path_buf());
                    if fail_file_open {
                        Err(std::io::Error::other("simulated file open error"))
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
    (view, opened_files, visual_cx)
}

pub(super) fn open_test_app_with_workspace(
    cx: &mut TestAppContext,
    workspaces: WorkspaceManager,
) -> (
    Entity<KuraApp>,
    SavedSessions,
    OpenedFiles,
    VisualTestContext,
) {
    cx.update(gpui_kit::init);
    let saved_sessions: Rc<RefCell<Vec<SessionData>>> = Rc::new(RefCell::new(Vec::new()));
    let saved_sessions_for_closure = Rc::clone(&saved_sessions);
    let opened_files: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_files_for_closure = Rc::clone(&opened_files);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_saver(
                workspaces,
                Box::new(move |session| {
                    saved_sessions_for_closure
                        .borrow_mut()
                        .push(session.clone());
                    Ok(())
                }),
                Box::new(move |path| {
                    opened_files_for_closure
                        .borrow_mut()
                        .push(path.to_path_buf());
                    Ok(())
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
    (view, saved_sessions, opened_files, visual_cx)
}

pub(super) fn open_test_app_with_session(
    cx: &mut TestAppContext,
    session: SessionData,
    drives: Vec<PathBuf>,
) -> (
    Entity<KuraApp>,
    SavedSessions,
    OpenedFiles,
    VisualTestContext,
) {
    open_test_app_with_session_and_size(cx, session, drives, size(px(1180.0), px(760.0)))
}

pub(super) fn open_test_app_with_session_and_size(
    cx: &mut TestAppContext,
    session: SessionData,
    drives: Vec<PathBuf>,
    window_size: Size<Pixels>,
) -> (
    Entity<KuraApp>,
    SavedSessions,
    OpenedFiles,
    VisualTestContext,
) {
    cx.update(gpui_kit::init);
    let saved_sessions: Rc<RefCell<Vec<SessionData>>> = Rc::new(RefCell::new(Vec::new()));
    let saved_sessions_for_closure = Rc::clone(&saved_sessions);
    let opened_files: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_files_for_closure = Rc::clone(&opened_files);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(window_size, move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_session(
                session,
                drives,
                Box::new(move |saved| {
                    saved_sessions_for_closure.borrow_mut().push(saved.clone());
                    Ok(())
                }),
                Box::new(move |path| {
                    opened_files_for_closure
                        .borrow_mut()
                        .push(path.to_path_buf());
                    Ok(())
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
    (view, saved_sessions, opened_files, visual_cx)
}

pub(super) fn open_test_app_with_drive_lister(
    cx: &mut TestAppContext,
    session: SessionData,
    drive_lister: DriveLister,
    directory_reader: DirectoryReader,
) -> (Entity<KuraApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_drive_lister(
                session,
                drive_lister,
                directory_reader,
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
    (view, visual_cx)
}

pub(super) fn open_test_app_with_drive_watcher(
    cx: &mut TestAppContext,
    session: SessionData,
    drive_lister: DriveLister,
    drive_watcher_factory: DriveWatcherFactory,
    directory_reader: DirectoryReader,
) -> (Entity<KuraApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_drive_watcher(
                session,
                drive_lister,
                drive_watcher_factory,
                directory_reader,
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
    (view, visual_cx)
}

pub(super) fn open_test_app_with_file_ops(
    cx: &mut TestAppContext,
    paths: &[&Path],
    window_size: Size<Pixels>,
    clipboard: Arc<dyn FileClipboard>,
    trasher: FileTrasher,
) -> (Entity<KuraApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let window = cx.open_window(window_size, move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_file_ops(workspaces, clipboard, trasher, window, cx)
        });
        *app_slot_for_closure.borrow_mut() = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = app_slot.borrow_mut().take().expect("missing KuraApp view");
    let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
    flush_async(&mut visual_cx);
    (view, visual_cx)
}

pub(super) fn open_test_app_with_external_apps(
    cx: &mut TestAppContext,
    paths: &[&Path],
    launcher: impl Fn(ExternalApp, &ExternalAppTarget) -> Result<(), ExternalAppError> + 'static,
) -> (
    Entity<KuraApp>,
    OpenedFiles,
    LaunchedExternalApps,
    VisualTestContext,
) {
    cx.update(gpui_kit::init);
    let opened_files: OpenedFiles = Rc::new(RefCell::new(Vec::new()));
    let opened_files_for_closure = Rc::clone(&opened_files);
    let launched: LaunchedExternalApps = Rc::new(RefCell::new(Vec::new()));
    let launched_for_closure = Rc::clone(&launched);
    let workspaces = workspace_from_paths(&[], paths);
    let app_slot: Rc<RefCell<Option<Entity<KuraApp>>>> = Rc::new(RefCell::new(None));
    let app_slot_for_closure = Rc::clone(&app_slot);

    let wrapped_launcher: ExternalAppLauncher = Box::new(move |app, target| {
        launched_for_closure
            .borrow_mut()
            .push((app, target.clone()));
        launcher(app, target)
    });

    let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
        let view = cx.new(|cx| {
            KuraApp::new_for_test_with_external_apps(
                workspaces,
                Box::new(move |path| {
                    opened_files_for_closure
                        .borrow_mut()
                        .push(path.to_path_buf());
                    Ok(())
                }),
                wrapped_launcher,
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
    (view, opened_files, launched, visual_cx)
}
