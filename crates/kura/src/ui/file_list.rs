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
use kura_core::model::{FileEntry, format_modified, format_size};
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
mod tests {
    use super::{
        COL_MODIFIED_WIDTH, COL_NAME_WIDTH, COL_SIZE_WIDTH, COL_TYPE_WIDTH, FileColumn,
        FileTableDelegate,
    };
    use crate::ui::app::KuraApp;
    use crate::ui::test_helpers::{
        TempFixtureDir, open_test_app, open_test_app_with_options, open_test_app_with_session,
    };
    use gpui_kit::component::table::TableDelegate as _;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{
        App, Entity, InputEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
        MouseUpEvent, Pixels, Point, TestAppContext, Window, px, size,
    };
    use kura_core::model::{FileEntry, display_name_for_path, paths_equal};
    use kura_core::session::{PersistedTab, PersistedWorkspace, SessionData};
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::{Path, PathBuf};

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
        delegate.set_data(vec![entry], None);
        assert_eq!(delegate.entries_len(), 1);
        assert_eq!(
            delegate.entry(0).map(|e| e.name.as_str()),
            Some("notes.txt")
        );
        assert!(delegate.entry(1).is_none());

        delegate.set_data(Vec::new(), Some("Access denied".to_string()));
        assert_eq!(delegate.entries_len(), 0);
        assert_eq!(delegate.error_message(), Some("Access denied"));
    }

    #[gpui_kit::test]
    fn renders_four_columns_and_fixture_rows(cx: &mut TestAppContext) {
        let fixture = TempFixtureDir::new("render_rows");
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
        let fixture = TempFixtureDir::new("single_click");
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
        let fixture = TempFixtureDir::new("double_click");
        let sub_dir = fixture.path().join("nested");
        fs::create_dir(&sub_dir).expect("create subdir");
        let nested_file = sub_dir.join("inside.txt");
        fs::write(&nested_file, b"content").expect("write nested file");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

        vcx.update(|window, cx| {
            // Double-click directory row 0 -> emits `TableEvent::DoubleClickedRow(0)`.
            window.double_click(("file-row", 0usize), cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
        let fixture = TempFixtureDir::new("open_tab_btn");
        let sub_dir = fixture.path().join("projects");
        fs::create_dir(&sub_dir).expect("create subdir");
        fs::write(sub_dir.join("child.txt"), b"ok").expect("write child file");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[fixture.path()]);

        vcx.update(|window, cx| {
            assert_eq!(app.read(cx).workspaces().tab_count(), 1);
            window.click(("row-open-tab", 0usize), cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
                app.select_tab(original_tab_id, cx);
            });
            window.render_frame(cx);
            window.click(("row-open-tab", 0usize), cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
        let empty_dir = TempFixtureDir::new("empty_dir");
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
                app.select_tab(missing_tab_id, cx);
            });
            window.render_frame(cx);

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
        let dir_a = TempFixtureDir::new("tab_a");
        let dir_b = TempFixtureDir::new("tab_b");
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
                app.select_tab(tab_b_id, cx);
            });
            window.render_frame(cx);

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
        let fixture = TempFixtureDir::new("refresh_sync");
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
            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);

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
                app.select_tab(missing_tab_id, cx);
            });
            window.render_frame(cx);
            assert!(window.find("file-list-error").visible());
        });

        fs::create_dir(&missing_dir).expect("create previously missing dir");
        vcx.update(|window, cx| {
            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);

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
        let fixture = TempFixtureDir::new("long_and_narrow");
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
                "expected horizontal overflow in narrow window, got max_offset.x = {:?}",
                max_scroll_x
            );
        });
    }

    #[gpui_kit::test]
    fn file_opener_error_leaves_app_state_intact(cx: &mut TestAppContext) {
        let fixture = TempFixtureDir::new("opener_error");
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
        let fixture = TempFixtureDir::new("open_tab_dblclick_file");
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
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
                app.select_tab(original_tab_id, cx);
            });
            window.render_frame(cx);
            window.double_click(("row-open-tab", 0usize), cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
    fn double_clicking_open_tab_does_not_advance_into_destination_subfolder(
        cx: &mut TestAppContext,
    ) {
        let fixture = TempFixtureDir::new("open_tab_dblclick_dir");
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
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
                app.select_tab(original_tab_id, cx);
            });
            window.render_frame(cx);

            window.click(("row-open-tab", 0usize), cx);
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
        vcx.update(|window, cx| {
            window.render_frame(cx);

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
        let fixture = TempFixtureDir::new("nav_scroll_reset");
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

            app.update(cx, |app, cx| app.navigate_active(sub_dir.clone(), cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
            assert!(window.find(("file-row", 0usize)).visible());

            // Go Back -> resets scroll.
            scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.go_back(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

            // Go Forward -> resets scroll.
            scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.go_forward(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

            // Go Up -> resets scroll.
            scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.go_up(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

            // Navigate to empty folder -> resets scroll immediately even without uniform_list mounted.
            scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.navigate_active(empty_dir.clone(), cx));
            window.render_frame(cx);
            assert!(window.find("file-list-empty").visible());
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));

            // Return to root, scroll down, then navigate to missing folder (error view) -> resets scroll.
            app.update(cx, |app, cx| app.go_back(cx));
            window.render_frame(cx);
            scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.navigate_active(missing_dir.clone(), cx));
            window.render_frame(cx);
            assert!(window.find("file-list-error").visible());
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(file_table_horizontal_offset_x(&app, cx), px(0.0));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn tab_and_workspace_switches_reset_scroll_while_background_ops_preserve_it(
        cx: &mut TestAppContext,
    ) {
        let dir_a = TempFixtureDir::new("scroll_tab_a");
        let dir_b = TempFixtureDir::new("scroll_tab_b");
        let dir_c = TempFixtureDir::new("scroll_ws_c");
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

        vcx.update(|window, cx| {
            // Re-selecting the already-active tab or focusing its path must preserve scroll.
            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            let scrolled_y = file_table_vertical_offset_y(&app, cx);
            assert!(scrolled_y < px(0.0));

            let saves_before = saved_sessions.borrow().len();
            app.update(cx, |app, cx| app.select_tab(tab_a_id, cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_y);

            app.update(cx, |app, cx| {
                app.open_or_focus_path(dir_a.path().to_path_buf(), cx);
            });
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_y);
            assert_eq!(saved_sessions.borrow().len(), saves_before);

            // Switching to Tab B resets scroll to top and persists the session.
            app.update(cx, |app, cx| app.select_tab(tab_b_id, cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert_eq!(saved_sessions.borrow().len(), saves_before + 1);
            assert!(window.find(("file-row", 0usize)).visible());

            // Opening a new tab resets scroll to top.
            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.open_new_tab(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            let tab_c_id = app.read(cx).workspaces().active_tab_id();

            // Closing an inactive background tab preserves the active tab's scroll.
            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            let scrolled_c_y = file_table_vertical_offset_y(&app, cx);
            assert!(scrolled_c_y < px(0.0));
            app.update(cx, |app, cx| app.close_tab(tab_a_id, cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_c_y);

            // Closing the active tab switches to Tab B and resets scroll to top.
            app.update(cx, |app, cx| app.close_tab(tab_c_id, cx));
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b_id);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));

            // Switching workspace resets scroll to top.
            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.select_workspace(ws2_id, cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));

            // Deleting an inactive workspace preserves the active workspace's scroll.
            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            let scrolled_ws2_y = file_table_vertical_offset_y(&app, cx);
            assert!(scrolled_ws2_y < px(0.0));
            app.update(cx, |app, cx| app.delete_workspace(ws1_id, cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), scrolled_ws2_y);

            // Creating a workspace resets scroll; deleting that active workspace switches back and resets scroll.
            app.update(cx, |app, cx| app.create_new_workspace(window, cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            let ws3_id = app.read(cx).workspaces().active_workspace_id();

            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));
            app.update(cx, |app, cx| app.delete_workspace(ws3_id, cx));
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_workspace_id(), ws2_id);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn refresh_preserves_scroll_clamps_on_shrink_and_resets_after_empty(cx: &mut TestAppContext) {
        let fixture = TempFixtureDir::new("refresh_scroll");
        populate_numbered_files(fixture.path(), "item", 60);

        let (app, opened_files, mut vcx) =
            open_test_app_with_options(cx, &[fixture.path()], size(px(700.0), px(500.0)), false);

        vcx.update(|window, cx| {
            // In-place refresh with unchanged list length preserves both vertical and horizontal scroll.
            scroll_file_table(&app, px(-600.0), px(-200.0), window, cx);
            let y_before = file_table_vertical_offset_y(&app, cx);
            let x_before = file_table_horizontal_offset_x(&app, cx);
            assert!(y_before < px(0.0));
            assert!(x_before < px(0.0));

            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), y_before);
            assert_eq!(file_table_horizontal_offset_x(&app, cx), x_before);

            // Shrinking the folder below viewport height clamps vertical scroll cleanly to 0.
            for i in 5..60 {
                fs::remove_file(fixture.path().join(format!("item_{i:02}.txt")))
                    .expect("remove fixture file");
            }
            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert!(window.find(("file-row", 0usize)).visible());

            // Repopulate, scroll down, then empty the folder -> vertical scroll resets to 0
            // so stale offset does not resurface when files are later added back.
            populate_numbered_files(fixture.path(), "item", 60);
            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);
            scroll_file_table(&app, px(-600.0), px(0.0), window, cx);
            assert!(file_table_vertical_offset_y(&app, cx) < px(0.0));

            for i in 0..60 {
                fs::remove_file(fixture.path().join(format!("item_{i:02}.txt")))
                    .expect("remove all fixture files");
            }
            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);
            assert!(window.find("file-list-empty").visible());
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));

            populate_numbered_files(fixture.path(), "item", 60);
            app.update(cx, |app, cx| app.refresh_active_directory(cx));
            window.render_frame(cx);
            assert_eq!(file_table_vertical_offset_y(&app, cx), px(0.0));
            assert!(window.find(("file-row", 0usize)).visible());
            assert!(opened_files.borrow().is_empty());
        });
    }
}
