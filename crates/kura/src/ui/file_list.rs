use super::app::KuraApp;
use super::external_apps::{append_external_app_menu_items, build_entry_context_menu};
#[cfg(test)]
use super::file_icons::noop_icon_resolver;
use super::file_icons::{FileIconStore, IconBatchResolver};
use super::icons::{IconName, ui_icon};
use super::theme::{pill_action_button, surface_colors};
use super::transient_inputs::{FocusPolicy, InlineEditorKind};
use gpui_kit::component::input::{Escape, Input};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, FontWeight, IntoElement, MouseButton, ObjectFit, Pixels, Point,
    SharedString, Stateful, TestSupportExt as _, WeakEntity, Window, div, img, px, rems,
};
use kura_core::external_app::ExternalAppTarget;
use kura_core::filter::filter_entry_indices;
use kura_core::format::{format_modified, format_size};
use kura_core::model::{FileEntry, TabId};
use kura_core::path::paths_equal;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const COL_TYPE_WIDTH: f32 = 60.0;
const COL_NAME_WIDTH: f32 = 560.0;
const COL_MODIFIED_WIDTH: f32 = 150.0;
const COL_SIZE_WIDTH: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileColumn {
    Type,
    Name,
    Modified,
    Size,
}

impl FileColumn {
    fn default_columns() -> Vec<Self> {
        vec![Self::Type, Self::Name, Self::Modified, Self::Size]
    }

    fn key(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Name => "name",
            Self::Modified => "modified",
            Self::Size => "size",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Type => "Type",
            Self::Name => "Name",
            Self::Modified => "Modified",
            Self::Size => "Size",
        }
    }

    fn width(self) -> Pixels {
        match self {
            Self::Type => px(COL_TYPE_WIDTH),
            Self::Name => px(COL_NAME_WIDTH),
            Self::Modified => px(COL_MODIFIED_WIDTH),
            Self::Size => px(COL_SIZE_WIDTH),
        }
    }

    fn to_column(self) -> Column {
        Column::new(self.key(), self.label()).width(self.width())
    }
}

/// Loading lifecycle of the active directory displayed in [`FileTableDelegate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DirectoryLoadStatus {
    /// Directory entries are up to date (may be empty).
    Loaded,
    /// A background directory read is in flight.
    Loading {
        /// Becomes `true` once the grace period elapses to avoid flashing on fast local reads.
        show_indicator: bool,
        /// `true` during in-place refresh (existing entries remain visible while reloading).
        keep_existing: bool,
    },
    /// The latest directory read failed with a user-visible error message.
    Error(String),
}

/// Table delegate backing Kura's file list via `gpui-kit`'s `DataTable`.
pub(super) struct FileTableDelegate {
    columns: Vec<FileColumn>,
    all_entries: Vec<FileEntry>,
    filter_query: String,
    filtered_indices: Option<Vec<usize>>,
    load_status: DirectoryLoadStatus,
    app: Option<WeakEntity<KuraApp>>,
    /// Row index that received a fresh left mouse-down (`click_count == 1`) on
    /// the current directory listing (excluding inline `+Tab` button presses).
    /// Multi-clicks (`click_count >= 2`) arriving on a different row or after a
    /// directory/tab reload are suppressed in capture phase before `TableState`
    /// or inline buttons can react.
    armed_row: Rc<Cell<Option<usize>>>,
    /// Row index captured on right mouse-down so the unified `file-list-area`
    /// context menu knows whether the click hit a specific row or empty space.
    right_clicked_row: Rc<Cell<Option<usize>>>,
    file_icons: FileIconStore,
}

impl FileTableDelegate {
    /// Creates a delegate bound to the parent `KuraApp` for inline row actions.
    pub(super) fn new(app: WeakEntity<KuraApp>, icon_resolver: IconBatchResolver) -> Self {
        Self {
            columns: FileColumn::default_columns(),
            all_entries: Vec::new(),
            filter_query: String::new(),
            filtered_indices: None,
            load_status: DirectoryLoadStatus::Loaded,
            app: Some(app),
            armed_row: Rc::new(Cell::new(None)),
            right_clicked_row: Rc::new(Cell::new(None)),
            file_icons: FileIconStore::new(icon_resolver),
        }
    }

