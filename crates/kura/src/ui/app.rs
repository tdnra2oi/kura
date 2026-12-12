use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kura_core::model::{FileEntry, available_drives, read_directory};
use kura_core::session::{load_session, save_session};
use kura_core::workspace::Workspace;
use std::path::PathBuf;

/// Root GPUI view for Kura's single-window tabbed file explorer.
pub struct KuraApp {
    pub(super) workspace: Workspace,
    pub(super) entries: Vec<FileEntry>,
    pub(super) selected_index: Option<usize>,
    pub(super) error_message: Option<String>,
    pub(super) drives: Vec<PathBuf>,
    pub(super) scroll_handle: UniformListScrollHandle,
    _appearance_subscription: Subscription,
}

impl KuraApp {
    /// Initializes Kura by restoring the saved tab session and loading the active folder.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if ThemeMode::from(window.appearance()) != cx.theme().mode {
            Theme::sync_system_appearance(Some(window), cx);
        }
        let appearance_subscription = window.observe_window_appearance(|window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
        });

        let session = load_session();
        let workspace = Workspace::from_session(session);
        let drives = available_drives();

        let mut app = Self {
            workspace,
            entries: Vec::new(),
            selected_index: None,
            error_message: None,
            drives,
            scroll_handle: UniformListScrollHandle::new(),
            _appearance_subscription: appearance_subscription,
        };
        tracing::debug!(
            tab_count = app.workspace.tab_count(),
            drive_count = app.drives.len(),
            "Workspace initialized"
        );
        app.reload_active_directory();
        app
    }

    pub(super) fn reload_active_directory(&mut self) {
        self.selected_index = None;
        let Some(tab) = self.workspace.active_tab() else {
            self.entries.clear();
            self.error_message = Some("No active tab".to_string());
            tracing::warn!("Attempted to reload directory with no active tab");
            return;
        };

        match read_directory(&tab.current_path) {
            Ok(entries) => {
                tracing::debug!(
                    tab_id = tab.id.0,
                    path = %tab.current_path.display(),
                    entry_count = entries.len(),
                    "Loaded directory"
                );
                self.entries = entries;
                self.error_message = None;
            }
            Err(err) => {
                tracing::warn!(tab_id = tab.id.0, error = %err, "Failed to read active directory");
                self.entries.clear();
                self.error_message = Some(err);
            }
        }
    }

    pub(super) fn persist_and_refresh(&mut self, reload_dir: bool, cx: &mut Context<Self>) {
        if let Err(err) = save_session(&self.workspace.to_session()) {
            tracing::error!(error = %err, "Failed to save session");
        }
        if reload_dir {
            self.reload_active_directory();
        }
        cx.notify();
    }

    fn render_status_bar(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let active_path = self
            .workspace
            .active_tab()
            .map(|t| t.current_path.display().to_string())
            .unwrap_or_default();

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
            .child(div().child(format!("{} items", self.entries.len())))
    }
}

impl Render for KuraApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let bg = theme.background;
        let fg = theme.foreground;

        div()
            .size_full()
            .flex()
            .bg(bg)
            .text_color(fg)
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.render_toolbar(cx))
                    .child(self.render_file_area(cx))
                    .child(self.render_status_bar(cx)),
            )
    }
}
