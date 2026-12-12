use super::app::KuraApp;
use super::theme::{
    BG_ERROR, BG_MAIN, BG_ROW_ACTIVE, BG_ROW_HOVER, BORDER_SUBTLE, TEXT_ACCENT, TEXT_DIM,
    TEXT_ERROR, TEXT_MUTED, TEXT_PRIMARY, pill_action_button,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kura_core::model::{format_modified, format_size};

const COL_TYPE_WIDTH: f32 = 46.0;
const COL_MODIFIED_WIDTH: f32 = 135.0;
const COL_SIZE_WIDTH: f32 = 85.0;

impl KuraApp {
    pub(super) fn render_file_area(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let item_count = self.entries.len();

        let body: AnyElement = if let Some(err) = &self.error_message {
            div()
                .m_4()
                .p_3()
                .rounded_md()
                .bg(rgb(BG_ERROR))
                .text_sm()
                .text_color(rgb(TEXT_ERROR))
                .child(err.clone())
                .into_any_element()
        } else if item_count == 0 {
            div()
                .p_6()
                .text_sm()
                .text_color(rgb(TEXT_DIM))
                .child("This folder is empty.")
                .into_any_element()
        } else {
            uniform_list(
                "kura-file-list",
                item_count,
                cx.processor(|this, range: std::ops::Range<usize>, _win, cx| {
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

                            let bg = if is_selected {
                                rgb(BG_ROW_ACTIVE)
                            } else {
                                rgb(BG_MAIN)
                            };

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
                                .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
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
                                        .text_color(rgb(if is_dir {
                                            TEXT_ACCENT
                                        } else {
                                            TEXT_DIM
                                        }))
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
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(name),
                                );

                            if is_dir {
                                row = row.child(
                                    pill_action_button(("row-open-tab", ix), TEXT_MUTED)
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
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(modified),
                            )
                            .child(
                                div()
                                    .w(px(COL_SIZE_WIDTH))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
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
                    .border_color(rgb(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT_DIM))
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
