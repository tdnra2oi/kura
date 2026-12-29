mod transfer;

pub(super) use transfer::{
    FileOpController, FileTrasher, default_file_clipboard, default_file_trasher,
};

use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{ghost_action_button, pill_action_button, surface_colors};
use super::transient_inputs::{FocusPolicy, InlineEditorKind};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, IntoElement, MouseButton, Subscription,
    TestSupportExt as _, Window, div, px, rems,
};
use kura_core::fs::{create_directory, rename_entry};
use std::path::{Path, PathBuf};

const NEW_FOLDER_INPUT_MAX_WIDTH: f32 = 360.0;

/// Holds the transient single-line input state for creating a new folder in the active directory.
///
/// Dropping this value releases its event subscription automatically via RAII.
pub(super) struct NewFolderEditor {
    input: Entity<InputState>,
    error_message: Option<String>,
    _subscription: Subscription,
}

impl NewFolderEditor {
    fn new(input: Entity<InputState>, subscription: Subscription) -> Self {
        Self {
            input,
            error_message: None,
            _subscription: subscription,
        }
    }

    pub(super) fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    pub(super) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    #[cfg(test)]
    pub(super) fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }
}

/// Holds the transient single-line input state for inline file/folder renaming in the file table.
///
/// Dropping this value releases its event subscription automatically via RAII.
pub(super) struct EntryRenameEditor {
    target_path: PathBuf,
    is_dir: bool,
    input: Entity<InputState>,
    error_message: Option<String>,
    _subscription: Subscription,
}

impl EntryRenameEditor {
    fn new(
        target_path: PathBuf,
        is_dir: bool,
        input: Entity<InputState>,
        subscription: Subscription,
    ) -> Self {
        Self {
            target_path,
            is_dir,
            input,
            error_message: None,
            _subscription: subscription,
        }
    }

    pub(super) fn target_path(&self) -> &Path {
        &self.target_path
    }

    pub(super) fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    pub(super) fn has_error(&self) -> bool {
        self.error_message.is_some()
    }

    pub(super) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    #[cfg(test)]
    pub(super) fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }
}

impl KuraApp {
    /// Opens the inline new-folder creation bar for the active directory.
    pub(super) fn start_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.inputs.new_folder_editor() {
            editor.input.update(cx, |state, cx| {
                state.select_all(window, cx);
                state.focus(window, cx);
            });
            return;
        }

        if self.workspaces().active_tab().is_none()
            || !self.file_table.read(cx).delegate().has_settled_entries()
        {
            return;
        }

        self.dismiss_inline_editor(FocusPolicy::KeepCurrent, window, cx);

        let input = cx.new(|cx| InputState::new(window, cx).placeholder("New folder name"));
        input.update(cx, |state, cx| {
            state.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_new_folder_input_event);

        self.inputs
            .set_new_folder_editor(NewFolderEditor::new(input, subscription));
        cx.notify();
    }

    /// Starts inline renaming for the currently selected file or folder in the file table.
    pub(super) fn start_rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = {
            let table = self.file_table.read(cx);
            table.selected_row().and_then(|row_ix| {
                table
                    .delegate()
                    .entry(row_ix)
                    .map(|entry| (row_ix, entry.path.clone(), entry.name.clone(), entry.is_dir))
            })
        };
        let Some((row_ix, target_path, current_name, is_dir)) = selected else {
            return;
        };

        if let Some(editor) = self.inputs.entry_rename_editor()
            && editor.target_path == target_path
        {
            editor.input.update(cx, |state, cx| {
                state.select_all(window, cx);
                state.focus(window, cx);
            });
            return;
        }

        self.dismiss_inline_editor(FocusPolicy::KeepCurrent, window, cx);

        self.file_table.update(cx, |table, cx| {
            table.scroll_to_row(row_ix, cx);
        });