    pub(super) fn file_icons_mut(&mut self) -> &mut FileIconStore {
        &mut self.file_icons
    }

    /// Invalidates cached per-path icons inside `dir` so refreshed `.exe`/`.lnk`/`.ico` files reload.
    pub(super) fn invalidate_dir_path_icons(&mut self, dir: &Path, cx: &mut App) {
        self.file_icons.invalidate_dir_path_icons(dir, cx);
    }

    /// Consumes the row index recorded by the most recent right mouse-down on a row.
    pub(super) fn take_right_clicked_row(&self) -> Option<usize> {
        self.right_clicked_row.take()
    }

    /// Transitions the table into a loading state.
    ///
    /// When `keep_existing` is `false` (folder navigation or tab switch), stale entries from
    /// the previous folder are cleared immediately so they cannot be accidentally activated.
    pub(super) fn begin_loading(&mut self, keep_existing: bool) {
        if !keep_existing {
            self.all_entries.clear();
            self.filtered_indices = None;
            self.armed_row.set(None);
            self.right_clicked_row.set(None);
        }
        self.load_status = DirectoryLoadStatus::Loading {
            show_indicator: false,
            keep_existing,
        };
    }

    /// Reveals the visible loading indicator after the grace period elapses.
    ///
    /// Returns `true` if the state changed.
    pub(super) fn show_loading_indicator(&mut self) -> bool {
        if let DirectoryLoadStatus::Loading {
            show_indicator,
            keep_existing,
        } = self.load_status
            && !show_indicator
        {
            self.load_status = DirectoryLoadStatus::Loading {
                show_indicator: true,
                keep_existing,
            };
            return true;
        }
        false
    }

    /// Replaces the displayed directory entries on successful load, re-applying any active filter.
    pub(super) fn set_loaded(&mut self, entries: Vec<FileEntry>) {
        self.all_entries = entries;
        self.load_status = DirectoryLoadStatus::Loaded;
        self.recompute_filter();
        self.armed_row.set(None);
        self.right_clicked_row.set(None);
    }

    /// Clears displayed entries and records a user-visible directory read error.
    pub(super) fn set_error(&mut self, message: String) {
        self.all_entries.clear();
        self.load_status = DirectoryLoadStatus::Error(message);
        self.recompute_filter();
        self.armed_row.set(None);
        self.right_clicked_row.set(None);
    }

    /// Returns the current directory loading status.
    pub(super) fn load_status(&self) -> &DirectoryLoadStatus {
        &self.load_status
    }

    /// Returns `true` when the currently displayed entries belong to the active tab
    /// (either fully loaded or retained during an in-place refresh) and are safe to snapshot.
    pub(super) fn has_settled_entries(&self) -> bool {
        matches!(
            self.load_status,
            DirectoryLoadStatus::Loaded
                | DirectoryLoadStatus::Loading {
                    keep_existing: true,
                    ..
                }
        )
    }

    /// Updates the active filename filter query and recomputes visible row indices.
    ///
    /// Returns `true` when the query changed.
    pub(super) fn set_filter_query(&mut self, query: String) -> bool {
        if self.filter_query == query {
            return false;
        }
        self.filter_query = query;
        self.recompute_filter();
        self.armed_row.set(None);
        self.right_clicked_row.set(None);
        true
    }

    /// Returns the number of visible entries currently displayed in the table.
    pub(super) fn entries_len(&self) -> usize {
        self.filtered_indices
            .as_ref()
            .map_or(self.all_entries.len(), Vec::len)
    }

    /// Returns the total number of entries loaded for the current folder before filtering.
    pub(super) fn total_entries_len(&self) -> usize {
        self.all_entries.len()
    }

    /// Returns the active filename filter query (empty when unfiltered).
    pub(super) fn filter_query(&self) -> &str {
        &self.filter_query
    }

    /// Returns `true` when a non-empty filename filter is active.
    pub(super) fn is_filtered(&self) -> bool {
        !self.filter_query.is_empty()
    }

    /// Returns the visible entry at `row_ix`, if in bounds.
    pub(super) fn entry(&self, row_ix: usize) -> Option<&FileEntry> {
        match &self.filtered_indices {
            Some(indices) => indices.get(row_ix).and_then(|&ix| self.all_entries.get(ix)),
            None => self.all_entries.get(row_ix),
        }
    }

