use super::app::KuraApp;
use super::theme::{
    BG_MAIN, BG_ROW_ACTIVE, BG_ROW_HOVER, BG_TOOLBAR, BORDER_SUBTLE, TEXT_ACCENT, TEXT_DIM,
    TEXT_PRIMARY, accent_button, chip_button, icon_button,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kura_core::model::path_breadcrumbs;

impl KuraApp {
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(active) = self.workspace.active_tab() else {
            return div().into_any_element();
        };

        let active_id = active.id;
        let can_back = !active.back_stack.is_empty();
        let can_forward = !active.forward_stack.is_empty();
        let can_up = active.current_path.parent().is_some();
        let is_pinned = active.pinned;
        let away_from_home = active.is_away_from_home();
        let breadcrumbs = path_breadcrumbs(&active.current_path);

        let crumb_elements: Vec<AnyElement> = breadcrumbs
            .into_iter()
            .enumerate()
            .flat_map(|(ix, (label, path))| {
                let mut parts: Vec<AnyElement> = Vec::new();
                if ix > 0 {
                    parts.push(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_DIM))
                            .child(">")
                            .into_any_element(),
                    );
                }
                parts.push(
                    div()
                        .id(("crumb", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
                        .cursor_pointer()
                        .text_sm()
                        .text_color(rgb(TEXT_PRIMARY))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            if this.workspace.navigate_active(path.clone()) {
                                this.persist_and_refresh(true, cx);
                            }
                        }))
                        .child(label)
                        .into_any_element(),
                );
                parts
            })
            .collect();

        let mut toolbar = div()
            .px_3()
            .py_2()
            .bg(rgb(BG_TOOLBAR))
            .border_b_1()
            .border_color(rgb(BORDER_SUBTLE))
            .flex()
            .items_center()
            .gap_2()
            // Back
            .child(
                icon_button("nav-back", can_back)
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspace.go_back() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("←"),
            )
            // Forward
            .child(
                icon_button("nav-forward", can_forward)
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspace.go_forward() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("→"),
            )
            // Up
            .child(
                icon_button("nav-up", can_up)
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspace.go_up() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("↑"),
            );

        if away_from_home {
            toolbar = toolbar.child(
                accent_button("toolbar-home")
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        if this.workspace.return_tab_home(active_id) {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("Return Home"),
            );
        }

        toolbar = toolbar
            // Breadcrumbs
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_MAIN))
                    .border_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(crumb_elements),
            )
            // Pin active tab
            .child(
                chip_button("toolbar-pin")
                    .when(is_pinned, |d| {
                        d.bg(rgb(BG_ROW_ACTIVE)).text_color(rgb(TEXT_ACCENT))
                    })
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.workspace.toggle_pin(active_id);
                        this.persist_and_refresh(false, cx);
                    }))
                    .child(if is_pinned { "Pinned" } else { "Pin Tab" }),
            )
            // Refresh
            .child(
                icon_button("toolbar-refresh", true)
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.reload_active_directory();
                        cx.notify();
                    }))
                    .child("↻"),
            );

        toolbar.into_any_element()
    }
}