        let input = cx.new(|cx| InputState::new(window, cx).placeholder("New name"));
        input.update(cx, |state, cx| {
            state.set_value(current_name, window, cx);
            state.select_all(window, cx);
            state.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_entry_rename_input_event);

        self.inputs.set_entry_rename_editor(EntryRenameEditor::new(
            target_path,
            is_dir,
            input,
            subscription,
        ));
        self.file_table.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(super) fn render_new_folder_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Some(editor) = self.inputs.new_folder_editor() else {
            return div().into_any_element();
        };

        let input = editor.input().clone();
        let error_message = editor.error_message.clone();
        let is_focused = input.focus_handle(cx).is_focused(window);

        let theme = cx.theme();
        let bar_bg = surface_colors(cx).tab_active;
        let input_bg = theme.background;
        let border = theme.border;
        let input_border = if error_message.is_some() {
            theme.red
        } else if is_focused {
            theme.ring
        } else {
            border
        };

        let input_for_submit = input.clone();

        div()
            .id("new-folder-bar")
            .test_support()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.cancel_inline_editor(
                    InlineEditorKind::NewFolder,
                    FocusPolicy::RestoreFileTable,
                    window,
                    cx,
                );
            }))
            .on_mouse_down_out(cx.listener(|this, _ev, window, cx| {
                this.cancel_inline_editor(
                    InlineEditorKind::NewFolder,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
            }))
            .child(
                div()
                    .px_3()
                    .py_1p5()
                    .bg(bar_bg)
                    .border_b_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .max_w(px(NEW_FOLDER_INPUT_MAX_WIDTH))
                                    .px_2()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(input_bg)
                                    .border_1()
                                    .border_color(input_border)
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        ui_icon(IconName::FolderPlus, Size::Small)
                                            .text_color(theme.blue),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .h(rems(1.5))
                                            .flex()
                                            .items_center()
                                            .child(
                                                Input::new(&input)
                                                    .id("new-folder-input")
                                                    .appearance(false)
                                                    .small()
                                                    .w_full()
                                                    .aria_label("New folder name"),
                                            ),
                                    ),
                            )
                            .child(
                                pill_action_button("new-folder-submit", theme.foreground, cx)
                                    .test_support()
                                    .flex_shrink_0()
                                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(cx.listener(move |this, _ev, window, cx| {
                                        cx.stop_propagation();
                                        this.submit_new_folder(&input_for_submit, window, cx);
                                    }))
                                    .child("Create"),
                            ),
                    )
                    .child(
                        ghost_action_button("new-folder-cancel", cx)
                            .aria_label("Cancel new folder")
                            .test_support()
                            .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(|this, _ev, window, cx| {
                                cx.stop_propagation();
                                this.cancel_inline_editor(
                                    InlineEditorKind::NewFolder,
                                    FocusPolicy::RestoreFileTable,
                                    window,
                                    cx,
                                );
                            }))
                            .child(ui_icon(IconName::Close, Size::XSmall)),
                    ),
            )
            .when_some(error_message, |d, err| {
                d.child(render_inline_error_strip("new-folder-error", err, cx))
            })
            .into_any_element()
    }

    pub(super) fn render_entry_rename_error(&self, cx: &App) -> impl IntoElement + use<> {
        let Some(err) = self
            .inputs
            .entry_rename_editor()
            .and_then(|editor| editor.error_message.clone())
        else {
            return div().into_any_element();
        };

        render_inline_error_strip("entry-rename-error", err, cx)
    }

    fn on_new_folder_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                if let Some(editor) = self.inputs.new_folder_editor_mut()
                    && editor.error_message.take().is_some()
                {
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } => {
                self.submit_new_folder(input, window, cx);
            }
            InputEvent::Blur => {
                self.cancel_inline_editor(
                    InlineEditorKind::NewFolder,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
            }
            InputEvent::Focus => {}
        }
    }

    fn submit_new_folder(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(parent_dir) = self
            .workspaces()
            .active_tab()
            .map(|tab| tab.current_path.clone())
        else {
            return;
        };

        let raw_name = input.read(cx).value().to_string();
        match create_directory(&parent_dir, &raw_name) {
            Ok(created_path) => {
                tracing::debug!(path = %created_path.display(), "Created directory");
                self.cancel_inline_editor(
                    InlineEditorKind::NewFolder,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
                self.reload_active_and_select_path(created_path, true, window, cx);
                self.focus_file_table(window, cx);
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to create directory");
                if let Some(editor) = self.inputs.new_folder_editor_mut() {
                    editor.error_message = Some(err.to_string());
                    editor.input.update(cx, |state, cx| state.focus(window, cx));
                    cx.notify();
                }
            }
        }
    }

    fn on_entry_rename_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                if let Some(editor) = self.inputs.entry_rename_editor_mut()
                    && editor.error_message.take().is_some()
                {
                    self.file_table.update(cx, |_, cx| cx.notify());
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } => {
                self.submit_entry_rename(input, window, cx);
            }
            InputEvent::Blur => {
                self.cancel_inline_editor(
                    InlineEditorKind::EntryRename,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
            }
            InputEvent::Focus => {}
        }
    }

    fn submit_entry_rename(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((source_path, is_dir)) = self
            .inputs
            .entry_rename_editor()
            .map(|editor| (editor.target_path.clone(), editor.is_dir))
        else {
            return;
        };

        let raw_new_name = input.read(cx).value().to_string();
        match rename_entry(&source_path, &raw_new_name) {
            Ok(None) => {
                self.cancel_inline_editor(
                    InlineEditorKind::EntryRename,
                    FocusPolicy::RestoreFileTable,
                    window,
                    cx,
                );
            }
            Ok(Some(renamed_path)) => {
                tracing::debug!(
                    from = %source_path.display(),
                    to = %renamed_path.display(),
                    "Renamed entry"
                );
                self.cancel_inline_editor(
                    InlineEditorKind::EntryRename,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
                self.reload_active_and_select_path(renamed_path, is_dir, window, cx);
                self.focus_file_table(window, cx);
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to rename entry");
                if let Some(editor) = self.inputs.entry_rename_editor_mut() {
                    editor.error_message = Some(err.to_string());
                    editor.input.update(cx, |state, cx| state.focus(window, cx));
                    self.file_table.update(cx, |_, cx| cx.notify());
                    cx.notify();
                }
            }
        }
    }
}

