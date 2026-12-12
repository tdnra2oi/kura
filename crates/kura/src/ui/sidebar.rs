use super::app::KuraApp;
use super::theme::{chip_button, ghost_action_button, pill_action_button};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use kura_core::model::{Tab, display_name_for_path};
use std::path::PathBuf;

impl KuraApp {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let active_id = self.workspace.active_tab_id();
        let current_path = self
            .workspace
            .active_tab()
            .map(|t| t.current_path.clone())
            .unwrap_or_else(|| PathBuf::from("C:\\"));

        let pinned_items: Vec<AnyElement> = self
            .workspace
            .pinned_tabs()
            .map(|tab| self.render_sidebar_tab(tab, tab.id == active_id, true, cx))
            .collect();

        let regular_items: Vec<AnyElement> = self
            .workspace
            .regular_tabs()
            .map(|tab| self.render_sidebar_tab(tab, tab.id == active_id, false, cx))
            .collect();

        let drive_chips: Vec<AnyElement> = self
            .drives
            .iter()
            .enumerate()
            .map(|(ix, drive)| {
                let label = display_name_for_path(drive);
                let target = drive.clone();
                chip_button(("drive-chip", ix), cx)
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.workspace.open_or_focus_path(target.clone());
                        this.persist_and_refresh(true, cx);
                    }))
                    .child(label)
                    .into_any_element()
            })
            .collect();

        let theme = cx.theme();
        let sidebar_bg = theme.sidebar;
        let sidebar_fg = theme.sidebar_foreground;
        let sidebar_border = theme.sidebar_border;
        let muted_fg = theme.muted_foreground;

        div()
            .w(px(255.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(sidebar_border)
            // Sidebar header
            .child(
                div()
                    .px_3()
                    .py_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(sidebar_border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(sidebar_fg)
                                    .child("Kura"),
                            )
                            .child(div().text_xs().text_color(muted_fg).child("Single Window")),
                    )
                    .child(
                        chip_button("new-tab-btn", cx)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.workspace.open_new_tab(current_path.clone());
                                this.persist_and_refresh(true, cx);
                            }))
                            .child("+ Tab"),
                    ),
            )
            // Scrollable tab sections
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px_2()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .px_2()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_fg)
                            .child("Pinned"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(if pinned_items.is_empty() {
                                vec![
                                    div()
                                        .px_2()
                                        .py_1()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child("Pin a folder to keep it fixed")
                                        .into_any_element(),
                                ]
                            } else {
                                pinned_items
                            }),
                    )
                    .child(div().my_1().h(px(1.0)).bg(sidebar_border))
                    .child(
                        div()
                            .px_2()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_fg)
                            .child("Tabs"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(if regular_items.is_empty() {
                                vec![
                                    div()
                                        .px_2()
                                        .py_1()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child("No temporary tabs open")
                                        .into_any_element(),
                                ]
                            } else {
                                regular_items
                            }),
                    ),
            )
            // Drives quick-jump footer
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(sidebar_border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_fg)
                            .child("Drives"),
                    )
                    .child(div().flex().flex_wrap().gap_1().children(drive_chips)),
            )
    }

    fn render_sidebar_tab(
        &self,
        tab: &Tab,
        is_active: bool,
        is_pinned: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab_id = tab.id;
        let away_from_home = tab.is_away_from_home();
        let theme = cx.theme();
        let bg = if is_active {
            theme.list_active
        } else {
            theme.transparent
        };
        let hover_bg = theme.sidebar_accent;
        let label_color = if is_active {
            theme.sidebar_foreground
        } else {
            theme.muted_foreground
        };
        let accent_fg = theme.blue;
        let prefix = if is_pinned { "● " } else { "  " };
        let title_text = format!("{}{}", prefix, tab.title);

        let mut row = div()
            .id((
                if is_pinned {
                    "pinned-tab"
                } else {
                    "regular-tab"
                },
                tab_id.0,
            ))
            .px_2()
            .py_1p5()
            .rounded_md()
            .bg(bg)
            .hover(move |s| s.bg(hover_bg))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .on_click(cx.listener(move |this, _ev, _win, cx| {
                this.workspace.select_tab(tab_id);
                this.persist_and_refresh(true, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(label_color)
                    .child(title_text),
            );

        if is_pinned && away_from_home {
            row = row.child(
                pill_action_button(("tab-home", tab_id.0), accent_fg, cx)
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        this.workspace.select_tab(tab_id);
                        this.workspace.return_tab_home(tab_id);
                        this.persist_and_refresh(true, cx);
                    }))
                    .child("Home"),
            );
        }

        // Pin / Unpin toggle button
        row = row.child(
            ghost_action_button(("tab-pin", tab_id.0), cx)
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    cx.stop_propagation();
                    this.workspace.toggle_pin(tab_id);
                    this.persist_and_refresh(false, cx);
                }))
                .child(if is_pinned { "Unpin" } else { "Pin" }),
        );

        // Close button only for non-pinned tabs (when more than 1 tab exists)
        if !is_pinned && self.workspace.tab_count() > 1 {
            row = row.child(
                ghost_action_button(("tab-close", tab_id.0), cx)
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        if this.workspace.close_tab(tab_id) {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("×"),
            );
        }

        row.into_any_element()
    }
}