    /// Returns the visible row index matching `path` using Kura's platform path equality rules.
    pub(super) fn find_row_by_path(&self, path: &Path) -> Option<usize> {
        match &self.filtered_indices {
            Some(indices) => indices.iter().position(|&ix| {
                self.all_entries
                    .get(ix)
                    .is_some_and(|entry| paths_equal(&entry.path, path))
            }),
            None => self
                .all_entries
                .iter()
                .position(|entry| paths_equal(&entry.path, path)),
        }
    }

    fn recompute_filter(&mut self) {
        self.filtered_indices = if self.filter_query.is_empty() {
            None
        } else {
            Some(filter_entry_indices(&self.all_entries, &self.filter_query))
        };
    }

    #[cfg(test)]
    fn new_detached() -> Self {
        Self {
            columns: FileColumn::default_columns(),
            all_entries: Vec::new(),
            filter_query: String::new(),
            filtered_indices: None,
            load_status: DirectoryLoadStatus::Loaded,
            app: None,
            armed_row: Rc::new(Cell::new(None)),
            right_clicked_row: Rc::new(Cell::new(None)),
            file_icons: FileIconStore::new(noop_icon_resolver()),
        }
    }

    #[cfg(test)]
    pub(super) fn error_message(&self) -> Option<&str> {
        match &self.load_status {
            DirectoryLoadStatus::Error(err) => Some(err.as_str()),
            DirectoryLoadStatus::Loaded | DirectoryLoadStatus::Loading { .. } => None,
        }
    }
}

