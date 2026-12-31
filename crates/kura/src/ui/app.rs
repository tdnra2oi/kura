use super::dir_loader::{
    DirectoryLoader, DirectoryReader, LOADING_INDICATOR_DELAY, default_directory_reader,
};
#[cfg(test)]
use super::dir_watcher::noop_watcher_factory;
use super::dir_watcher::{DirectoryWatcher, WatcherFactory, default_watcher_factory};
#[cfg(test)]
use super::drive_watcher::noop_drive_watcher_factory;
use super::drive_watcher::{DriveWatcher, DriveWatcherFactory, default_drive_watcher_factory};
use super::external_apps::{ExternalAppLauncher, default_external_app_launcher};
#[cfg(test)]
use super::file_icons::noop_icon_resolver;
use super::file_icons::{IconBatchResolver, default_icon_resolver};
use super::file_list::{
    DirectoryLoadStatus, FileTableDelegate, TabFileViewState, TabViewStateStore,
    apply_file_table_view_state, capture_file_table_view_state, select_and_scroll_to_path,
};
use super::file_ops::{
    EntryRenameEditor, FileOpController, FileTrasher, default_file_clipboard, default_file_trasher,
};
use super::folder_tree::{FolderTreeEvent, FolderTreePanel};
use super::icons::{IconName, ui_icon};
use super::shortcuts::APP_KEY_CONTEXT;
use super::sidebar::{SidebarResizeState, SidebarScrollHandles, SidebarSectionDrag};
use super::theme::error_banner_dismiss_button;
use super::transient_inputs::TransientInputs;
use gpui_kit::component::table::{TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, Size, Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AppContext, Context, DragMoveEvent, Entity, FocusHandle, IntoElement, MouseButton, Render,
    ScrollHandle, Subscription, TestSupportExt as _, Window, div,
};
use kura_core::clipboard::FileClipboard;
#[cfg(test)]
use kura_core::clipboard::InMemoryClipboard;
use kura_core::external_app::{ExternalApp, ExternalAppError, ExternalAppTarget};
#[cfg(test)]
use kura_core::fs::TrashOutcome;
use kura_core::fs::available_drives;
use kura_core::model::{FileEntry, TabId, WorkspaceId};
use kura_core::path::paths_equal;
use kura_core::quick_switcher::QuickSwitcherTarget;
use kura_core::session::{SessionData, default_initial_path, load_session, save_session};
use kura_core::sidebar::{ResizableSidebarSection, SidebarSection, SidebarState};
use kura_core::workspace::WorkspaceManager;
use std::path::{Path, PathBuf};
use std::sync::Arc;

type SessionSaver = Box<dyn Fn(&SessionData) -> Result<(), String>>;
type FileOpener = Box<dyn Fn(&Path) -> std::io::Result<()>>;
pub(super) type DriveLister = Box<dyn Fn() -> Vec<PathBuf>>;

#[cfg(test)]
fn static_drive_lister(drives: Vec<PathBuf>) -> DriveLister {
    Box::new(move || drives.clone())
}

#[cfg(test)]
fn test_file_clipboard() -> Arc<dyn FileClipboard> {
    Arc::new(InMemoryClipboard::new())
}

#[cfg(test)]
fn noop_file_trasher() -> FileTrasher {
    Arc::new(|_| Ok(TrashOutcome::Trashed))
}

#[cfg(test)]
fn noop_external_app_launcher() -> ExternalAppLauncher {
    Box::new(|_, _| Ok(()))
}