fn render_inline_error_strip(id: &'static str, message: String, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let error_fg = theme.red;
    let error_bg = theme.red.opacity(0.12);
    let error_border = theme.red.opacity(0.3);
    let muted_fg = theme.muted_foreground;

    div()
        .id(id)
        .test_support()
        .px_3()
        .py_1()
        .bg(error_bg)
        .border_b_1()
        .border_color(error_border)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .text_xs()
        .text_color(error_fg)
        .child(div().flex_1().min_w_0().truncate().child(message))
        .child(
            div()
                .flex_shrink_0()
                .text_color(muted_fg)
                .child("Esc to cancel"),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{
        flush_async, open_test_app, open_test_app_with_workspace, temp_fixture_dir,
        workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Focusable as _, TestAppContext};
    use kura_core::path::paths_equal;
    use std::fs;

    #[gpui_kit::test]
    fn create_folder_via_shortcut_and_toolbar_creates_selects_and_cancels_cleanly(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("fops_mkdir");
        fs::write(dir.path().join("existing.txt"), b"x").expect("write existing.txt");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        // 1. Ctrl+Shift+N -> type name -> Enter creates folder, selects it, restores focus.
        vcx.update(|window, cx| {
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            assert!(window.find("new-folder-bar").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .new_folder_editor()
                    .expect("new folder editor")
                    .is_focused(window, cx)
            );
            window.input("設計資料", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.new_folder_editor().is_none());
            assert!(dir.path().join("設計資料").is_dir());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            let table = app.read(cx).file_table.read(cx);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("created folder selected");
            assert_eq!(selected.name, "設計資料");
            assert!(selected.is_dir);

            // 2. Toolbar button -> type name -> click Create button.
            window.click("toolbar-new-folder", cx);
            window.render_frame(cx);
            assert!(window.find("new-folder-bar").visible());
            window.input("assets", cx);
            window.click("new-folder-submit", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(dir.path().join("assets").is_dir());
            let table = app.read(cx).file_table.read(cx);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("assets folder selected");
            assert_eq!(selected.name, "assets");

            // 3. Escape cancels without creating anything on disk and restores focus.
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.input("should_not_exist", cx);
            window.press("escape", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.new_folder_editor().is_none());
            assert!(!dir.path().join("should_not_exist").exists());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // 4. Clicking outside cancels without creating anything on disk.
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.input("also_not_created", cx);
            window.click(("file-row", 0usize), cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.new_folder_editor().is_none());
            assert!(!dir.path().join("also_not_created").exists());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn create_folder_shows_errors_for_empty_invalid_and_duplicate_names_then_recovers(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("fops_mkdir_err");
        fs::create_dir(dir.path().join("docs")).expect("create docs");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        // Empty submit -> error banner, input stays open.
        vcx.update(|window, cx| {
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("new-folder-error").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .new_folder_editor()
                    .and_then(|e| e.error_message())
                    .is_some_and(|msg| msg.contains("empty"))
            );

            // Typing clears error; invalid char ':' fails again.
            window.input("bad:name", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("new-folder-error").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .new_folder_editor()
                    .and_then(|e| e.error_message())
                    .is_some_and(|msg| msg.contains(':'))
            );

            // Duplicate name fails with "already exists".
            window.press("ctrl-a", cx);
            window.input("docs", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("new-folder-error").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .new_folder_editor()
                    .and_then(|e| e.error_message())
                    .is_some_and(|msg| msg.contains("already exists"))
            );

            // Recover with a valid unique name.
            window.press("ctrl-a", cx);
            window.input("docs_v2", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.new_folder_editor().is_none());
            assert!(dir.path().join("docs_v2").is_dir());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn rename_selected_file_and_folder_via_f2_and_toolbar_without_activating_row(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("fops_rename");
        fs::create_dir(dir.path().join("alpha_dir")).expect("create alpha_dir");
        fs::write(dir.path().join("note.txt"), b"hello").expect("write note.txt");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        // F2 with no selection is a no-op.
        vcx.update(|window, cx| {
            window.press("f2", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_none());

            // Row 0 is `alpha_dir`, Row 1 is `note.txt`. Select `note.txt` and press F2.
            window.press("down", cx);
            window.press("down", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(1));

            window.press("f2", cx);
            window.render_frame(cx);
            assert!(window.find("entry-rename-cell").visible());

            // Replace selected name and press Enter: must rename and NOT open the file!
            window.input("memo.txt", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_none());
            assert!(!dir.path().join("note.txt").exists());
            assert_eq!(
                fs::read(dir.path().join("memo.txt")).expect("read memo.txt"),
                b"hello"
            );
            assert!(
                opened_files.borrow().is_empty(),
                "Enter inside inline rename must not activate the file"
            );
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            let table = app.read(cx).file_table.read(cx);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("renamed file selected");
            assert_eq!(selected.name, "memo.txt");

            // Select `alpha_dir` (row 0) and click toolbar Rename button.
            window.press("up", cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
            window.click("toolbar-rename", cx);
            window.render_frame(cx);
            assert!(window.find("entry-rename-cell").visible());
            window.input("beta_dir", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(dir.path().join("beta_dir").is_dir());
            assert!(!dir.path().join("alpha_dir").exists());
            // Still in `dir` — Enter did NOT navigate into the renamed folder.
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir.path()
            ));

            // Escape cancels rename and restores focus to file_table.
            window.press("f2", cx);
            window.render_frame(cx);
            window.input("discarded_name", cx);
            window.press("escape", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_none());
            assert!(dir.path().join("beta_dir").is_dir());
            assert!(!dir.path().join("discarded_name").exists());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // Pressing Enter without changing the name closes rename cleanly as a no-op.
            window.press("f2", cx);
            window.render_frame(cx);
            assert!(window.find("entry-rename-cell").visible());
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_none());
            assert!(dir.path().join("beta_dir").is_dir());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn rename_errors_protect_duplicates_and_support_windows_case_only_rename(
        cx: &mut TestAppContext,
    ) {
        let dir = temp_fixture_dir("fops_rename_err");
        fs::write(dir.path().join("alpha.txt"), b"aaa").expect("write alpha.txt");
        fs::write(dir.path().join("beta.txt"), b"bbb").expect("write beta.txt");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        // Select alpha.txt (row 0), try renaming to existing beta.txt -> error, beta.txt intact.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("f2", cx);
            window.render_frame(cx);
            window.input("beta.txt", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("entry-rename-error").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .entry_rename_editor()
                    .and_then(|e| e.error_message())
                    .is_some_and(|msg| msg.contains("already exists"))
            );
            assert_eq!(
                fs::read(dir.path().join("beta.txt")).expect("beta intact"),
                b"bbb"
            );

            // Change to invalid name with slash -> error persists with new message.
            window.press("ctrl-a", cx);
            window.input("sub/file.txt", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("entry-rename-error").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .entry_rename_editor()
                    .and_then(|e| e.error_message())
                    .is_some_and(|msg| msg.contains('/'))
            );

            // Case-only rename (`alpha.txt` -> `Alpha.txt`) succeeds on Windows.
            window.press("ctrl-a", cx);
            window.input("Alpha.txt", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_none());
            let table = app.read(cx).file_table.read(cx);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("case-renamed entry selected");
            assert_eq!(selected.name, "Alpha.txt");
            assert_eq!(
                fs::read(dir.path().join("Alpha.txt")).expect("read Alpha.txt"),
                b"aaa"
            );
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn file_ops_isolate_backspace_preserve_active_filter_and_cancel_on_tab_switch(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("fops_iso");
        let dir_a = root.path().join("dir_a");
        let dir_b = root.path().join("dir_b");
        fs::create_dir(&dir_a).expect("create dir_a");
        fs::create_dir(&dir_b).expect("create dir_b");
        fs::write(dir_a.join("alpha.txt"), b"a").expect("write alpha.txt");
        fs::write(dir_b.join("b.txt"), b"b").expect("write b.txt");

        let ws = workspace_from_paths(&[], &[&dir_a, &dir_b]);
        let (app, _saved, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // 1. Backspace at cursor 0 in New Folder input must NOT navigate up to `root`.
        vcx.update(|window, cx| {
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.press("backspace", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &dir_a
            ));

            // Switching tabs via Ctrl+Tab cancels New Folder without creating anything.
            window.input("never_created", cx);
            window.press("ctrl-tab", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.new_folder_editor().is_none());
            assert!(!dir_a.join("never_created").exists());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // Switch back to dir_a, test EntryRename cursor-0 Backspace isolation and Ctrl+Tab cancel.
            window.press("ctrl-shift-tab", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("f2", cx);
            window.render_frame(cx);
            assert!(window.find("entry-rename-cell").visible());
            // Delete selected text, then press Backspace at cursor 0 -> must NOT navigate up.
            window.press("backspace", cx);
            window.press("backspace", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &dir_a
            ));

            // Ctrl+Tab cancels EntryRename without renaming on disk and restores focus to file_table.
            window.input("not_applied.txt", cx);
            window.press("ctrl-tab", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.entry_rename_editor().is_none());
            assert!(dir_a.join("alpha.txt").is_file());
            assert!(!dir_a.join("not_applied.txt").exists());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // Switch back to dir_a and apply a filter for "alpha".
            window.press("ctrl-shift-tab", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("alpha", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).file_table.read(cx).delegate().is_filtered());

            // Create "zebra" which does NOT match "alpha" -> active filter stays intact.
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.input("zebra", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(dir_a.join("zebra").is_dir());
            assert!(app.read(cx).file_table.read(cx).delegate().is_filtered());
            assert!(app.read(cx).inputs.file_filter().is_some());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // Create "alpha_dir" which DOES match "alpha" -> filter stays intact and new folder is selected.
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.input("alpha_dir", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).file_table.read(cx).delegate().is_filtered());
            assert!(app.read(cx).inputs.file_filter().is_some());
            let table = app.read(cx).file_table.read(cx);
            assert_eq!(table.delegate().entries_len(), 2);
            let selected = table
                .selected_row()
                .and_then(|ix| table.delegate().entry(ix))
                .expect("alpha_dir selected");
            assert_eq!(selected.name, "alpha_dir");
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn file_ops_render_cleanly_in_light_and_dark_themes(cx: &mut TestAppContext) {
        let dir = temp_fixture_dir("fops_theme");
        fs::write(dir.path().join("sample.txt"), b"x").expect("write sample.txt");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir.path()]);

        // Trigger new-folder error and render in Light and Dark modes.
        vcx.update(|window, cx| {
            window.press("ctrl-shift-n", cx);
            window.render_frame(cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            Theme::change(ThemeMode::Light, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("new-folder-bar").visible());
            assert!(window.find("new-folder-error").visible());

            Theme::change(ThemeMode::Dark, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("new-folder-bar").visible());
            assert!(window.find("new-folder-error").visible());

            window.press("escape", cx);
        });

        // Trigger entry-rename error and render in Light and Dark modes.
        vcx.update(|window, cx| {
            window.press("down", cx);
            window.press("f2", cx);
            window.render_frame(cx);
            window.input("bad:name", cx);
            window.press("enter", cx);
        });
        vcx.update(|window, cx| {
            Theme::change(ThemeMode::Light, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("entry-rename-cell").visible());
            assert!(window.find("entry-rename-error").visible());

            Theme::change(ThemeMode::Dark, Some(window), cx);
            window.render_frame(cx);
            assert!(window.find("entry-rename-cell").visible());
            assert!(window.find("entry-rename-error").visible());

            assert!(app.read(cx).inputs.entry_rename_editor().is_some());
            assert!(opened_files.borrow().is_empty());
        });
    }
}
