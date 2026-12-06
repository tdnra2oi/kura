use crate::model::{
    available_drives, display_name_for_path, format_modified, format_size, path_breadcrumbs,
    read_directory, FileEntry, Tab,
};
use crate::session::{load_session, save_session};
use crate::workspace::Workspace;
use gpui::prelude::*;
use gpui::*;
use std::path::PathBuf;

// Dark theme palette
const BG_SIDEBAR: u32 = 0x181a20;
const BG_MAIN: u32 = 0x1f222a;
const BG_TOOLBAR: u32 = 0x252832;
const BG_ROW_HOVER: u32 = 0x2b2f3b;
const BG_ROW_ACTIVE: u32 = 0x323b4e;
const BG_CHIP: u32 = 0x2a2e39;
const BG_ACCENT: u32 = 0x3b82f6;
const BORDER_SUBTLE: u32 = 0x2e323d;
const TEXT_PRIMARY: u32 = 0xe5e7eb;
const TEXT_MUTED: u32 = 0x9ca3af;
const TEXT_DIM: u32 = 0x6b7280;
const TEXT_ACCENT: u32 = 0x93c5fd;
const TEXT_ERROR: u32 = 0xfca5a5;
const BG_ERROR: u32 = 0x451a1a;

/// Root GPUI view for Kura's single-window tabbed file explorer.
pub struct KuraApp {
    workspace: Workspace,
    entries: Vec<FileEntry>,
    selected_index: Option<usize>,
    error_message: Option<String>,
    drives: Vec<PathBuf>,
    scroll_handle: UniformListScrollHandle,
}

