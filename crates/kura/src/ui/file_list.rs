use super::app::KuraApp;
use super::theme::pill_action_button;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use kura_core::model::{format_modified, format_size};

const COL_TYPE_WIDTH: f32 = 46.0;
const COL_MODIFIED_WIDTH: f32 = 135.0;
const COL_SIZE_WIDTH: f32 = 85.0;

impl KuraApp {
    pub(super) fn render_file_area(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let item_count = self.entries.len();
        let theme = cx.theme();
        let border = theme.border;
        let muted_fg = theme.muted_foreground;
        let error_fg = theme.red;
        let error_bg = theme.red.opacity(0.12);
        let error_border = theme.red.opacity(0.3);

        let body: AnyElement = if let Some(err) = &self.error_message {
            div()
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
        } else if item_count == 0 {
            div()
                .p_6()
                .text_sm()
                .text_color(muted_fg)
                .child("This folder is empty.")
                .into_any_element()
        } else {
            uniform_list(
                "kura-file-list",
                item_count,
                cx.processor(|this, range: std::ops::Range<usize>, _win, cx| {
                    let theme = cx.theme();
                    let row_bg = theme.colors.list;
                    let row_active_bg = theme.list_active;
                    let row_hover_bg = theme.list_hover;
                    let fg = theme.foreground;
                    let row_muted_fg = theme.muted_foreground;
                    let dir_fg = theme.blue;

                    range
                        .map(|ix| {
                            let entry = &this.entries[ix];
                            let is_selected = this.selected_index == Some(ix);
                            let entry_path = entry.path.clone();
                            let entry_path_for_tab = entry.path.clone();
                            let is_dir = entry.is_dir;
                            let name = entry.name.clone();
                            let modified = format_modified(entry.modified);
                            let size_label = if is_dir {
                                "Folder".to_string()
                            } else {
                                format_size(entry.size)
                            };
                            let icon = if is_dir { "[DIR]" } else { "     " };

                            let bg = if is_selected { row_active_bg } else { row_bg };

                            let mut row = div()
                                .id(("file-row", ix))
                                .w_full()
                                .h(px(30.0))
                                .px_3()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .gap_2()
                                .bg(bg)
                                .hover(move |s| s.bg(row_hover_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, ev: &ClickEvent, _win, cx| {
                                    this.selected_index = Some(ix);
                                    if ev.click_count() >= 2 {
                                        if is_dir {
                                            if this.workspace.navigate_active(entry_path.clone()) {
                                                this.persist_and_refresh(true, cx);
                                                return;
                                            }
                                        } else if let Err(err) = open::that(&entry_path) {
                                            tracing::error!(
                                                error = %err,
                                                "Failed to open file with default application"
                                            );
                                        } else {
                                            tracing::debug!(
                                                path = %entry_path.display(),
                                                "Opened file with default application"
                                            );
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(COL_TYPE_WIDTH))
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(if is_dir { dir_fg } else { row_muted_fg })
                                        .child(icon),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        // Use line_clamp(1) + text_ellipsis() instead of truncate():
                                        // in GPUI 0.2.2, whitespace_nowrap() bypasses text layout
                                        // re-shaping on definite width, clipping text without "...".
                                        .line_clamp(1)
                                        .text_ellipsis()
                                        .text_sm()
                                        .text_color(fg)
                                        .child(name),
                                );

                            if is_dir {
                                row = row.child(
                                    pill_action_button(("row-open-tab", ix), row_muted_fg, cx)
                                        .flex_shrink_0()
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            cx.stop_propagation();
                                            this.workspace
                                                .open_or_focus_path(entry_path_for_tab.clone());
                                            this.persist_and_refresh(true, cx);
                                        }))
                                        .child("+Tab"),
                                );
                            }

                            row.child(
                                div()
                                    .w(px(COL_MODIFIED_WIDTH))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(row_muted_fg)
                                    .child(modified),
                            )
                            .child(
                                div()
                                    .w(px(COL_SIZE_WIDTH))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(row_muted_fg)
                                    .child(size_label),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.scroll_handle)
            .size_full()
            .into_any_element()
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Column header
            .child(
                div()
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .overflow_hidden()
                    .border_b_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted_fg)
                    .child(div().w(px(COL_TYPE_WIDTH)).flex_shrink_0().child("Type"))
                    .child(div().flex_1().min_w_0().truncate().child("Name"))
                    .child(
                        div()
                            .w(px(COL_MODIFIED_WIDTH))
                            .flex_shrink_0()
                            .child("Modified"),
                    )
                    .child(div().w(px(COL_SIZE_WIDTH)).flex_shrink_0().child("Size")),
            )
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}