impl TableDelegate for FileTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.entries_len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        self.columns
            .get(col_ix)
            .copied()
            .unwrap_or(FileColumn::Name)
            .to_column()
    }

    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let label = self.column(col_ix, cx).name;
        div()
            .w_full()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .child(label)
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let armed_row = Rc::clone(&self.armed_row);
        let right_clicked_row = Rc::clone(&self.right_clicked_row);
        let table_weak = cx.weak_entity();
        let is_real_row = row_ix < self.entries_len();

        // Do not chain `.hover(...)` here: `TableState::render_table_row` already
        // attaches a hover style, and `gpui-pre` panics on duplicate `.hover(...)`.
        div()
            .id(("file-row", row_ix))
            .cursor_pointer()
            .capture_any_mouse_down(move |ev, _win, cx| {
                if ev.button == MouseButton::Right {
                    if is_real_row {
                        right_clicked_row.set(Some(row_ix));
                        if let Some(table) = table_weak.upgrade() {
                            table.update(cx, |table, cx| {
                                table.set_selected_row(row_ix, cx);
                            });
                        }
                    } else {
                        right_clicked_row.set(None);
                    }
                    return;
                }
                if ev.button != MouseButton::Left {
                    return;
                }
                if ev.click_count == 1 {
                    armed_row.set(is_real_row.then_some(row_ix));
                } else if !is_real_row || armed_row.get() != Some(row_ix) {
                    // Suppress orphaned follow-up clicks (e.g. second click of a "+Tab"
                    // double-click landing on the destination tab's row) before TableState
                    // or inline buttons record pending_mouse_down.
                    cx.stop_propagation();
                }
            })
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(entry) = self.entry(row_ix) else {
            return div().into_any_element();
        };
        let Some(&col) = self.columns.get(col_ix) else {
            return div().into_any_element();
        };

        let theme = cx.theme();
        let fg = theme.foreground;
        let muted_fg = theme.muted_foreground;
        let dir_fg = theme.blue;
        let dir_badge_bg = theme.blue.opacity(0.10);
        let file_badge_bg = theme.secondary.opacity(0.60);
        let is_cut = self
            .app
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .is_some_and(|app| app.read(cx).is_path_cut(&entry.path));

        match col {
            FileColumn::Type => {
                let icon_element = if entry.is_dir {
                    div()
                        .id(("file-row-icon-folder", row_ix))
                        .size(px(22.0))
                        .rounded_sm()
                        .bg(dir_badge_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .test_support()
                        .child(ui_icon(IconName::Folder, Size::Medium).text_color(dir_fg))
                        .into_any_element()
                } else {
                    let entry_path = entry.path.clone();
                    if let Some(native_icon) = self.file_icons.icon_for_file(&entry_path, cx) {
                        div()
                            .id(("file-row-icon-native", row_ix))
                            .size(px(22.0))
                            .rounded_sm()
                            .bg(file_badge_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .test_support()
                            .child(
                                img(native_icon)
                                    .size_4()
                                    .object_fit(ObjectFit::Contain)
                                    .opacity(0.90),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .id(("file-row-icon-fallback", row_ix))
                            .size(px(22.0))
                            .rounded_sm()
                            .bg(file_badge_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .test_support()
                            .child(ui_icon(IconName::File, Size::Medium).text_color(muted_fg))
                            .into_any_element()
                    }
                };
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .when(is_cut, |d| d.opacity(0.5))
                    .child(icon_element)
                    .into_any_element()
            }
            FileColumn::Name => {
                let active_rename =
                    self.app
                        .as_ref()
                        .and_then(WeakEntity::upgrade)
                        .and_then(|app| {
                            let editor = app.read(cx).inputs.entry_rename_editor()?;
                            paths_equal(editor.target_path(), &entry.path)
                                .then(|| (editor.input().clone(), editor.has_error()))
                        });

                if let Some((rename_input, has_error)) = active_rename {
                    let app_for_esc = self.app.clone();
                    let app_for_out = self.app.clone();
                    let border_color = if has_error { theme.red } else { theme.ring };
                    let input_bg = theme.background;

                    return div()
                        .id("entry-rename-cell")
                        .test_support()
                        .w_full()
                        .h(rems(1.5))
                        .rounded_sm()
                        .bg(input_bg)
                        .border_1()
                        .border_color(border_color)
                        .flex()
                        .items_center()
                        .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(|_ev, _win, cx| {
                            cx.stop_propagation();
                        })
                        .on_action(move |_: &Escape, window, cx| {
                            cx.stop_propagation();
                            if let Some(app) = app_for_esc.as_ref().and_then(WeakEntity::upgrade) {
                                app.update(cx, |app, cx| {
                                    app.cancel_inline_editor(
                                        InlineEditorKind::EntryRename,
                                        FocusPolicy::RestoreFileTable,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        })
                        .on_mouse_down_out(move |_ev, window, cx| {
                            if let Some(app) = app_for_out.as_ref().and_then(WeakEntity::upgrade) {
                                app.update(cx, |app, cx| {
                                    app.cancel_inline_editor(
                                        InlineEditorKind::EntryRename,
                                        FocusPolicy::KeepCurrent,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        })
                        .child(
                            Input::new(&rename_input)
                                .id("entry-rename-input")
                                .appearance(false)
                                .small()
                                .px_1()
                                .w_full()
                                .aria_label("Rename item"),
                        )
                        .into_any_element();
                }

                let name = entry.name.clone();
                let mut cell = div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .when(is_cut, |d| d.opacity(0.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_sm()
                            .text_color(fg)
                            .child(name),
                    );

                if entry.is_dir {
                    let entry_path = entry.path.clone();
                    let app = self.app.clone();
                    let armed_row = Rc::clone(&self.armed_row);
                    cell = cell.child(
                        pill_action_button(("row-open-tab", row_ix), muted_fg, cx)
                            .test_support()
                            .flex_shrink_0()
                            .on_mouse_down(MouseButton::Left, move |_ev, _win, cx| {
                                // Stop mouse-down propagation and clear `armed_row` so clicking
                                // "+Tab" neither arms the row nor allows a follow-up multi-click
                                // to activate a row in the current or destination tab.
                                armed_row.set(None);
                                cx.stop_propagation();
                            })
                            .on_click(move |ev, window, cx| {
                                // Plain `on_click` (not `cx.listener`) avoids leasing `TableState`
                                // while `open_or_focus_path` updates `file_table`.
                                cx.stop_propagation();
                                if ev.click_count() != 1 {
                                    return;
                                }
                                if let Some(app) = app.as_ref().and_then(WeakEntity::upgrade) {
                                    app.update(cx, |app, cx| {
                                        app.open_or_focus_path(&entry_path, window, cx);
                                    });
                                }
                            })
                            .child(ui_icon(IconName::Plus, Size::XSmall))
                            .child("Tab"),
                    );
                }

                cell.into_any_element()
            }
            FileColumn::Modified => div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .when(is_cut, |d| d.opacity(0.5))
                .text_xs()
                .text_color(muted_fg)
                .child(format_modified(entry.modified))
                .into_any_element(),
            FileColumn::Size => {
                let size_label = if entry.is_dir {
                    "Folder".to_string()
                } else {
                    format_size(entry.size)
                };
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .when(is_cut, |d| d.opacity(0.5))
                    .text_xs()
                    .text_color(muted_fg)
                    .child(size_label)
                    .into_any_element()
            }
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _cx: &App) -> Option<SharedString> {
        let entry = self.entry(row_ix)?;
        let &col = self.columns.get(col_ix)?;
        let text = match col {
            FileColumn::Type => {
                if entry.is_dir {
                    "Folder".to_string()
                } else {
                    "File".to_string()
                }
            }
            FileColumn::Name => entry.name.clone(),
            FileColumn::Modified => format_modified(entry.modified),
            FileColumn::Size => {
                if entry.is_dir {
                    "Folder".to_string()
                } else {
                    format_size(entry.size)
                }
            }
        };
        Some(text.into())
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        match &self.load_status {
            DirectoryLoadStatus::Error(err) => {
                let error_fg = theme.red;
                let error_bg = theme.red.opacity(0.12);
                let error_border = theme.red.opacity(0.3);
                div()
                    .id("file-list-error")
                    .test_support()
                    .m_4()
                    .p_3()
                    .rounded_md()
                    .bg(error_bg)
                    .border_1()
                    .border_color(error_border)
                    .text_sm()
                    .text_color(error_fg)
                    .child(err.clone())
                    .into_any_element()
            }
            DirectoryLoadStatus::Loading {
                show_indicator: true,
                ..
            } => div()
                .id("file-list-loading")
                .test_support()
                .p_6()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(Spinner::new().small().color(theme.muted_foreground))
                .child("Loading...")
                .into_any_element(),
            DirectoryLoadStatus::Loading {
                show_indicator: false,
                ..
            } => div().into_any_element(),
            DirectoryLoadStatus::Loaded if self.is_filtered() && !self.all_entries.is_empty() => {
                let query = self.filter_query.clone();
                let app = self.app.clone();
                div()
                    .id("file-list-no-matches")
                    .test_support()
                    .p_6()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!("No matching items for \"{query}\"."))
                    .child(
                        pill_action_button("file-list-clear-filter", theme.foreground, cx)
                            .test_support()
                            .on_click(move |_ev, window, cx| {
                                if let Some(app) = app.as_ref().and_then(WeakEntity::upgrade) {
                                    app.update(cx, |app, cx| {
                                        app.close_file_filter(window, cx);
                                    });
                                }
                            })
                            .child("Clear filter"),
                    )
                    .into_any_element()
            }
            DirectoryLoadStatus::Loaded => div()
                .id("file-list-empty")
                .test_support()
                .p_6()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("This folder is empty.")
                .into_any_element(),
        }
    }
}

/// Ephemeral per-tab file list view state preserved across tab and workspace switches.
///
/// Kept strictly in memory (never written to `session.json`). Stores a path rather than
/// a row index so selection restoration stays accurate if entries are added or removed
/// while another tab is active.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct TabFileViewState {
    pub(super) selected_path: Option<PathBuf>,
    pub(super) scroll_offset: Point<Pixels>,
    pub(super) filter_query: String,
}

/// In-memory map from globally unique `TabId` to its ephemeral file list view state.
#[derive(Debug, Default)]
pub(super) struct TabViewStateStore {
    states: HashMap<TabId, TabFileViewState>,
}

impl TabViewStateStore {
    pub(super) fn save(&mut self, tab_id: TabId, state: TabFileViewState) {
        self.states.insert(tab_id, state);
    }

    pub(super) fn get(&self, tab_id: TabId) -> Option<&TabFileViewState> {
        self.states.get(&tab_id)
    }

    pub(super) fn remove(&mut self, tab_id: TabId) {
        self.states.remove(&tab_id);
    }

    pub(super) fn remove_all(&mut self, tab_ids: impl IntoIterator<Item = TabId>) {
        for tab_id in tab_ids {
            self.states.remove(&tab_id);
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.states.len()
    }

    #[cfg(test)]
    pub(super) fn contains(&self, tab_id: TabId) -> bool {
        self.states.contains_key(&tab_id)
    }
}

/// Captures the active selection path and vertical/horizontal scroll offsets from `table`.
pub(super) fn capture_file_table_view_state(
    table: &TableState<FileTableDelegate>,
) -> TabFileViewState {
    let selected_path = table
        .selected_row()
        .and_then(|row_ix| table.delegate().entry(row_ix))
        .map(|entry| entry.path.clone());
    let scroll_y = table
        .vertical_scroll_handle
        .0
        .borrow()
        .base_handle
        .offset()
        .y;
    let scroll_x = table.horizontal_scroll_handle.offset().x;
    TabFileViewState {
        selected_path,
        scroll_offset: Point {
            x: scroll_x,
            y: scroll_y,
        },
        filter_query: table.delegate().filter_query().to_string(),
    }
}

/// Restores `state` onto `table`, or resets selection and scroll to origin when `state`
/// is `None` or the table currently has no entries (empty folder or read error).
pub(super) fn apply_file_table_view_state(
    table: &mut TableState<FileTableDelegate>,
    state: Option<&TabFileViewState>,
    cx: &mut Context<TableState<FileTableDelegate>>,
) {
    let Some(state) = state.filter(|_| table.delegate().entries_len() > 0) else {
        table.clear_selection(cx);
        reset_file_table_scroll(table);
        return;
    };

    let matched_row = state
        .selected_path
        .as_deref()
        .and_then(|path| table.delegate().find_row_by_path(path));
    if let Some(row_ix) = matched_row {
        table.set_selected_row(row_ix, cx);
    } else {
        table.clear_selection(cx);
    }

    let mut vertical = table.vertical_scroll_handle.0.borrow_mut();
    vertical.deferred_scroll_to_item = None;
    vertical.base_handle.set_offset(Point {
        x: px(0.0),
        y: state.scroll_offset.y,
    });
    drop(vertical);
    table.horizontal_scroll_handle.set_offset(Point {
        x: state.scroll_offset.x,
        y: px(0.0),
    });
}

/// Selects the row matching `path` and scrolls it into view.
///
/// Clears selection when `path` is not present in the current visible rows.
pub(super) fn select_and_scroll_to_path(
    table: &mut TableState<FileTableDelegate>,
    path: &Path,
    cx: &mut Context<TableState<FileTableDelegate>>,
) {
    if let Some(row_ix) = table.delegate().find_row_by_path(path) {
        table.set_selected_row(row_ix, cx);
        table.scroll_to_row(row_ix, cx);
    } else {
        table.clear_selection(cx);
    }
}

pub(super) fn reset_file_table_scroll(table: &mut TableState<FileTableDelegate>) {
    let mut vertical = table.vertical_scroll_handle.0.borrow_mut();
    vertical.deferred_scroll_to_item = None;
    vertical.base_handle.set_offset(Point::default());
    drop(vertical);
    table.horizontal_scroll_handle.set_offset(Point::default());
}

impl KuraApp {
    pub(super) fn render_file_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let active_dir = self
            .workspaces()
            .active_tab()
            .map(|tab| tab.current_path.clone());
        let file_table = self.file_table.clone();
        let app_weak = cx.weak_entity();

        div()
            .id("file-list-area")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(surface_colors(cx).file_list)
            .child(
                DataTable::new(&self.file_table)
                    .small()
                    .bordered(false)
                    .accessibility_label("Files"),
            )
            .context_menu(move |menu, _window, cx| {
                let clicked_entry = {
                    let table = file_table.read(cx);
                    table
                        .delegate()
                        .take_right_clicked_row()
                        .and_then(|row_ix| table.delegate().entry(row_ix).cloned())
                };
                if let Some(entry) = clicked_entry {
                    build_entry_context_menu(menu, &entry, app_weak.clone())
                } else if let Some(dir) = active_dir.as_ref() {
                    append_external_app_menu_items(
                        menu,
                        ExternalAppTarget::directory(dir.clone()),
                        app_weak.clone(),
                    )
                } else {
                    menu
                }
            })
    }
}

#[cfg(test)]
mod tests;