struct AppDependencies {
    directory_reader: DirectoryReader,
    watcher_factory: WatcherFactory,
    drive_watcher_factory: DriveWatcherFactory,
    drive_lister: DriveLister,
    session_saver: SessionSaver,
    file_opener: FileOpener,
    external_app_launcher: ExternalAppLauncher,
    file_clipboard: Arc<dyn FileClipboard>,
    file_trasher: FileTrasher,
    icon_resolver: IconBatchResolver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileListReloadMode {
    /// Reset selection and scroll to origin (startup and in-tab folder navigation).
    Reset,
    /// Restore the active tab's saved view state, or reset when none is recorded.
    RestoreTab,
    /// Capture live view state before reloading and restore it by path/offset (manual Refresh).
    RefreshInPlace,
    /// Watcher-triggered background reload: preserves live view state, filter, focus, and tab-bar scroll.
    AutoRefresh,
    /// Post-file-operation reload: reloads in place, selects the created/renamed path, and scrolls it into view.
    SelectPath,
}

impl FileListReloadMode {
    fn is_in_place(self) -> bool {
        matches!(
            self,
            Self::RefreshInPlace | Self::AutoRefresh | Self::SelectPath
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppErrorKind {
    SessionSave,
    FileOpen,
    FileOp,
    ExternalApp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AppError {
    kind: AppErrorKind,
    message: String,
}

impl AppError {
    fn session_save(err: &str) -> Self {
        Self {
            kind: AppErrorKind::SessionSave,
            message: format!("Failed to save session: {err}"),
        }
    }

    fn file_open(name: &str, err: &std::io::Error) -> Self {
        Self {
            kind: AppErrorKind::FileOpen,
            message: format!("Failed to open \"{name}\": {err}"),
        }
    }

    fn file_op(message: String) -> Self {
        Self {
            kind: AppErrorKind::FileOp,
            message,
        }
    }

    fn external_app(err: &ExternalAppError) -> Self {
        Self {
            kind: AppErrorKind::ExternalApp,
            message: err.to_string(),
        }
    }
}

/// Root GPUI view for Kura's single-window tabbed file explorer.
pub struct KuraApp {
    workspaces: WorkspaceManager,
    pub(super) inputs: TransientInputs,
    pub(super) file_ops: FileOpController,
    pub(super) sidebar: SidebarState,
    pub(super) sidebar_scroll: SidebarScrollHandles,
    pub(super) sidebar_resize: SidebarResizeState,
    pub(super) tab_bar_scroll: ScrollHandle,
    pub(super) tab_view_states: TabViewStateStore,
    pub(super) file_table: Entity<TableState<FileTableDelegate>>,
    pub(super) folder_tree: Entity<FolderTreePanel>,
    pub(super) drives: Vec<PathBuf>,
    dir_loader: DirectoryLoader,
    dir_watcher: DirectoryWatcher,
    drive_watcher: DriveWatcher,
    drive_lister: DriveLister,
    error_banner: Option<AppError>,
    focus_handle: FocusHandle,
    session_saver: SessionSaver,
    file_opener: FileOpener,
    external_app_launcher: ExternalAppLauncher,
    _appearance_subscription: Subscription,
    _file_table_subscription: Subscription,
    _folder_tree_subscription: Subscription,
}

impl KuraApp {
    /// Initializes Kura by restoring the saved multi-workspace session and loading the active folder.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = load_session();
        let sidebar = session.sidebar.clone();
        let workspaces = WorkspaceManager::from_session(session);
        Self::init_with(
            workspaces,
            sidebar,
            AppDependencies {
                directory_reader: default_directory_reader(),
                watcher_factory: default_watcher_factory(),
                drive_watcher_factory: default_drive_watcher_factory(),
                drive_lister: Box::new(available_drives),
                session_saver: Box::new(save_session),
                file_opener: Box::new(|path| open::that(path)),
                external_app_launcher: default_external_app_launcher(),
                file_clipboard: default_file_clipboard(),
                file_trasher: default_file_trasher(),
                icon_resolver: default_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test(
        workspaces: WorkspaceManager,
        file_opener: FileOpener,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_for_test_with_saver(workspaces, Box::new(|_| Ok(())), file_opener, window, cx)
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_external_apps(
        workspaces: WorkspaceManager,
        file_opener: FileOpener,
        external_app_launcher: ExternalAppLauncher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_with(
            workspaces,
            SidebarState::default(),
            AppDependencies {
                directory_reader: default_directory_reader(),
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(Vec::new()),
                session_saver: Box::new(|_| Ok(())),
                file_opener,
                external_app_launcher,
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_file_ops(
        workspaces: WorkspaceManager,
        file_clipboard: Arc<dyn FileClipboard>,
        file_trasher: FileTrasher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_with(
            workspaces,
            SidebarState::default(),
            AppDependencies {
                directory_reader: default_directory_reader(),
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(Vec::new()),
                session_saver: Box::new(|_| Ok(())),
                file_opener: Box::new(|_| Ok(())),
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard,
                file_trasher,
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_saver(
        workspaces: WorkspaceManager,
        session_saver: SessionSaver,
        file_opener: FileOpener,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_with(
            workspaces,
            SidebarState::default(),
            AppDependencies {
                directory_reader: default_directory_reader(),
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(Vec::new()),
                session_saver,
                file_opener,
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_session(
        session: SessionData,
        drives: Vec<PathBuf>,
        session_saver: SessionSaver,
        file_opener: FileOpener,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sidebar = session.sidebar.clone();
        let workspaces = WorkspaceManager::from_session(session);
        Self::init_with(
            workspaces,
            sidebar,
            AppDependencies {
                directory_reader: default_directory_reader(),
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(drives),
                session_saver,
                file_opener,
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_drive_lister(
        session: SessionData,
        drive_lister: DriveLister,
        directory_reader: DirectoryReader,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sidebar = session.sidebar.clone();
        let workspaces = WorkspaceManager::from_session(session);
        Self::init_with(
            workspaces,
            sidebar,
            AppDependencies {
                directory_reader,
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister,
                session_saver: Box::new(|_| Ok(())),
                file_opener: Box::new(|_| Ok(())),
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_drive_watcher(
        session: SessionData,
        drive_lister: DriveLister,
        drive_watcher_factory: DriveWatcherFactory,
        directory_reader: DirectoryReader,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sidebar = session.sidebar.clone();
        let workspaces = WorkspaceManager::from_session(session);
        Self::init_with(
            workspaces,
            sidebar,
            AppDependencies {
                directory_reader,
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory,
                drive_lister,
                session_saver: Box::new(|_| Ok(())),
                file_opener: Box::new(|_| Ok(())),
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_reader(
        workspaces: WorkspaceManager,
        directory_reader: DirectoryReader,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_with(
            workspaces,
            SidebarState::default(),
            AppDependencies {
                directory_reader,
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(Vec::new()),
                session_saver: Box::new(|_| Ok(())),
                file_opener: Box::new(|_| Ok(())),
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_watcher(
        workspaces: WorkspaceManager,
        drives: Vec<PathBuf>,
        directory_reader: DirectoryReader,
        watcher_factory: WatcherFactory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_with(
            workspaces,
            SidebarState::default(),
            AppDependencies {
                directory_reader,
                watcher_factory,
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(drives),
                session_saver: Box::new(|_| Ok(())),
                file_opener: Box::new(|_| Ok(())),
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver: noop_icon_resolver(),
            },
            window,
            cx,
        )
    }

    #[cfg(test)]
    pub(super) fn new_for_test_with_icon_resolver(
        workspaces: WorkspaceManager,
        icon_resolver: IconBatchResolver,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::init_with(
            workspaces,
            SidebarState::default(),
            AppDependencies {
                directory_reader: default_directory_reader(),
                watcher_factory: noop_watcher_factory(),
                drive_watcher_factory: noop_drive_watcher_factory(),
                drive_lister: static_drive_lister(Vec::new()),
                session_saver: Box::new(|_| Ok(())),
                file_opener: Box::new(|_| Ok(())),
                external_app_launcher: noop_external_app_launcher(),
                file_clipboard: test_file_clipboard(),
                file_trasher: noop_file_trasher(),
                icon_resolver,
            },
            window,
            cx,
        )
    }

    /// Returns read-only access to the multi-workspace domain state.
    pub(super) fn workspaces(&self) -> &WorkspaceManager {
        &self.workspaces
    }

    #[cfg(test)]
    pub(super) fn error_banner(&self) -> Option<&str> {
        self.error_banner.as_ref().map(|err| err.message.as_str())
    }

    pub(super) fn rename_workspace_value(&mut self, id: WorkspaceId, next_name: &str) -> bool {
        self.workspaces.rename_workspace(id, next_name)
    }

    pub(super) fn navigate_active(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_navigation_command(window, cx, |workspaces| workspaces.navigate_active(path));
    }

    pub(super) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_navigation_command(window, cx, WorkspaceManager::go_back);
    }

    pub(super) fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_navigation_command(window, cx, WorkspaceManager::go_forward);
    }

    pub(super) fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_navigation_command(window, cx, WorkspaceManager::go_up);
    }

    pub(super) fn refresh_drives(&mut self, cx: &mut Context<Self>) {
        if !self.sync_drives_from_lister(cx) {
            return;
        }
        if self.sidebar.is_visible(SidebarSection::Folders) {
            self.sync_folder_tree_to_active_tab(cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_active_directory(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dir_watcher.cancel_pending_reload();
        self.sync_directory_watcher();
        self.sync_drives_from_lister(cx);
        self.reload_active_file_table_inner(FileListReloadMode::RefreshInPlace, None, None, cx);
        if self.sidebar.is_visible(SidebarSection::Folders) {
            let active_path = self
                .workspaces
                .active_tab()
                .map(|tab| tab.current_path.clone());
            self.folder_tree.update(cx, |tree, cx| {
                tree.refresh(active_path.as_deref(), cx);
            });
        }
        cx.notify();
    }

    pub(super) fn reload_active_and_select_path(
        &mut self,
        selected_path: PathBuf,
        sync_folder_tree: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dir_watcher.cancel_pending_reload();
        self.reload_active_file_table_inner(
            FileListReloadMode::SelectPath,
            Some(window),
            Some(selected_path),
            cx,
        );
        if sync_folder_tree {
            self.refresh_folder_tree_if_visible(cx);
        }
        cx.notify();
    }

    pub(super) fn reload_active_after_file_op(
        &mut self,
        selected_path: Option<PathBuf>,
        sync_folder_tree: bool,
        cx: &mut Context<Self>,
    ) {
        self.dir_watcher.cancel_pending_reload();
        self.reload_active_file_table_inner(
            FileListReloadMode::SelectPath,
            None,
            selected_path,
            cx,
        );
        if sync_folder_tree {
            self.refresh_folder_tree_if_visible(cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_folder_tree_if_visible(&mut self, cx: &mut Context<Self>) {
        if self.sidebar.is_visible(SidebarSection::Folders) {
            let active_path = self
                .workspaces
                .active_tab()
                .map(|tab| tab.current_path.clone());
            self.folder_tree.update(cx, |tree, cx| {
                tree.refresh(active_path.as_deref(), cx);
            });
        }
    }

    pub(super) fn set_file_op_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.error_banner = Some(AppError::file_op(message));
        cx.notify();
    }

    pub(super) fn clear_file_op_error(&mut self) {
        if self
            .error_banner
            .as_ref()
            .is_some_and(|err| err.kind == AppErrorKind::FileOp)
        {
            self.error_banner = None;
        }
    }

    pub(super) fn on_drive_watch_event(&mut self, cx: &mut Context<Self>) {
        self.drive_watcher.schedule_debounced_refresh(cx);
    }

    pub(super) fn fire_debounced_drive_refresh(&mut self, generation: u64, cx: &mut Context<Self>) {
        if !self.drive_watcher.consume_debounce_fire(generation) {
            return;
        }
        self.refresh_drives(cx);
    }

    pub(super) fn on_directory_watch_event(&mut self, cx: &mut Context<Self>) {
        if !self.dir_watcher.is_watching() {
            return;
        }
        if self.dir_loader.is_loading() {
            self.dir_watcher.mark_reload_pending();
        } else {
            self.dir_watcher.schedule_debounced_reload(cx);
        }
    }

    pub(super) fn fire_debounced_auto_reload(&mut self, generation: u64, cx: &mut Context<Self>) {
        if !self.dir_watcher.consume_debounce_fire(generation) {
            return;
        }
        if self.dir_loader.is_loading() {
            self.dir_watcher.mark_reload_pending();
            return;
        }
        self.reload_active_file_table_inner(FileListReloadMode::AutoRefresh, None, None, cx);
        cx.notify();
    }

    pub(super) fn open_or_focus_path(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let prev_active = self.workspaces.active_tab_id();
        let target_tab = self.workspaces.open_or_focus_path(path);
        let tab_changed = target_tab != prev_active;
        if tab_changed {
            self.save_tab_view_state(prev_active, cx);
            self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        } else {
            self.scroll_active_tab_into_view();
            if dismissed.persisted_change {
                self.persist_and_notify(cx);
            } else {
                cx.notify();
            }
        }
        self.restore_focus_after_view_change(
            dismissed,
            filter_was_focused,
            tab_changed,
            window,
            cx,
        );
    }

    pub(super) fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let prev_active = self.workspaces.active_tab_id();
        let current_path = self
            .workspaces
            .active_tab()
            .map_or_else(default_initial_path, |t| t.current_path.clone());
        self.save_tab_view_state(prev_active, cx);
        self.workspaces.open_new_tab(&current_path);
        self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        self.restore_focus_after_view_change(dismissed, filter_was_focused, true, window, cx);
    }

    /// Switches focus to `tab_id`, persists the session, and reloads the active directory.
    pub(super) fn select_tab(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let prev_active = self.workspaces.active_tab_id();
        self.workspaces.select_tab(tab_id);
        let tab_changed = self.workspaces.active_tab_id() != prev_active;
        if tab_changed {
            self.save_tab_view_state(prev_active, cx);
            self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        } else {
            self.scroll_active_tab_into_view();
            if dismissed.persisted_change {
                self.persist_and_notify(cx);
            } else {
                cx.notify();
            }
        }
        self.restore_focus_after_view_change(
            dismissed,
            filter_was_focused,
            tab_changed,
            window,
            cx,
        );
    }

    pub(super) fn close_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let prev_active = self.workspaces.active_tab_id();
        let closed = self.workspaces.close_tab(tab_id);
        let active_changed = closed && self.workspaces.active_tab_id() != prev_active;
        if closed {
            self.tab_view_states.remove(tab_id);
            if active_changed {
                self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
            } else {
                self.persist_and_notify(cx);
            }
        } else if dismissed.persisted_change {
            self.persist_and_notify(cx);
        } else if dismissed.was_open {
            cx.notify();
        }
        self.restore_focus_after_view_change(
            dismissed,
            filter_was_focused,
            active_changed,
            window,
            cx,
        );
    }

    pub(super) fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active_id = self.workspaces.active_tab_id();
        self.close_tab(active_id, window, cx);
    }

    pub(super) fn select_next_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_tab_cycle_command(window, cx, WorkspaceManager::select_next_tab);
    }

    pub(super) fn select_prev_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_tab_cycle_command(window, cx, WorkspaceManager::select_prev_tab);
    }

    pub(super) fn activate_selected_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = {
            let table = self.file_table.read(cx);
            table
                .selected_row()
                .and_then(|row_ix| table.delegate().entry(row_ix).cloned())
        };
        if let Some(entry) = entry {
            self.activate_entry(&entry, window, cx);
        }
    }

    pub(super) fn toggle_active_bookmark(&mut self, cx: &mut Context<Self>) {
        if let Some(added) = self.workspaces.toggle_active_bookmark() {
            if added {
                self.sidebar_scroll.scroll_bookmarks_to_bottom();
            }
            self.persist_and_notify(cx);
        }
    }

    pub(super) fn remove_bookmark(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.workspaces.remove_bookmark(path) {
            self.persist_and_notify(cx);
        }
    }

    pub(super) fn toggle_sidebar_section(
        &mut self,
        section: SidebarSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_drives_visible = self.sidebar.is_visible(SidebarSection::Drives);
        let was_folders_visible = self.sidebar.is_visible(SidebarSection::Folders);
        self.sidebar.toggle_section(section);
        if !self.sidebar.is_visible(SidebarSection::Workspaces) {
            self.commit_workspace_editor_if_hidden(window, cx);
        }
        let drives_revealed =
            !was_drives_visible && self.sidebar.is_visible(SidebarSection::Drives);
        let folders_revealed =
            !was_folders_visible && self.sidebar.is_visible(SidebarSection::Folders);
        if drives_revealed || folders_revealed {
            self.sync_drives_from_lister(cx);
        }
        if folders_revealed {
            self.sync_folder_tree_to_active_tab(cx);
        }
        self.persist_and_notify(cx);
    }

    pub(super) fn minimize_sidebar_section(
        &mut self,
        section: SidebarSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar.minimize_section(section) {
            if !self.sidebar.is_visible(SidebarSection::Workspaces) {
                self.commit_workspace_editor_if_hidden(window, cx);
            }
            self.persist_and_notify(cx);
        }
    }

    pub(super) fn begin_sidebar_section_resize(
        &mut self,
        upper: ResizableSidebarSection,
        lower: ResizableSidebarSection,
        start_y: f32,
    ) {
        self.sidebar_resize
            .start_drag(upper, lower, start_y, self.sidebar.section_ratios());
    }

    pub(super) fn update_sidebar_section_resize(&mut self, current_y: f32, cx: &mut Context<Self>) {
        let Some(next) = self.sidebar_resize.update_drag(
            current_y,
            self.sidebar.visibility(),
            self.sidebar.section_ratios(),
        ) else {
            return;
        };
        if self.sidebar.set_section_ratios(next) {
            cx.notify();
        }
    }

    pub(super) fn finish_sidebar_section_resize(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_resize.finish_drag() {
            self.persist_and_notify(cx);
        }
    }

    pub(super) fn reset_sidebar_section_ratios(&mut self, cx: &mut Context<Self>) {
        if self.sidebar.reset_section_ratios() {
            self.persist_and_notify(cx);
        }
    }

    pub(super) fn toggle_all_sidebar_sections(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_drives_visible = self.sidebar.is_visible(SidebarSection::Drives);
        let was_folders_visible = self.sidebar.is_visible(SidebarSection::Folders);
        self.sidebar.toggle_all();
        if !self.sidebar.is_visible(SidebarSection::Workspaces) {
            self.commit_workspace_editor_if_hidden(window, cx);
        }
        let drives_revealed =
            !was_drives_visible && self.sidebar.is_visible(SidebarSection::Drives);
        let folders_revealed =
            !was_folders_visible && self.sidebar.is_visible(SidebarSection::Folders);
        if drives_revealed || folders_revealed {
            self.sync_drives_from_lister(cx);
        }
        if folders_revealed {
            self.sync_folder_tree_to_active_tab(cx);
        }
        self.persist_and_notify(cx);
    }

    pub(super) fn select_workspace(
        &mut self,
        id: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let prev_active_tab = self.workspaces.active_tab_id();
        let switched = self.workspaces.select_workspace(id);
        if switched {
            self.save_tab_view_state(prev_active_tab, cx);
            self.sidebar_scroll.reset_bookmarks();
            self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        } else if dismissed.persisted_change {
            self.persist_and_notify(cx);
        } else {
            cx.notify();
        }
        self.restore_focus_after_view_change(dismissed, filter_was_focused, switched, window, cx);
    }

    /// Closes the quick switcher and jumps to `target` (switching workspaces when needed)
    /// in a single session save and directory reload, then restores focus to `file_table`.
    pub(super) fn activate_quick_switcher_target(
        &mut self,
        target: QuickSwitcherTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inputs.clear_quick_switcher();

        let prev_ws = self.workspaces.active_workspace_id();
        let prev_tab = self.workspaces.active_tab_id();
        let target_ws = target.workspace_id();

        let ws_changed = if target_ws == prev_ws {
            false
        } else {
            self.save_tab_view_state(prev_tab, cx);
            if !self.workspaces.select_workspace(target_ws) {
                self.focus_file_table(window, cx);
                cx.notify();
                return;
            }
            self.sidebar_scroll.reset_bookmarks();
            if let Some(ix) = self
                .workspaces
                .workspaces()
                .iter()
                .position(|ws| ws.id() == target_ws)
            {
                self.sidebar_scroll.scroll_workspace_into_view(ix);
            }
            true
        };

        let target_tab = match target {
            QuickSwitcherTarget::Tab { tab_id, .. } => {
                self.workspaces.select_tab(tab_id);
                self.workspaces.active_tab_id()
            }
            QuickSwitcherTarget::Bookmark { path, .. } => self.workspaces.open_or_focus_path(&path),
        };

        let tab_changed = target_tab != prev_tab;
        if ws_changed || tab_changed {
            if !ws_changed {
                self.save_tab_view_state(prev_tab, cx);
            }
            self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        } else {
            self.scroll_active_tab_into_view();
            cx.notify();
        }
        self.focus_file_table(window, cx);
    }

    pub(super) fn create_new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_inline_editor_for_mutation(window, cx);
        let prev_active_tab = self.workspaces.active_tab_id();
        let initial_path = self
            .workspaces
            .active_tab()
            .map_or_else(default_initial_path, |t| t.current_path.clone());
        self.save_tab_view_state(prev_active_tab, cx);
        let id = self.workspaces.create_workspace(None, &initial_path);
        self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        self.start_workspace_rename(id, window, cx);
        self.sidebar_scroll.reset_bookmarks();
        // Scroll to the bottom after starting rename so the input row and bottom padding stay visible.
        self.sidebar_scroll.scroll_workspaces_to_bottom();
    }

    pub(super) fn delete_workspace(
        &mut self,
        id: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dismissed = self.dismiss_inline_editor_for_deleted_workspace(id, window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);

        let removed_tab_ids: Vec<TabId> = self
            .workspaces
            .workspace(id)
            .map_or_else(Vec::new, |ws| ws.tabs().iter().map(|tab| tab.id).collect());
        let prev_active_ws = self.workspaces.active_workspace_id();
        let deleted = self.workspaces.delete_workspace(id);
        let active_changed = deleted && self.workspaces.active_workspace_id() != prev_active_ws;
        if deleted {
            self.tab_view_states.remove_all(removed_tab_ids);
            if active_changed {
                self.sidebar_scroll.reset_bookmarks();
            }
            let active_id = self.workspaces.active_workspace_id();
            if let Some(ix) = self
                .workspaces
                .workspaces()
                .iter()
                .position(|ws| ws.id() == active_id)
            {
                self.sidebar_scroll.scroll_workspace_into_view(ix);
            }
        }
        if active_changed {
            self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        } else if deleted || dismissed.persisted_change {
            self.persist_and_notify(cx);
        } else if dismissed.was_open {
            cx.notify();
        }
        self.restore_focus_after_view_change(
            dismissed,
            filter_was_focused,
            active_changed,
            window,
            cx,
        );
    }

    pub(super) fn persist_and_notify(&mut self, cx: &mut Context<Self>) {
        self.persist_session();
        cx.notify();
    }

    fn run_navigation_command(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        navigate: impl FnOnce(&mut WorkspaceManager) -> bool,
    ) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let navigated = navigate(&mut self.workspaces);
        if navigated {
            self.tab_view_states.remove(self.workspaces.active_tab_id());
            self.persist_and_reload(FileListReloadMode::Reset, window, cx);
        } else if dismissed.persisted_change {
            self.persist_and_notify(cx);
        } else if dismissed.was_open {
            cx.notify();
        }
        self.restore_focus_after_view_change(dismissed, filter_was_focused, navigated, window, cx);
    }

    fn run_tab_cycle_command(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        cycle: impl FnOnce(&mut WorkspaceManager) -> bool,
    ) {
        let dismissed = self.dismiss_inline_editor_for_mutation(window, cx);
        let filter_was_focused = self.inputs.is_file_filter_focused(window, cx);
        let prev_active = self.workspaces.active_tab_id();
        let switched = cycle(&mut self.workspaces);
        if switched {
            self.save_tab_view_state(prev_active, cx);
            self.persist_and_reload(FileListReloadMode::RestoreTab, window, cx);
        } else if dismissed.persisted_change {
            self.persist_and_notify(cx);
        } else if dismissed.was_open {
            cx.notify();
        }
        self.restore_focus_after_view_change(dismissed, filter_was_focused, switched, window, cx);
    }

    fn persist_and_reload(
        &mut self,
        mode: FileListReloadMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.persist_session();
        self.reload_active_directory(mode, window, cx);
        cx.notify();
    }

    fn persist_session(&mut self) {
        match (self.session_saver)(&self.current_session()) {
            Ok(()) => {
                if self
                    .error_banner
                    .as_ref()
                    .is_some_and(|err| err.kind == AppErrorKind::SessionSave)
                {
                    self.error_banner = None;
                }
            }
            Err(err) => {
                tracing::error!(error = %err, "Failed to save session");
                self.error_banner = Some(AppError::session_save(&err));
            }
        }
    }

    fn save_tab_view_state(&mut self, tab_id: TabId, cx: &App) {
        let table = self.file_table.read(cx);
        if table.delegate().has_settled_entries() {
            let state = capture_file_table_view_state(table);
            self.tab_view_states.save(tab_id, state);
        } else {
            // While a tab is still loading (or errored with empty entries), preserve any
            // previously saved selection/scroll and only sync the live filter query.
            let filter_query = table.delegate().filter_query().to_string();
            if let Some(existing) = self.tab_view_states.get(tab_id).cloned() {
                self.tab_view_states.save(
                    tab_id,
                    TabFileViewState {
                        filter_query,
                        ..existing
                    },
                );
            } else if !filter_query.is_empty() {
                self.tab_view_states.save(
                    tab_id,
                    TabFileViewState {
                        filter_query,
                        ..Default::default()
                    },
                );
            }
        }
    }

    fn reload_active_directory(
        &mut self,
        mode: FileListReloadMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dir_watcher.cancel_pending_reload();
        self.sync_directory_watcher();
        self.reload_active_file_table_inner(mode, Some(window), None, cx);
        if self.sidebar.is_visible(SidebarSection::Folders) {
            self.sync_folder_tree_to_active_tab(cx);
        }
    }

    fn sync_directory_watcher(&mut self) {
        let active_path = self
            .workspaces
            .active_tab()
            .map(|tab| tab.current_path.clone());
        self.dir_watcher.watch_path(active_path.as_deref());
    }

    fn reload_active_file_table_inner(
        &mut self,
        mode: FileListReloadMode,
        window: Option<&mut Window>,
        select_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some((tab_id, target_path)) = self
            .workspaces
            .active_tab()
            .map(|tab| (tab.id, tab.current_path.clone()))
        else {
            tracing::warn!("Attempted to reload directory with no active tab");
            self.dir_loader.cancel();
            self.dir_watcher.clear_watch();
            if !mode.is_in_place()
                && let Some(window) = window
            {
                self.sync_file_filter_for_reload("", window, cx);
            }
            self.file_table.update(cx, |table, cx| {
                table.delegate_mut().set_filter_query(String::new());
                table.delegate_mut().set_error("No active tab".to_string());
                apply_file_table_view_state(table, None, cx);
            });
            if mode != FileListReloadMode::AutoRefresh {
                self.scroll_active_tab_into_view();
            }
            return;
        };

        let target_state = match mode {
            FileListReloadMode::Reset | FileListReloadMode::SelectPath => None,
            FileListReloadMode::RestoreTab => self.tab_view_states.get(tab_id).cloned(),
            FileListReloadMode::RefreshInPlace | FileListReloadMode::AutoRefresh => {
                if self.file_table.read(cx).delegate().has_settled_entries() {
                    Some(capture_file_table_view_state(self.file_table.read(cx)))
                } else {
                    self.tab_view_states.get(tab_id).cloned()
                }
            }
        };

        let next_filter_query = match mode {
            FileListReloadMode::Reset => String::new(),
            FileListReloadMode::RestoreTab => target_state
                .as_ref()
                .map_or_else(String::new, |state| state.filter_query.clone()),
            FileListReloadMode::RefreshInPlace
            | FileListReloadMode::AutoRefresh
            | FileListReloadMode::SelectPath => self
                .file_table
                .read(cx)
                .delegate()
                .filter_query()
                .to_string(),
        };

        if !mode.is_in_place()
            && let Some(window) = window
        {
            self.sync_file_filter_for_reload(&next_filter_query, window, cx);
        }

        let keep_existing = mode.is_in_place();
        self.file_table.update(cx, |table, cx| {
            table.delegate_mut().set_filter_query(next_filter_query);
            table.delegate_mut().begin_loading(keep_existing);
            if keep_existing {
                cx.notify();
            } else {
                apply_file_table_view_state(table, None, cx);
            }
        });
        if mode != FileListReloadMode::AutoRefresh {
            self.scroll_active_tab_into_view();
        }

        let generation = self.dir_loader.begin_load();
        let read_fut = self
            .dir_loader
            .read(target_path.clone(), cx.background_executor().clone());

        let indicator_task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(LOADING_INDICATOR_DELAY)
                .await;
            if let Err(err) = this.update(cx, |app, cx| {
                if !app.dir_loader.is_current(generation) {
                    return;
                }
                let changed = app.file_table.update(cx, |table, cx| {
                    if table.delegate_mut().show_loading_indicator() {
                        cx.notify();
                        true
                    } else {
                        false
                    }
                });
                if changed {
                    cx.notify();
                }
            }) {
                tracing::trace!(error = %err, "KuraApp dropped before loading indicator timer elapsed");
            }
        });

        let load_task = cx.spawn(async move |this, cx| {
            let result = read_fut.await;
            if let Err(err) = this.update(cx, |app, cx| {
                if !app.dir_loader.finish(generation) {
                    return;
                }
                match result {
                    Ok(entries) => {
                        tracing::debug!(
                            tab_id = tab_id.0,
                            path = %target_path.display(),
                            entry_count = entries.len(),
                            "Loaded directory"
                        );
                        if mode == FileListReloadMode::AutoRefresh
                            && app.sidebar.is_visible(SidebarSection::Folders)
                        {
                            let subdirs: Vec<PathBuf> = entries
                                .iter()
                                .filter(|entry| entry.is_dir)
                                .map(|entry| entry.path.clone())
                                .collect();
                            app.folder_tree.update(cx, |tree, cx| {
                                tree.sync_loaded_children(&target_path, subdirs, cx);
                            });
                        }
                        let rename_target_missing =
                            app.inputs.entry_rename_editor().is_some_and(|editor| {
                                !entries
                                    .iter()
                                    .any(|entry| paths_equal(&entry.path, editor.target_path()))
                            });
                        if rename_target_missing {
                            app.inputs.clear_entry_rename_editor();
                        }
                        app.file_table.update(cx, |table, cx| {
                            if mode.is_in_place() {
                                table
                                    .delegate_mut()
                                    .invalidate_dir_path_icons(&target_path, cx);
                            }
                            table.delegate_mut().set_loaded(entries);
                            if let Some(path) = select_path.as_deref() {
                                select_and_scroll_to_path(table, path, cx);
                            } else {
                                apply_file_table_view_state(table, target_state.as_ref(), cx);
                            }
                        });
                        if app.dir_watcher.take_reload_pending() {
                            app.dir_watcher.schedule_debounced_reload(cx);
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            tab_id = tab_id.0,
                            error = %err,
                            "Failed to read active directory"
                        );
                        app.inputs.clear_entry_rename_editor();
                        app.file_table.update(cx, |table, cx| {
                            table.delegate_mut().set_error(err);
                            apply_file_table_view_state(table, None, cx);
                        });
                        // Release the OS watch without performing sync FS checks on the UI thread;
                        // manual refresh or subsequent navigation re-establishes watching.
                        app.dir_watcher.clear_watch();
                    }
                }
                cx.notify();
            }) {
                tracing::trace!(error = %err, "KuraApp dropped before directory load completed");
            }
        });

        self.dir_loader.set_tasks(load_task, indicator_task);
    }

    fn current_session(&self) -> SessionData {
        let mut session = self.workspaces.to_session();
        session.sidebar = self.sidebar.clone();
        session
    }

    fn init_with(
        workspaces: WorkspaceManager,
        sidebar: SidebarState,
        deps: AppDependencies,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        super::shortcuts::init(cx);

        if ThemeMode::from(window.appearance()) != cx.theme().mode {
            Theme::sync_system_appearance(Some(window), cx);
        }
        let appearance_subscription = window.observe_window_appearance(|window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
        });

        let app_weak = cx.weak_entity();
        let icon_resolver = deps.icon_resolver;
        let file_table = cx.new(|cx| {
            TableState::new(FileTableDelegate::new(app_weak, icon_resolver), window, cx)
                .col_resizable(false)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
                .loop_selection(false)
        });
        let file_table_subscription =
            cx.subscribe_in(&file_table, window, Self::on_file_table_event);

        let drives = (deps.drive_lister)();
        let tree_roots = drives.clone();
        let folder_tree = cx.new(|cx| FolderTreePanel::new(tree_roots, cx));
        let folder_tree_subscription =
            cx.subscribe_in(&folder_tree, window, Self::on_folder_tree_event);

        let mut app = Self {
            workspaces,
            inputs: TransientInputs::default(),
            file_ops: FileOpController::new(deps.file_clipboard, deps.file_trasher),
            sidebar,
            sidebar_scroll: SidebarScrollHandles::default(),
            sidebar_resize: SidebarResizeState::default(),
            tab_bar_scroll: ScrollHandle::new(),
            tab_view_states: TabViewStateStore::default(),
            file_table,
            folder_tree,
            drives,
            dir_loader: DirectoryLoader::new(deps.directory_reader),
            dir_watcher: DirectoryWatcher::new(deps.watcher_factory, cx),
            drive_watcher: DriveWatcher::new(deps.drive_watcher_factory, cx),
            drive_lister: deps.drive_lister,
            error_banner: None,
            focus_handle: cx.focus_handle().tab_stop(false),
            session_saver: deps.session_saver,
            file_opener: deps.file_opener,
            external_app_launcher: deps.external_app_launcher,
            _appearance_subscription: appearance_subscription,
            _file_table_subscription: file_table_subscription,
            _folder_tree_subscription: folder_tree_subscription,
        };
        tracing::debug!(
            workspace_count = app.workspaces.workspace_count(),
            bookmark_count = app.workspaces.bookmarks().len(),
            tab_count = app.workspaces.tab_count(),
            drive_count = app.drives.len(),
            "Workspaces initialized"
        );
        app.reload_active_directory(FileListReloadMode::Reset, window, cx);
        app.focus_file_table(window, cx);
        app
    }

    fn sync_drives_from_lister(&mut self, cx: &mut Context<Self>) -> bool {
        let next_drives = (self.drive_lister)();
        let drives_changed = self.drives.len() != next_drives.len()
            || self
                .drives
                .iter()
                .zip(next_drives.iter())
                .any(|(prev, next)| !paths_equal(prev, next));
        self.drives.clone_from(&next_drives);
        let tree_changed = self
            .folder_tree
            .update(cx, |tree, cx| tree.sync_roots(next_drives, cx));
        drives_changed || tree_changed
    }

    fn sync_folder_tree_to_active_tab(&mut self, cx: &mut Context<Self>) {
        let active_path = self
            .workspaces
            .active_tab()
            .map(|tab| tab.current_path.clone());
        self.folder_tree.update(cx, |tree, cx| {
            tree.reveal_active_path(active_path.as_deref(), cx);
        });
    }

    fn on_folder_tree_event(
        &mut self,
        _tree: &Entity<FolderTreePanel>,
        event: &FolderTreeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let FolderTreeEvent::Navigate(path) = event;
        self.navigate_active(path, window, cx);
    }

    fn on_file_table_event(
        &mut self,
        table: &Entity<TableState<FileTableDelegate>>,
        event: &TableEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let TableEvent::DoubleClickedRow(row_ix) = *event {
            let entry = table.read(cx).delegate().entry(row_ix).cloned();
            if let Some(entry) = entry {
                self.activate_entry(&entry, window, cx);
            }
        }
    }

    pub(super) fn activate_entry(
        &mut self,
        entry: &FileEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entry.is_dir {
            self.navigate_active(&entry.path, window, cx);
        } else {
            match (self.file_opener)(&entry.path) {
                Ok(()) => {
                    tracing::debug!(
                        path = %entry.path.display(),
                        "Opened file with default application"
                    );
                    if self
                        .error_banner
                        .as_ref()
                        .is_some_and(|err| err.kind == AppErrorKind::FileOpen)
                    {
                        self.error_banner = None;
                        cx.notify();
                    }
                }
                Err(err) => {
                    tracing::error!(
                        error = %err,
                        "Failed to open file with default application"
                    );
                    self.error_banner = Some(AppError::file_open(&entry.name, &err));
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn run_external_app_launcher(
        &self,
        app: ExternalApp,
        target: &ExternalAppTarget,
    ) -> Result<(), ExternalAppError> {
        (self.external_app_launcher)(app, target)
    }

    pub(super) fn set_external_app_error(
        &mut self,
        err: &ExternalAppError,
        cx: &mut Context<Self>,
    ) {
        self.error_banner = Some(AppError::external_app(err));
        cx.notify();
    }

    pub(super) fn clear_external_app_error(&mut self, cx: &mut Context<Self>) {
        if self
            .error_banner
            .as_ref()
            .is_some_and(|err| err.kind == AppErrorKind::ExternalApp)
        {
            self.error_banner = None;
            cx.notify();
        }
    }

    fn dismiss_error_banner(&mut self, cx: &mut Context<Self>) {
        if self.error_banner.take().is_some() {
            cx.notify();
        }
    }

    fn render_error_banner(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(error) = &self.error_banner else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let error_fg = theme.red;
        let error_bg = theme.red.opacity(0.12);
        let error_border = theme.red.opacity(0.3);

        div()
            .id("app-error-banner")
            .test_support()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .bg(error_bg)
            .border_t_1()
            .border_color(error_border)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .text_xs()
            .text_color(error_fg)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .child(ui_icon(IconName::TriangleAlert, Size::XSmall)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(error.message.clone()),
                    ),
            )
            .child(
                error_banner_dismiss_button("app-error-dismiss", cx)
                    .aria_label("Dismiss error")
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        cx.stop_propagation();
                        this.dismiss_error_banner(cx);
                    }))
                    .child(ui_icon(IconName::Close, Size::XSmall)),
            )
            .into_any_element()
    }

    fn render_status_bar(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let active_path = self
            .workspaces
            .active_tab()
            .map_or_else(String::new, |t| t.current_path.display().to_string());
        let (visible_count, total_count, is_filtered, load_status) = {
            let table = self.file_table.read(cx);
            let delegate = table.delegate();
            (
                delegate.entries_len(),
                delegate.total_entries_len(),
                delegate.is_filtered(),
                delegate.load_status().clone(),
            )
        };
        let file_op_status = self.file_ops.in_progress_label();
        let clipboard_status = self.file_ops.status_clipboard_label();
        let status_right = if let Some(op_label) = file_op_status {
            div()
                .id("status-bar-file-op")
                .test_support()
                .child(op_label)
                .into_any_element()
        } else {
            match load_status {
                DirectoryLoadStatus::Loading {
                    show_indicator: true,
                    keep_existing: true,
                } => div()
                    .id("status-bar-loading")
                    .test_support()
                    .child("Refreshing...")
                    .into_any_element(),
                DirectoryLoadStatus::Loading {
                    show_indicator: true,
                    keep_existing: false,
                } => div()
                    .id("status-bar-loading")
                    .test_support()
                    .child("Loading...")
                    .into_any_element(),
                DirectoryLoadStatus::Loading {
                    show_indicator: false,
                    keep_existing: false,
                }
                | DirectoryLoadStatus::Error(_) => div().into_any_element(),
                DirectoryLoadStatus::Loaded
                | DirectoryLoadStatus::Loading {
                    show_indicator: false,
                    keep_existing: true,
                } => {
                    let count_label = if is_filtered {
                        format!("{visible_count} / {total_count} items")
                    } else {
                        format!("{total_count} items")
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when_some(clipboard_status, |d, clip_label| {
                            d.child(
                                div()
                                    .id("status-bar-clipboard")
                                    .test_support()
                                    .child(clip_label),
                            )
                        })
                        .child(count_label)
                        .into_any_element()
                }
            }
        };

        div()
            .px_3()
            .py_1p5()
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .flex()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(div().flex_1().min_w_0().truncate().child(active_path))
            .child(status_right)
    }
}

impl Render for KuraApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.sidebar_resize.is_dragging() && !cx.has_active_drag() {
            let app = cx.weak_entity();
            window.defer(cx, move |_window, cx| {
                if let Err(err) = app.update(cx, Self::finish_sidebar_section_resize) {
                    tracing::trace!(
                        error = %err,
                        "KuraApp dropped before finishing cancelled sidebar section resize"
                    );
                }
            });
        }

        let theme = cx.theme();
        let bg = theme.background;
        let fg = theme.foreground;

        div()
            .relative()
            .size_full()
            .flex()
            .bg(bg)
            .text_color(fg)
            .key_context(APP_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_drag_move(cx.listener(
                |this, ev: &DragMoveEvent<SidebarSectionDrag>, _window, cx| {
                    this.update_sidebar_section_resize(f32::from(ev.event.position.y), cx);
                },
            ))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev, _window, cx| {
                    this.finish_sidebar_section_resize(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _ev, _window, cx| {
                    this.finish_sidebar_section_resize(cx);
                }),
            )
            .on_action(cx.listener(Self::on_action_activate_selected))
            .on_action(cx.listener(Self::on_action_create_folder))
            .on_action(cx.listener(Self::on_action_rename_selected))
            .on_action(cx.listener(Self::on_action_copy_selected))
            .on_action(cx.listener(Self::on_action_cut_selected))
            .on_action(cx.listener(Self::on_action_paste_entries))
            .on_action(cx.listener(Self::on_action_delete_selected))
            .on_action(cx.listener(Self::on_action_open_in_zed))
            .on_action(cx.listener(Self::on_action_open_in_terminal))
            .on_action(cx.listener(Self::on_action_open_in_explorer))
            .on_action(cx.listener(Self::on_action_focus_address_bar))
            .on_action(cx.listener(Self::on_action_open_file_filter))
            .on_action(cx.listener(Self::on_action_clear_file_filter))
            .on_action(cx.listener(Self::on_action_toggle_quick_switcher))
            .on_action(cx.listener(Self::on_action_focus_file_list_up))
            .on_action(cx.listener(Self::on_action_focus_file_list_down))
            .on_action(cx.listener(Self::on_action_navigate_up))
            .on_action(cx.listener(Self::on_action_navigate_back))
            .on_action(cx.listener(Self::on_action_navigate_forward))
            .on_action(cx.listener(Self::on_action_new_tab))
            .on_action(cx.listener(Self::on_action_close_active_tab))
            .on_action(cx.listener(Self::on_action_next_tab))
            .on_action(cx.listener(Self::on_action_prev_tab))
            .child(self.render_icon_rail(cx))
            .when(self.sidebar.is_any_visible(), |d| {
                d.child(self.render_sidebar(cx))
            })
            .child(
                div()
                    .id("main-content")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.render_tab_bar(cx))
                    .child(self.render_toolbar(cx))
                    .when(self.inputs.new_folder_editor().is_some(), |d| {
                        d.child(self.render_new_folder_bar(window, cx))
                    })
                    .when(
                        self.inputs
                            .entry_rename_editor()
                            .is_some_and(EntryRenameEditor::has_error),
                        |d| d.child(self.render_entry_rename_error(cx)),
                    )
                    .when(self.inputs.has_file_filter(), |d| {
                        d.child(self.render_filter_bar(window, cx))
                    })
                    .child(self.render_file_area(cx))
                    .when(self.error_banner.is_some(), |d| {
                        d.child(self.render_error_banner(cx))
                    })
                    .child(self.render_status_bar(cx)),
            )
            .when(self.inputs.has_quick_switcher(), |d| {
                d.child(self.render_quick_switcher(cx))
            })
    }
}

#[cfg(test)]
mod tests;