impl KuraApp {
    /// Initializes Kura by restoring the saved tab session and loading the active folder.
    pub fn new(_cx: &mut Context<Self>) -> Self {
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
        };
        app.reload_active_directory();
        app
    }

    fn reload_active_directory(&mut self) {
        self.selected_index = None;
        let Some(tab) = self.workspace.active_tab() else {
            self.entries.clear();
            self.error_message = Some("No active tab".to_string());
            return;
        };

        match read_directory(&tab.current_path) {
            Ok(entries) => {
                self.entries = entries;
                self.error_message = None;
            }
            Err(err) => {
                self.entries.clear();
                self.error_message = Some(err);
            }
        }
    }

    fn persist_and_refresh(&mut self, reload_dir: bool, cx: &mut Context<Self>) {
        let _ = save_session(&self.workspace.to_session());
        if reload_dir {
            self.reload_active_directory();
        }
        cx.notify();
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                div()
                    .id(("drive-chip", ix))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_CHIP))
                    .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(rgb(TEXT_PRIMARY))
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.workspace.open_or_focus_path(target.clone());
                        this.persist_and_refresh(true, cx);
                    }))
                    .child(label)
                    .into_any_element()
            })
            .collect();

        div()
            .w(px(255.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(BG_SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER_SUBTLE))
            // Sidebar header
            .child(
                div()
                    .px_3()
                    .py_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("Kura"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_DIM))
                                    .child("Single Window"),
                            ),
                    )
                    .child(
                        div()
                            .id("new-tab-btn")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(BG_CHIP))
                            .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(TEXT_PRIMARY))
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
                            .text_color(rgb(TEXT_DIM))
                            .child("Pinned"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(if pinned_items.is_empty() {
                                vec![div()
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .text_color(rgb(TEXT_DIM))
                                    .child("Pin a folder to keep it fixed")
                                    .into_any_element()]
                            } else {
                                pinned_items
                            }),
                    )
                    .child(div().my_1().h(px(1.0)).bg(rgb(BORDER_SUBTLE)))
                    .child(
                        div()
                            .px_2()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT_DIM))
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
                                vec![div()
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .text_color(rgb(TEXT_DIM))
                                    .child("No temporary tabs open")
                                    .into_any_element()]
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
                    .border_color(rgb(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT_DIM))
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
        let bg = if is_active {
            rgb(BG_ROW_ACTIVE)
        } else {
            rgb(BG_SIDEBAR)
        };
        let label_color = if is_active {
            rgb(TEXT_PRIMARY)
        } else {
            rgb(TEXT_MUTED)
        };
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
            .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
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
                div()
                    .id(("tab-home", tab_id.0))
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .bg(rgb(BG_CHIP))
                    .hover(|s| s.bg(rgb(BG_ACCENT)))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(rgb(TEXT_ACCENT))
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
            div()
                .id(("tab-pin", tab_id.0))
                .px_1p5()
                .py_0p5()
                .rounded_sm()
                .hover(|s| s.bg(rgb(BG_CHIP)))
                .cursor_pointer()
                .text_xs()
                .text_color(rgb(TEXT_DIM))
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
                div()
                    .id(("tab-close", tab_id.0))
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .hover(|s| s.bg(rgb(BG_CHIP)))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(rgb(TEXT_DIM))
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

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                div()
                    .id("nav-back")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_CHIP))
                    .when(can_back, |d| {
                        d.hover(|s| s.bg(rgb(BG_ROW_HOVER))).cursor_pointer()
                    })
                    .text_sm()
                    .text_color(rgb(if can_back { TEXT_PRIMARY } else { TEXT_DIM }))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspace.go_back() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("←"),
            )
            // Forward
            .child(
                div()
                    .id("nav-forward")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_CHIP))
                    .when(can_forward, |d| {
                        d.hover(|s| s.bg(rgb(BG_ROW_HOVER))).cursor_pointer()
                    })
                    .text_sm()
                    .text_color(rgb(if can_forward { TEXT_PRIMARY } else { TEXT_DIM }))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspace.go_forward() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("→"),
            )
            // Up
            .child(
                div()
                    .id("nav-up")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_CHIP))
                    .when(can_up, |d| {
                        d.hover(|s| s.bg(rgb(BG_ROW_HOVER))).cursor_pointer()
                    })
                    .text_sm()
                    .text_color(rgb(if can_up { TEXT_PRIMARY } else { TEXT_DIM }))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        if this.workspace.go_up() {
                            this.persist_and_refresh(true, cx);
                        }
                    }))
                    .child("↑"),
            );

        if away_from_home {
            toolbar = toolbar.child(
                div()
                    .id("toolbar-home")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_ACCENT))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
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
                div()
                    .id("toolbar-pin")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(if is_pinned { BG_ROW_ACTIVE } else { BG_CHIP }))
                    .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(rgb(if is_pinned { TEXT_ACCENT } else { TEXT_PRIMARY }))
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.workspace.toggle_pin(active_id);
                        this.persist_and_refresh(false, cx);
                    }))
                    .child(if is_pinned { "Pinned" } else { "Pin Tab" }),
            )
            // Refresh
            .child(
                div()
                    .id("toolbar-refresh")
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(BG_CHIP))
                    .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
                    .cursor_pointer()
                    .text_sm()
                    .text_color(rgb(TEXT_PRIMARY))
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.reload_active_directory();
                        cx.notify();
                    }))
                    .child("↻"),
            );

        toolbar.into_any_element()
    }

    fn render_file_area(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                                .h(px(30.0))
                                .px_3()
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
                                        } else {
                                            let _ = open::that(&entry_path);
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(46.0))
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
                                        .truncate()
                                        .text_sm()
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(name),
                                );

                            if is_dir {
                                row = row.child(
                                    div()
                                        .id(("row-open-tab", ix))
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(BG_CHIP))
                                        .hover(|s| s.bg(rgb(BG_ACCENT)))
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(rgb(TEXT_MUTED))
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
                                    .w(px(135.0))
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(modified),
                            )
                            .child(
                                div()
                                    .w(px(85.0))
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(size_label),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(self.scroll_handle.clone())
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
                    .px_3()
                    .py_1p5()
                    .border_b_1()
                    .border_color(rgb(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT_DIM))
                    .child(div().w(px(46.0)).child("Type"))
                    .child(div().flex_1().child("Name"))
                    .child(div().w(px(135.0)).child("Modified"))
                    .child(div().w(px(85.0)).child("Size")),
            )
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }

    fn render_status_bar(&self) -> impl IntoElement {
        let active_path = self
            .workspace
            .active_tab()
            .map(|t| t.current_path.display().to_string())
            .unwrap_or_default();

        div()
            .px_3()
            .py_1p5()
            .bg(rgb(BG_TOOLBAR))
            .border_t_1()
            .border_color(rgb(BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(rgb(TEXT_MUTED))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(active_path),
            )
            .child(div().child(format!("{} items", self.entries.len())))
    }
}

impl Render for KuraApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .bg(rgb(BG_MAIN))
            .text_color(rgb(TEXT_PRIMARY))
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
                    .child(self.render_status_bar()),
            )
    }
}
