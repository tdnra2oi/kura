use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{pill_action_button, surface_colors};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, FontWeight, IntoElement, MouseButton, Pixels, Point, SharedString, Stateful,
    TestSupportExt as _, WeakEntity, Window, div, px,
};
use kura_core::format::{format_modified, format_size};
use kura_core::model::FileEntry;
use std::cell::Cell;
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

/// Table delegate backing Kura's file list via `gpui-kit`'s `DataTable`.
pub(super) struct FileTableDelegate {
    columns: Vec<FileColumn>,
    entries: Vec<FileEntry>,
    error_message: Option<String>,
    app: Option<WeakEntity<KuraApp>>,
    /// Row index that received a fresh left mouse-down (`click_count == 1`) on
    /// the current directory listing (excluding inline `+Tab` button presses).
    /// Multi-clicks (`click_count >= 2`) arriving on a different row or after a
    /// directory/tab reload are suppressed in capture phase before `TableState`
    /// or inline buttons can react.
    armed_row: Rc<Cell<Option<usize>>>,
}

impl FileTableDelegate {
    /// Creates a delegate bound to the parent `KuraApp` for inline row actions.
    pub(super) fn new(app: WeakEntity<KuraApp>) -> Self {
        Self {
            columns: FileColumn::default_columns(),
            entries: Vec::new(),
            error_message: None,
            app: Some(app),
            armed_row: Rc::new(Cell::new(None)),
        }
    }

    /// Replaces the displayed directory entries and optional error message.
    pub(super) fn set_data(&mut self, entries: Vec<FileEntry>, error_message: Option<String>) {
        self.entries = entries;
        self.error_message = error_message;
        self.armed_row.set(None);
    }

    /// Returns the number of entries currently loaded in the table.
    pub(super) fn entries_len(&self) -> usize {
        self.entries.len()
    }

    /// Returns the entry at `row_ix`, if in bounds.
    pub(super) fn entry(&self, row_ix: usize) -> Option<&FileEntry> {
        self.entries.get(row_ix)
    }

    #[cfg(test)]
    fn new_detached() -> Self {
        Self {
            columns: FileColumn::default_columns(),
            entries: Vec::new(),
            error_message: None,
            app: None,
            armed_row: Rc::new(Cell::new(None)),
        }
    }

    #[cfg(test)]
    pub(super) fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }
}

impl TableDelegate for FileTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.entries.len()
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
        _cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let armed_row = Rc::clone(&self.armed_row);
        let is_real_row = row_ix < self.entries.len();

        // Do not chain `.hover(...)` here: `TableState::render_table_row` already
        // attaches a hover style, and `gpui-pre` panics on duplicate `.hover(...)`.
        div()
            .id(("file-row", row_ix))
            .cursor_pointer()
            .capture_any_mouse_down(move |ev, _win, cx| {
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
        let Some(entry) = self.entries.get(row_ix) else {
            return div().into_any_element();
        };
        let Some(&col) = self.columns.get(col_ix) else {
            return div().into_any_element();
        };

        let theme = cx.theme();
        let fg = theme.foreground;
        let muted_fg = theme.muted_foreground;
        let dir_fg = theme.blue;

        match col {
            FileColumn::Type => {
                let (icon, color) = if entry.is_dir {
                    (IconName::Folder, dir_fg)
                } else {
                    (IconName::File, muted_fg)
                };
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(ui_icon(icon, Size::Medium).text_color(color))
                    .into_any_element()
            }
            FileColumn::Name => {
                let name = entry.name.clone();
                let mut cell = div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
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
                            .on_click(move |ev, _win, cx| {
                                // Plain `on_click` (not `cx.listener`) avoids leasing `TableState`
                                // while `open_or_focus_path` updates `file_table`.
                                cx.stop_propagation();
                                if ev.click_count() != 1 {
                                    return;
                                }
                                if let Some(app) = app.as_ref().and_then(WeakEntity::upgrade) {
                                    app.update(cx, |app, cx| {
                                        app.open_or_focus_path(entry_path.clone(), cx);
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
                    .text_xs()
                    .text_color(muted_fg)
                    .child(size_label)
                    .into_any_element()
            }
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _cx: &App) -> Option<SharedString> {
        let entry = self.entries.get(row_ix)?;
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
        if let Some(err) = &self.error_message {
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
        } else {
            div()
                .id("file-list-empty")
                .test_support()
                .p_6()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("This folder is empty.")
                .into_any_element()
        }
    }
}

/// Resets the file table's vertical and horizontal scroll positions to the origin
/// and cancels any queued deferred vertical scroll.
pub(super) fn reset_file_table_scroll(table: &mut TableState<FileTableDelegate>) {
    reset_file_table_vertical_scroll(table);
    table.horizontal_scroll_handle.set_offset(Point::default());
}

/// Resets only the file table's vertical scroll position and clears any deferred
/// scroll request (used when an in-place refresh transitions to an empty/error view).
pub(super) fn reset_file_table_vertical_scroll(table: &mut TableState<FileTableDelegate>) {
    let mut vertical = table.vertical_scroll_handle.0.borrow_mut();
    vertical.deferred_scroll_to_item = None;
    vertical.base_handle.set_offset(Point::default());
}

impl KuraApp {
    pub(super) fn render_file_area(&self, cx: &App) -> impl IntoElement + use<> {
        div()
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
    }
}

#[cfg(test)]
mod tests;
