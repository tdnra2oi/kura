use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{icon_button, icon_toggle_button, surface_colors};
use super::transient_inputs::{FocusPolicy, InlineEditorKind};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, AvailableSpace, Bounds, Context, Element, ElementId, Entity,
    Focusable as _, GlobalElementId, InspectorElementId, IntoElement, LayoutId, MouseButton,
    Pixels, SharedString, Style, Subscription, TestSupportExt as _, TextRun, WeakEntity, Window,
    div, px, relative, rems, size,
};
use kura_core::fs::validate_directory_path;
use kura_core::path::{parse_address_input, path_breadcrumbs};
use std::panic::Location;
use std::path::PathBuf;

/// Holds the transient single-line input state for direct path editing in the address bar.
///
/// Dropping this value releases its event subscription automatically, preventing
/// stale `Blur` callbacks from firing after cancel, submit, or unmount.
pub(super) struct AddressBarEditor {
    input: Entity<InputState>,
    error_message: Option<String>,
    _subscription: Subscription,
}

impl AddressBarEditor {
    fn new(input: Entity<InputState>, subscription: Subscription) -> Self {
        Self {
            input,
            error_message: None,
            _subscription: subscription,
        }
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
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(active) = self.workspaces().active_tab() else {
            return div().into_any_element();
        };

        let can_back = !active.back_stack.is_empty();
        let can_forward = !active.forward_stack.is_empty();
        let can_up = self.workspaces().can_go_up();
        let has_settled_entries = self.file_table.read(cx).delegate().has_settled_entries();
        let has_selection = self.file_table.read(cx).selected_row().is_some();
        let is_file_op_busy = self.file_ops.is_busy();
        let can_create_folder = has_settled_entries;
        let can_rename = has_selection;
        let can_copy_cut_delete = has_selection && !is_file_op_busy;
        let can_paste =
            has_settled_entries && !is_file_op_busy && self.file_ops.has_clipboard_files();
        let is_bookmarked = self.workspaces().is_active_bookmarked();
        let breadcrumbs = path_breadcrumbs(&active.current_path);
        let app_weak = cx.weak_entity();

        let theme = cx.theme();
        let toolbar_bg = surface_colors(cx).tab_active;
        let border = theme.border;
        let main_bg = theme.background;
        let error_fg = theme.red;
        let error_bg = theme.red.opacity(0.12);
        let error_border = theme.red.opacity(0.3);
        let muted_fg = theme.muted_foreground;
        let focus_ring = theme.ring;
        let error_message = self
            .inputs
            .address_bar_editor()
            .and_then(|editor| editor.error_message.clone());

        let address_bar = if let Some(editor) = self.inputs.address_bar_editor() {
            let bar_border = if editor.error_message.is_some() {
                error_fg
            } else {
                focus_ring
            };
            div()
                .id("breadcrumb-bar")
                .test_support()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .px_1()
                .py_1()
                .rounded_md()
                .bg(main_bg)
                .border_1()
                .border_color(bar_border)
                .flex()
                .items_center()
                .on_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.cancel_inline_editor(
                        InlineEditorKind::AddressBar,
                        FocusPolicy::RestoreFileTable,
                        window,
                        cx,
                    );
                }))
                .on_mouse_down_out(cx.listener(|this, _ev, window, cx| {
                    this.cancel_inline_editor(
                        InlineEditorKind::AddressBar,
                        FocusPolicy::KeepCurrent,
                        window,
                        cx,
                    );
                }))
                .child(
                    div().w_full().h(rems(1.5)).flex().items_center().child(
                        Input::new(&editor.input)
                            .id("address-bar-input")
                            .appearance(false)
                            .small()
                            .w_full()
                            .aria_label("Address bar"),
                    ),
                )
                .into_any_element()
        } else {
            div()
                .id("breadcrumb-bar")
                .test_support()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .px_1()
                .py_1()
                .rounded_md()
                .bg(main_bg)
                .border_1()
                .border_color(border)
                .cursor_text()
                .flex()
                .items_center()
                .on_click(cx.listener(|this, _ev, window, cx| {
                    this.start_address_bar_edit(window, cx);
                }))
                .child(BreadcrumbRow {
                    breadcrumbs,
                    app_weak,
                })
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("toolbar")
                    .test_support()
                    .px_1p5()
                    .py_2()
                    .bg(toolbar_bg)
                    .border_b_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .gap_1()
                    // History & parent navigation group
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_0p5()
                            // Back
                            .child(
                                icon_button("nav-back", can_back, cx)
                                    .aria_label("Back")
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, window, cx| {
                                        this.go_back(window, cx);
                                    }))
                                    .child(ui_icon(IconName::ArrowLeft, Size::Medium)),
                            )
                            // Forward
                            .child(
                                icon_button("nav-forward", can_forward, cx)
                                    .aria_label("Forward")
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, window, cx| {
                                        this.go_forward(window, cx);
                                    }))
                                    .child(ui_icon(IconName::ArrowRight, Size::Medium)),
                            )
                            // Up
                            .child(
                                icon_button("nav-up", can_up, cx)
                                    .aria_label("Up")
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, window, cx| {
                                        this.go_up(window, cx);
                                    }))
                                    .child(ui_icon(IconName::ArrowUp, Size::Medium)),
                            ),
                    )
                    // Address bar (breadcrumbs or direct path input)
                    .child(address_bar)
                    // Folder & view action group
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_0p5()
                            // Create new folder in active directory
                            .child(
                                icon_button("toolbar-new-folder", can_create_folder, cx)
                                    .aria_label("New folder")
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, window, cx| {
                                        this.start_new_folder(window, cx);
                                    }))
                                    .child(ui_icon(IconName::FolderPlus, Size::Small)),
                            )
                            // Rename selected item
                            .child(
                                icon_button("toolbar-rename", can_rename, cx)
                                    .aria_label("Rename")
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, window, cx| {
                                        this.start_rename_selected(window, cx);
                                    }))
                                    .child(ui_icon(IconName::Pencil, Size::Small)),
                            )
                            // Filter toggle for active folder
                            .child(
                                icon_toggle_button(
                                    "toolbar-filter",
                                    self.inputs.has_file_filter(),
                                    cx,
                                )
                                .aria_label("Filter")
                                .test_support()
                                .on_click(cx.listener(|this, _ev, window, cx| {
                                    this.toggle_file_filter(window, cx);
                                }))
                                .child(ui_icon(IconName::Search, Size::Small)),
                            )
                            // Bookmark toggle for active folder
                            .child({
                                let (icon, label) = if is_bookmarked {
                                    (IconName::StarFill, "Bookmarked")
                                } else {
                                    (IconName::Star, "Bookmark")
                                };
                                icon_toggle_button("toolbar-bookmark", is_bookmarked, cx)
                                    .aria_label(label)
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.toggle_active_bookmark(cx);
                                    }))
                                    .child(ui_icon(icon, Size::Small))
                            })
                            // Refresh
                            .child(
                                icon_button("toolbar-refresh", true, cx)
                                    .aria_label("Refresh")
                                    .test_support()
                                    .on_click(cx.listener(|this, _ev, window, cx| {
                                        this.refresh_active_directory(window, cx);
                                    }))
                                    .child(ui_icon(IconName::RefreshCw, Size::Small)),
                            )
                            // More actions menu (Copy / Cut / Paste / Delete)
                            .child({
                                let app_for_menu = cx.weak_entity();
                                Button::new("toolbar-file-ops")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Ellipsis)
                                    .dropdown_menu(move |menu, _window, _cx| {
                                        let app_copy = app_for_menu.clone();
                                        let app_cut = app_for_menu.clone();
                                        let app_paste = app_for_menu.clone();
                                        let app_delete = app_for_menu.clone();
                                        menu.item(
                                            PopupMenuItem::new("Copy (Ctrl+C)")
                                                .icon(IconName::Copy)
                                                .disabled(!can_copy_cut_delete)
                                                .on_click(move |_ev, _window, cx| {
                                                    if let Some(app) = app_copy.upgrade() {
                                                        app.update(cx, |app, cx| {
                                                            app.copy_selected_entry(cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("Cut (Ctrl+X)")
                                                .icon(IconName::Scissors)
                                                .disabled(!can_copy_cut_delete)
                                                .on_click(move |_ev, _window, cx| {
                                                    if let Some(app) = app_cut.upgrade() {
                                                        app.update(cx, |app, cx| {
                                                            app.cut_selected_entry(cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .item(
                                            PopupMenuItem::new("Paste (Ctrl+V)")
                                                .icon(IconName::ClipboardPaste)
                                                .disabled(!can_paste)
                                                .on_click(move |_ev, window, cx| {
                                                    if let Some(app) = app_paste.upgrade() {
                                                        app.update(cx, |app, cx| {
                                                            app.paste_entries(window, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                        .separator()
                                        .item(
                                            PopupMenuItem::new("Delete (Del)")
                                                .icon(IconName::Trash)
                                                .disabled(!can_copy_cut_delete)
                                                .on_click(move |_ev, window, cx| {
                                                    if let Some(app) = app_delete.upgrade() {
                                                        app.update(cx, |app, cx| {
                                                            app.delete_selected_entry(window, cx);
                                                        });
                                                    }
                                                }),
                                        )
                                    })
                                    .anchor(Anchor::TopRight)
                            }),
                    ),
            )
            .when_some(error_message, |d, err| {
                d.child(
                    div()
                        .id("address-bar-error")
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
                        .child(div().flex_1().min_w_0().truncate().child(err))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(muted_fg)
                                .child("Esc to cancel"),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn start_address_bar_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.inputs.address_bar_editor() {
            editor.input.update(cx, |state, cx| {
                state.select_all(window, cx);
                state.focus(window, cx);
            });
            return;
        }

        self.dismiss_inline_editor(FocusPolicy::KeepCurrent, window, cx);
        let Some(current_path) = self
            .workspaces()
            .active_tab()
            .map(|tab| tab.current_path.display().to_string())
        else {
            return;
        };

        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Enter folder path"));
        input.update(cx, |state, cx| {
            state.set_value(current_path, window, cx);
            state.select_all(window, cx);
            state.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_address_bar_input_event);

        self.inputs
            .set_address_bar_editor(AddressBarEditor::new(input, subscription));
        cx.notify();
    }

    fn on_address_bar_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                if let Some(editor) = self.inputs.address_bar_editor_mut()
                    && editor.error_message.take().is_some()
                {
                    cx.notify();
                }
            }
            InputEvent::PressEnter { .. } => {
                self.submit_address_bar_edit(input, window, cx);
            }
            InputEvent::Blur => {
                self.cancel_inline_editor(
                    InlineEditorKind::AddressBar,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
            }
            InputEvent::Focus => {}
        }
    }

    fn submit_address_bar_edit(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let base_dir = self
            .workspaces()
            .active_tab()
            .map_or_else(PathBuf::new, |tab| tab.current_path.clone());

        let Some(candidate) = parse_address_input(&raw, &base_dir) else {
            self.cancel_inline_editor(
                InlineEditorKind::AddressBar,
                FocusPolicy::RestoreFileTable,
                window,
                cx,
            );
            return;
        };

        match validate_directory_path(&candidate) {
            Ok(valid_dir) => {
                self.cancel_inline_editor(
                    InlineEditorKind::AddressBar,
                    FocusPolicy::KeepCurrent,
                    window,
                    cx,
                );
                self.navigate_active(&valid_dir, window, cx);
                self.focus_file_table(window, cx);
                cx.notify();
            }
            Err(err) => {
                if let Some(editor) = self.inputs.address_bar_editor_mut() {
                    editor.error_message = Some(err.to_string());
                    cx.notify();
                }
            }
        }
    }
}

/// Single-pass breadcrumb row that collapses leading segments into an overflow
/// dropdown menu based on the actual resolved container width during prepaint.
struct BreadcrumbRow {
    breadcrumbs: Vec<(String, PathBuf)>,
    app_weak: WeakEntity<KuraApp>,
}

impl Element for BreadcrumbRow {
    type RequestLayoutState = ();
    type PrepaintState = AnyElement;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            ..Default::default()
        };
        style.min_size.width = px(0.0).into();
        style.size.width = relative(1.0).into();
        style.size.height = rems(1.5).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let available_width = f32::from(bounds.size.width);
        let rem = f32::from(window.rem_size());
        let font_size = px(0.875 * rem);
        let font = window.text_style().font();
        let color = cx.theme().foreground;
        // Horizontal padding (`px_1p5` = 0.375rem each side) plus 1px rounding buffer.
        let pill_padding_x = 0.75 * rem + 1.0;

        let segment_widths: Vec<f32> = self
            .breadcrumbs
            .iter()
            .map(|(label, _)| {
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped =
                    window
                        .text_system()
                        .shape_line(label.clone().into(), font_size, &[run], None);
                f32::from(shaped.width).ceil() + pill_padding_x
            })
            .collect();

        // Separator (`ChevronRight` Size::XSmall = 0.75rem) plus both `gap_1` (0.25rem) margins.
        let separator_width = 1.25 * rem;
        // Overflow button (`Button::small` icon-only = `size_6` = 1.5rem).
        let overflow_button_width = 1.5 * rem;
        let collapsed_count = compute_collapsed_count(
            &segment_widths,
            available_width,
            separator_width,
            overflow_button_width,
        );

        let mut row = build_breadcrumb_row(&self.breadcrumbs, collapsed_count, &self.app_weak, cx);
        row.layout_as_root(
            size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::Definite(bounds.size.height),
            ),
            window,
            cx,
        );
        row.prepaint_at(bounds.origin, window, cx);
        row
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        row: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        row.paint(window, cx);
    }
}

fn build_breadcrumb_row(
    breadcrumbs: &[(String, PathBuf)],
    collapsed_count: usize,
    app_weak: &WeakEntity<KuraApp>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let fg = theme.foreground;
    let dim_fg = theme.muted_foreground.opacity(0.6);
    let hover_bg = theme.list_hover;
    let total = breadcrumbs.len();

    let mut children: Vec<AnyElement> = Vec::new();

    if collapsed_count > 0 {
        let collapsed_items: Vec<(SharedString, PathBuf)> = breadcrumbs[..collapsed_count]
            .iter()
            .map(|(label, path)| (label.clone().into(), path.clone()))
            .collect();
        let app_weak_for_menu = app_weak.clone();

        children.push(
            div()
                .id("crumb-overflow-wrap")
                .flex_shrink_0()
                .flex()
                .items_center()
                .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                    cx.stop_propagation();
                })
                .on_click(|_ev, _win, cx| {
                    cx.stop_propagation();
                })
                .child(
                    Button::new("crumb-overflow")
                        .small()
                        .ghost()
                        .icon(IconName::Ellipsis)
                        .dropdown_menu(move |mut menu, _window, _cx| {
                            menu = menu.scrollable(true);
                            for (label, path) in &collapsed_items {
                                let path = path.clone();
                                let app_weak = app_weak_for_menu.clone();
                                menu = menu.item(PopupMenuItem::new(label.clone()).on_click(
                                    move |_ev, window, cx| {
                                        if let Some(app) = app_weak.upgrade() {
                                            app.update(cx, |app, cx| {
                                                app.navigate_active(&path, window, cx);
                                            });
                                        }
                                    },
                                ));
                            }
                            menu
                        })
                        .anchor(Anchor::TopLeft),
                )
                .into_any_element(),
        );
        children.push(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(ui_icon(IconName::ChevronRight, Size::XSmall).text_color(dim_fg))
                .into_any_element(),
        );
    }

    for (ix, (label, path)) in breadcrumbs.iter().enumerate().skip(collapsed_count) {
        if ix > collapsed_count {
            children.push(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(ui_icon(IconName::ChevronRight, Size::XSmall).text_color(dim_fg))
                    .into_any_element(),
            );
        }

        let is_last = ix + 1 == total;
        let path = path.clone();
        let app_weak = app_weak.clone();
        let mut crumb = div()
            .id(("crumb", ix))
            .px_1p5()
            .py_0p5()
            .rounded_sm()
            .hover(move |s| s.bg(hover_bg))
            .cursor_pointer()
            .text_sm()
            .text_color(fg)
            .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                cx.stop_propagation();
            })
            .on_click(move |_ev, window, cx| {
                cx.stop_propagation();
                if let Some(app) = app_weak.upgrade() {
                    app.update(cx, |app, cx| {
                        app.navigate_active(&path, window, cx);
                    });
                }
            });

        if is_last {
            crumb = crumb
                .min_w_0()
                .flex_shrink(1.0)
                .child(div().min_w_0().truncate().child(label.clone()));
        } else {
            crumb = crumb
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(label.clone());
        }

        children.push(crumb.test_support().into_any_element());
    }

    div()
        .w_full()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap_1()
        .children(children)
        .into_any_element()
}

/// Computes how many leading breadcrumb segments must be collapsed into the
/// overflow menu so that the remaining trailing segments fit in `available_width`.
///
/// Always keeps at least the trailing segment (current folder) visible, returning
/// `0` when all segments fit or when fewer than 2 segments exist.
fn compute_collapsed_count(
    segment_widths: &[f32],
    available_width: f32,
    separator_width: f32,
    overflow_button_width: f32,
) -> usize {
    let n = segment_widths.len();
    if n <= 1 {
        return 0;
    }

    let total_all: f32 =
        segment_widths.iter().sum::<f32>() + separator_width * (n.saturating_sub(1) as f32);
    if total_all <= available_width {
        return 0;
    }

    let mut used = overflow_button_width + separator_width + segment_widths[n - 1];
    let mut first_visible = n - 1;

    for i in (1..n - 1).rev() {
        let candidate = used + separator_width + segment_widths[i];
        if candidate <= available_width {
            used = candidate;
            first_visible = i;
        } else {
            break;
        }
    }

    first_visible
}

#[cfg(test)]
mod tests {
    use super::compute_collapsed_count;
    use crate::ui::test_helpers::{
        flush_async, open_test_app_with_session, open_test_app_with_session_and_size,
        open_test_app_with_workspace, temp_fixture_dir, workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{Focusable as _, MouseButton, TestAppContext, point, px, size};
    use kura_core::path::{display_name_for_path, path_breadcrumbs, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn compute_collapsed_count_handles_empty_single_fit_overflow_and_narrow_widths() {
        let sep = 20.0;
        let overflow_btn = 24.0;

        assert_eq!(compute_collapsed_count(&[], 300.0, sep, overflow_btn), 0);
        assert_eq!(
            compute_collapsed_count(&[500.0], 100.0, sep, overflow_btn),
            0
        );

        // Exact fit for 3 segments: 40 + 20 + 60 + 20 + 80 = 220.
        let widths = [40.0, 60.0, 80.0];
        assert_eq!(
            compute_collapsed_count(&widths, 220.0, sep, overflow_btn),
            0
        );

        // 1px short -> collapse first segment: 24 + 20 + 60 + 20 + 80 = 204 <= 219.
        assert_eq!(
            compute_collapsed_count(&widths, 219.0, sep, overflow_btn),
            1
        );

        // Too narrow for 2 visible segments (204px) -> collapse first 2, keep last.
        assert_eq!(
            compute_collapsed_count(&widths, 200.0, sep, overflow_btn),
            2
        );

        // Even narrower than `[...] > last` -> still collapses all ancestors (returns n - 1).
        assert_eq!(compute_collapsed_count(&widths, 50.0, sep, overflow_btn), 2);

        // When first segment is narrower than `[...]` (e.g. 16px vs 24px), collapsing only
        // segment 0 still overflows, so segment 1 must also be collapsed.
        let narrow_root = [16.0, 80.0, 80.0]; // total = 216; with [...] + 80 + 80 = 224
        assert_eq!(
            compute_collapsed_count(&narrow_root, 215.0, sep, overflow_btn),
            2
        );
    }

    #[gpui_kit::test]
    fn bookmark_toggle_adds_and_removes_active_folder_without_moving_or_closing_tab(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("tb_a");
        let dir_b = temp_fixture_dir("tb_b");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let initial_tab_id = vcx.update(|_window, cx| app.read(cx).workspaces().active_tab_id());

        vcx.update(|window, cx| {
            assert!(window.find("toolbar-bookmark").visible());
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.find("bookmarks-empty").visible());

            // Click to add current folder to Bookmarks
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(app_ref.workspaces().is_active_bookmarked());
            assert_eq!(app_ref.workspaces().bookmarks().len(), 1);
            assert!(paths_equal(
                &app_ref.workspaces().bookmarks()[0],
                dir_a.path()
            ));
            assert_eq!(app_ref.workspaces().tab_count(), 2);
            assert_eq!(app_ref.workspaces().active_tab_id(), initial_tab_id);
            assert!(window.find_by_label("Bookmarked").visible());
            assert!(window.find(("bookmark-item", 0usize)).visible());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].workspaces[0].bookmarks.len(), 1);

            // Click again to remove from Bookmarks -> active tab stays untouched
            window.click("toolbar-bookmark", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(!app_ref.workspaces().is_active_bookmarked());
            assert_eq!(app_ref.workspaces().bookmarks(), &[] as &[PathBuf]);
            assert_eq!(app_ref.workspaces().tab_count(), 2);
            assert_eq!(app_ref.workspaces().active_tab_id(), initial_tab_id);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_a.path()
            ));
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.find("bookmarks-empty").visible());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert_eq!(
                saved_sessions.borrow()[1].workspaces[0].bookmarks,
                Vec::<PathBuf>::new()
            );
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn bookmark_button_tracks_folder_navigation_without_return_home(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("tb_nav");
        let child = root.path().join("nested");
        fs::create_dir(&child).expect("create nested dir");

        let ws = workspace_from_paths(&[root.path()], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            assert!(window.find_by_label("Bookmarked").visible());
            assert!(window.try_find("toolbar-home").is_none());

            // Double-click nested directory row 0 to navigate away from bookmarked root
            window.double_click(("file-row", 0usize), cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &child
            ));
            assert!(!app_ref.workspaces().is_active_bookmarked());
            assert!(window.find_by_label("Bookmark").visible());
            assert!(window.try_find("toolbar-home").is_none());

            // Go back -> returns to bookmarked root and toolbar shows Bookmarked again
            window.click("nav-back", cx);
            window.render_frame(cx);

            assert!(app.read(cx).workspaces().is_active_bookmarked());
            assert!(window.find_by_label("Bookmarked").visible());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn back_forward_and_up_buttons_navigate_history_and_ignore_disabled_clicks(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_history");
        let sub_a = root.path().join("sub_a");
        let leaf = sub_a.join("leaf");
        let sub_b = root.path().join("sub_b");
        fs::create_dir_all(&leaf).expect("create sub_a/leaf");
        fs::create_dir(&sub_b).expect("create sub_b");
        fs::write(sub_a.join("a_marker.txt"), b"a").expect("write a_marker");
        fs::write(leaf.join("leaf_marker.txt"), b"leaf").expect("write leaf_marker");
        fs::write(sub_b.join("b_marker.txt"), b"b").expect("write b_marker");

        let ws = workspace_from_paths(&[], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // Disabled Back / Forward clicks at initial folder must be no-ops.
        vcx.update(|window, cx| {
            window.click("nav-back", cx);
            window.click("nav-forward", cx);
            window.render_frame(cx);

            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(saved_sessions.borrow().is_empty());

            // Enter sub_a (row 0, since directories sort alphabetically).
            window.double_click(("file-row", 0usize), cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);

            // Enter leaf (row 0 inside sub_a).
            window.double_click(("file-row", 0usize), cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let app_ref = app.read(cx);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(
                app_ref
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("leaf_marker.txt")
            );
            assert_eq!(saved_sessions.borrow().len(), 2);

            // Back -> sub_a
            window.click("nav-back", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 2);
            assert_eq!(saved_sessions.borrow().len(), 3);

            // Forward -> leaf
            window.click("nav-forward", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(saved_sessions.borrow().len(), 4);

            // Forward when forward stack is empty -> no-op
            window.click("nav-forward", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(saved_sessions.borrow().len(), 4);

            // Up twice: leaf -> sub_a -> root, then Back -> sub_a (Up pushes to history)
            window.click("nav-up", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(saved_sessions.borrow().len(), 5);

            window.click("nav-up", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 6);

            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_a
            ));
            assert_eq!(saved_sessions.borrow().len(), 7);

            // Back again -> root (with sub_a in forward stack), then branch into sub_b (row 1)
            window.click("nav-up", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            // Enter sub_a and go Back so forward_stack = [sub_a] while at root.
            window.double_click(("file-row", 0usize), cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            window.click("nav-back", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert_ne!(
                app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .forward_stack,
                Vec::<PathBuf>::new()
            );

            // Branching into sub_b (row 1) must clear forward stack.
            window.double_click(("file-row", 1usize), cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_b
            ));
            let saves_at_sub_b = saved_sessions.borrow().len();

            window.click("nav-forward", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub_b
            ));
            assert_eq!(saved_sessions.borrow().len(), saves_at_sub_b);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn breadcrumb_click_jumps_to_ancestor_folder_and_updates_tab_and_file_list(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_crumb");
        let alpha = root.path().join("alpha");
        let beta = alpha.join("beta");
        fs::create_dir_all(&beta).expect("create alpha/beta");
        fs::write(root.path().join("root_only.txt"), b"root").expect("write root_only");
        fs::write(beta.join("beta_only.txt"), b"beta").expect("write beta_only");

        let crumbs = path_breadcrumbs(&beta);
        let root_ix = crumbs
            .iter()
            .position(|(_, path)| paths_equal(path, root.path()))
            .expect("root path should appear in breadcrumbs");
        let last_ix = crumbs.len() - 1;

        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: vec![PersistedTab {
                    title: display_name_for_path(&beta),
                    current_path: beta.clone(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        vcx.update(|window, cx| {
            let bar_bounds = window.find("breadcrumb-bar").bounds();
            let last_bounds = window.find(("crumb", last_ix)).bounds();
            assert!(window.find(("crumb", root_ix)).visible());
            assert!(window.find(("crumb", last_ix)).visible());
            assert!(
                last_bounds.right() <= bar_bounds.right() + px(1.0),
                "expected trailing crumb within breadcrumb-bar ({last_bounds:?} vs {bar_bounds:?})"
            );

            // Clicking the current folder's own trailing breadcrumb is a no-op.
            window.click(("crumb", last_ix), cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &beta
            ));
            assert!(saved_sessions.borrow().is_empty());

            // Clicking the ancestor root breadcrumb jumps directly to root.
            window.click(("crumb", root_ix), cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let app_ref = app.read(cx);
            let active_tab = app_ref.workspaces().active_tab().expect("active tab");
            assert!(paths_equal(&active_tab.current_path, root.path()));
            assert_eq!(active_tab.title, display_name_for_path(root.path()));
            let table = app_ref.file_table.read(cx);
            assert_eq!(table.delegate().entries_len(), 2);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("alpha")
            );
            assert_eq!(
                table.delegate().entry(1).map(|e| e.name.as_str()),
                Some("root_only.txt")
            );
            assert_eq!(saved_sessions.borrow().len(), 1);

            // Breadcrumb navigation records history so Back returns to beta.
            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &beta
            ));
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn refresh_button_reloads_filesystem_changes_and_recovers_from_error_without_saving_session(
        cx: &mut TestAppContext,
    ) {
        let fixture = temp_fixture_dir("tb_refresh");
        let before_file = fixture.path().join("before.txt");
        fs::write(&before_file, b"1").expect("write before.txt");
        let missing_dir = fixture.path().join("created_later");

        let ws = workspace_from_paths(&[], &[fixture.path(), missing_dir.as_path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let missing_tab_id = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[1].id);

        vcx.update(|window, cx| {
            window.click(("file-row", 0usize), cx);
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), Some(0));
        });

        // Mutate directory on disk and click the toolbar Refresh button.
        fs::remove_file(&before_file).expect("remove before.txt");
        fs::write(fixture.path().join("after.txt"), b"2").expect("write after.txt");

        vcx.update(|window, cx| {
            window.click("toolbar-refresh", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let table = app.read(cx).file_table.read(cx);
            assert_eq!(table.selected_row(), None);
            assert_eq!(table.delegate().entries_len(), 1);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("after.txt")
            );
            assert!(saved_sessions.borrow().is_empty());

            // Switch to missing directory tab -> error view.
            window.click(("tab-item", missing_tab_id.0), cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, _cx| {
            assert!(window.find("file-list-error").visible());
            assert_eq!(saved_sessions.borrow().len(), 1);
        });

        // Create missing directory on disk and click toolbar Refresh -> recovers cleanly.
        fs::create_dir(&missing_dir).expect("create missing_dir");
        vcx.update(|window, cx| {
            window.click("toolbar-refresh", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            assert!(window.try_find("file-list-error").is_none());
            assert!(window.find("file-list-empty").visible());
            assert_eq!(
                app.read(cx).file_table.read(cx).delegate().error_message(),
                None
            );
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn toolbar_renders_all_controls_in_light_and_dark_themes(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_themes");
        let last_ix = path_breadcrumbs(dir_a.path()).len() - 1;
        let ws = workspace_from_paths(&[], &[dir_a.path()]);
        let (_app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);

                assert!(window.find("toolbar").visible());
                assert!(window.find("breadcrumb-bar").visible());
                assert!(window.find("nav-back").visible());
                assert!(window.find("nav-forward").visible());
                assert!(window.find("nav-up").visible());
                assert!(window.find(("crumb", last_ix)).visible());
                assert!(window.find("toolbar-bookmark").visible());
                assert!(window.find("toolbar-refresh").visible());
            }
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn breadcrumb_overflow_keeps_trailing_crumb_visible_and_navigates_collapsed_ancestors_at_standard_width(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_overflow");
        let level1 = root.path().join("workspace_alpha_long_segment");
        let level2 = level1.join("subsystem_beta_long_segment");
        let level3 = level2.join("module_gamma_long_segment");
        let level4 = level3.join("feature_delta_long_segment");
        let leaf = level4.join("current_leaf_folder");
        fs::create_dir_all(&leaf).expect("create deep nested folders");
        fs::write(level1.join("level1_marker.txt"), b"l1").expect("write level1_marker");
        fs::write(leaf.join("leaf_marker.txt"), b"leaf").expect("write leaf_marker");

        let crumbs = path_breadcrumbs(&leaf);
        let last_ix = crumbs.len() - 1;

        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: vec![PersistedTab {
                    title: display_name_for_path(&leaf),
                    current_path: leaf.clone(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        vcx.update(|window, cx| {
            let toolbar_bounds = window.find("toolbar").bounds();
            let bar_bounds = window.find("breadcrumb-bar").bounds();
            let overflow_bounds = window.find("crumb-overflow").bounds();
            let last_bounds = window.find(("crumb", last_ix)).bounds();
            let refresh_bounds = window.find("toolbar-refresh").bounds();

            assert!(window.find("crumb-overflow").visible());
            assert!(window.try_find(("crumb", 0usize)).is_none());
            assert!(window.find(("crumb", last_ix)).visible());
            assert!(
                overflow_bounds.left() >= bar_bounds.left(),
                "expected overflow button inside breadcrumb-bar"
            );
            assert!(
                last_bounds.right() <= bar_bounds.right() + px(1.0),
                "expected trailing crumb within breadcrumb-bar ({last_bounds:?} vs {bar_bounds:?})"
            );
            assert!(
                refresh_bounds.right() <= toolbar_bounds.right() + px(1.0),
                "expected toolbar-refresh within toolbar ({refresh_bounds:?} vs {toolbar_bounds:?})"
            );

            // Open overflow menu and click collapsed ancestor `workspace_alpha_long_segment`.
            window.click("crumb-overflow", cx);
            window.render_frame(cx);
            assert!(window.find("popup-menu").visible());
            let target = window
                .within("popup-menu")
                .find_by_label("workspace_alpha_long_segment");
            assert!(target.visible());
            let center = target.bounds().center();
            window.pointer_down(center, MouseButton::Left, cx);
            window.pointer_up(center, MouseButton::Left, cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let app_ref = app.read(cx);
            let active_tab = app_ref.workspaces().active_tab().expect("active tab");
            assert!(paths_equal(&active_tab.current_path, &level1));
            assert_eq!(active_tab.title, "workspace_alpha_long_segment");
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 2);
            assert_eq!(saved_sessions.borrow().len(), 1);

            // Back returns to deep leaf folder.
            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &leaf
            ));
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn breadcrumb_overflow_handles_narrow_window_and_long_folder_name_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_narrow");
        let long_leaf = root.path().join(
            "very_long_current_folder_name_that_exceeds_narrow_breadcrumb_container_width_easily",
        );
        fs::create_dir_all(&long_leaf).expect("create long leaf dir");

        let last_ix = path_breadcrumbs(&long_leaf).len() - 1;
        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: vec![PersistedTab {
                    title: display_name_for_path(&long_leaf),
                    current_path: long_leaf.clone(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let (_app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session_and_size(
            cx,
            session,
            Vec::new(),
            size(px(640.0), px(760.0)),
        );

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);

                let toolbar_bounds = window.find("toolbar").bounds();
                let bar_bounds = window.find("breadcrumb-bar").bounds();
                let overflow_bounds = window.find("crumb-overflow").bounds();
                let last_bounds = window.find(("crumb", last_ix)).bounds();
                let bookmark_bounds = window.find("toolbar-bookmark").bounds();
                let refresh_bounds = window.find("toolbar-refresh").bounds();

                assert!(window.find("crumb-overflow").visible());
                assert!(window.find(("crumb", last_ix)).visible());
                assert!(
                    last_bounds.left() >= overflow_bounds.right(),
                    "expected trailing crumb right of overflow button ({last_bounds:?} vs {overflow_bounds:?})"
                );
                assert!(
                    last_bounds.right() <= bar_bounds.right() + px(1.0),
                    "expected truncated trailing crumb within breadcrumb-bar ({last_bounds:?} vs {bar_bounds:?})"
                );
                assert!(
                    bookmark_bounds.right() <= refresh_bounds.left()
                        && refresh_bounds.right() <= toolbar_bounds.right() + px(1.0),
                    "expected toolbar action buttons unclipped at 640px width"
                );
            }
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn breadcrumb_overflow_reveals_more_segments_when_sidebar_collapses(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("tb_sidebar_resize");
        let deep = root
            .path()
            .join("segment_one_width_test")
            .join("segment_two_width_test")
            .join("segment_three_width_test")
            .join("segment_four_width_test");
        fs::create_dir_all(&deep).expect("create nested dirs");

        let crumbs = path_breadcrumbs(&deep);
        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: vec![PersistedTab {
                    title: display_name_for_path(&deep),
                    current_path: deep.clone(),
                }],
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        let (_app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        vcx.update(|window, cx| {
            let visible_before = (0..crumbs.len())
                .filter(|&ix| window.try_find(("crumb", ix)).is_some())
                .count();
            assert!(window.find("crumb-overflow").visible());
            assert!(visible_before < crumbs.len());

            // Collapsing the sidebar expands breadcrumb-bar width by ~255px.
            window.click("rail-toggle-all", cx);
            window.render_frame(cx);

            let visible_after = (0..crumbs.len())
                .filter(|&ix| window.try_find(("crumb", ix)).is_some())
                .count();
            assert!(
                visible_after > visible_before,
                "expected more visible breadcrumbs after collapsing sidebar (before={visible_before}, after={visible_after})"
            );
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn address_bar_ctrl_l_navigates_quoted_relative_and_unicode_paths_and_restores_focus(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_addr_nav");
        let target = root.path().join("target_dir");
        let jp_dir = root.path().join("書類フォルダ");
        fs::create_dir(&target).expect("create target_dir");
        fs::create_dir(&jp_dir).expect("create jp_dir");
        fs::write(target.join("target_marker.txt"), b"ok").expect("write target_marker");
        fs::write(jp_dir.join("jp_marker.txt"), b"jp").expect("write jp_marker");

        let ws = workspace_from_paths(&[], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // 1. Ctrl+L -> quoted absolute path -> Enter navigates and restores focus to file_table.
        vcx.update(|window, cx| {
            let height_before = window.find("breadcrumb-bar").bounds().size.height;
            window.press("ctrl-l", cx);
            window.render_frame(cx);

            assert!(app.read(cx).inputs.address_bar_editor().is_some());
            assert!(window.find("address-bar-input").visible());
            let height_editing = window.find("breadcrumb-bar").bounds().size.height;
            assert!(
                (height_before - height_editing).abs() <= px(1.0),
                "expected stable breadcrumb-bar height ({height_before:?} vs {height_editing:?})"
            );

            let quoted = format!("\"{}\"", target.display());
            window.input(&quoted, cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let app_ref = app.read(cx);
            assert!(app_ref.inputs.address_bar_editor().is_none());
            assert!(window.try_find("address-bar-input").is_none());
            assert!(window.try_find("address-bar-error").is_none());
            let active = app_ref.workspaces().active_tab().expect("active tab");
            assert!(paths_equal(&active.current_path, &target));
            assert_eq!(active.title, "target_dir");
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(
                app_ref
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("target_marker.txt")
            );
            assert!(app_ref.file_table.focus_handle(cx).is_focused(window));
            assert_eq!(saved_sessions.borrow().len(), 1);

            // 2. Ctrl+L -> relative path to Japanese folder -> Enter navigates cleanly.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.input("../書類フォルダ", cx);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|window, cx| {
            let app_ref = app.read(cx);
            assert!(app_ref.inputs.address_bar_editor().is_none());
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &jp_dir
            ));
            assert_eq!(
                app_ref
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("jp_marker.txt")
            );
            assert_eq!(saved_sessions.borrow().len(), 2);

            // Back returns to target_dir (address navigation records history).
            window.click("nav-back", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &target
            ));
            assert_eq!(saved_sessions.borrow().len(), 3);

            // 3. Pressing Enter without changing path closes editor with no extra save.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert_eq!(saved_sessions.borrow().len(), 3);

            // 4. Blank input + Enter cancels cleanly without error.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.input("   ", cx);
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(window.try_find("address-bar-error").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert_eq!(saved_sessions.borrow().len(), 3);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn address_bar_empty_space_click_starts_edit_while_crumb_and_overflow_clicks_do_not(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_addr_click");
        let deep = root
            .path()
            .join("level_one_segment_name")
            .join("level_two_segment_name")
            .join("level_three_segment_name")
            .join("level_four_segment_name");
        fs::create_dir_all(&deep).expect("create deep dirs");

        let ws = workspace_from_paths(&[], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // 1. Click trailing empty space inside breadcrumb-bar -> enters edit mode.
        vcx.update(|window, cx| {
            let bar_bounds = window.find("breadcrumb-bar").bounds();
            let empty_point = point(
                bar_bounds.right() - px(8.0),
                bar_bounds.origin.y + bar_bounds.size.height * 0.5,
            );
            window.pointer_down(empty_point, MouseButton::Left, cx);
            window.pointer_up(empty_point, MouseButton::Left, cx);
            window.render_frame(cx);

            assert!(app.read(cx).inputs.address_bar_editor().is_some());
            assert!(window.find("address-bar-input").visible());

            // Cancel with Escape.
            window.press("escape", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());

            // 2. Navigate to deep path so overflow button appears; clicking overflow or crumb
            // must NOT enter edit mode.
            app.update(cx, |app, cx| {
                app.navigate_active(&deep, window, cx);
            });
            window.render_frame(cx);
            assert!(window.find("crumb-overflow").visible());

            window.click("crumb-overflow", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(window.find("popup-menu").visible());

            // Dismiss popup menu by clicking the trailing breadcrumb; still must not edit.
            let last_ix = path_breadcrumbs(&deep).len() - 1;
            window.click(("crumb", last_ix), cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn address_bar_shows_error_for_missing_or_file_path_clears_on_edit_and_recovers(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_addr_err");
        let valid = root.path().join("valid_dir");
        fs::create_dir(&valid).expect("create valid_dir");
        let file = root.path().join("readme.txt");
        fs::write(&file, b"hello").expect("write readme.txt");
        let missing = root.path().join("does_not_exist");

        let ws = workspace_from_paths(&[], &[root.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // 1. Missing path -> stays in edit mode with error strip and unchanged folder.
        vcx.update(|window, cx| {
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.input(&missing.display().to_string(), cx);
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            let app_ref = app.read(cx);
            let editor = app_ref
                .inputs
                .address_bar_editor()
                .expect("editor should remain open on error");
            assert!(
                editor
                    .error_message()
                    .is_some_and(|msg| msg.contains("Folder not found:"))
            );
            assert!(window.find("address-bar-error").visible());
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(saved_sessions.borrow().is_empty());

            // 2. Typing clears the error immediately.
            window.input("_retry", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(
                app.read(cx)
                    .inputs
                    .address_bar_editor()
                    .expect("editor still open")
                    .error_message()
                    .is_none()
            );
            assert!(window.try_find("address-bar-error").is_none());

            // 3. Regular file path -> error strip, does NOT launch file_opener.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.input(&file.display().to_string(), cx);
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            let app_ref = app.read(cx);
            let editor = app_ref
                .inputs
                .address_bar_editor()
                .expect("editor should remain open for non-directory path");
            assert!(
                editor
                    .error_message()
                    .is_some_and(|msg| msg.contains("Path is not a folder:"))
            );
            assert!(window.find("address-bar-error").visible());
            assert!(opened_files.borrow().is_empty());

            // 4. Escape dismisses error and restores breadcrumbs + file_table focus.
            window.press("escape", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(window.try_find("address-bar-error").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));

            // 5. Re-open and submit valid path succeeds.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.input(&valid.display().to_string(), cx);
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &valid
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn address_bar_cancels_on_blur_isolates_shortcuts_and_renders_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("tb_addr_blur");
        let sub = root.path().join("sub");
        fs::create_dir(&sub).expect("create sub");
        fs::write(sub.join("item.txt"), b"x").expect("write item.txt");

        let ws = workspace_from_paths(&[], &[&sub]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // 1. Shortcuts (Backspace, Alt+Left, Down) stay isolated while editing address bar.
        vcx.update(|window, cx| {
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.input("abcX", cx);
            window.press("backspace", cx);
            window.press("alt-left", cx);
            window.press("down", cx);
            window.render_frame(cx);

            assert!(app.read(cx).inputs.address_bar_editor().is_some());
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub
            ));
            assert_eq!(app.read(cx).file_table.read(cx).selected_row(), None);

            // Light & Dark theme smoke test in normal edit mode and error mode.
            window.press("enter", cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("address-bar-error").visible());
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("address-bar-input").visible());
                assert!(window.find("address-bar-error").visible());
            }

            // 2. Clicking outside (file row) blurs the input and cancels edit mode.
            window.click(("file-row", 0usize), cx);
            window.render_frame(cx);
        });

        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(window.try_find("address-bar-error").is_none());
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &sub
            ));
            assert!(saved_sessions.borrow().is_empty());

            // 3. Ctrl+T while editing closes address bar and opens a new tab.
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            window.press("ctrl-t", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert_eq!(app.read(cx).workspaces().tab_count(), 2);

            // 4. Ctrl+L while renaming a workspace commits the rename and opens address bar;
            // starting workspace rename while editing address bar closes address bar cleanly.
            let ws_id = app.read(cx).workspaces().active_workspace_id();
            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            window.input("RenamedWS", cx);
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.workspace_editor().is_none());
            assert_eq!(
                app.read(cx).workspaces().active_workspace().name(),
                "RenamedWS"
            );
            assert!(app.read(cx).inputs.address_bar_editor().is_some());

            window.click(("workspace-rename", ws_id.0), cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(app.read(cx).inputs.workspace_editor().is_some());
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
