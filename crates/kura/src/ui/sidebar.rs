use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{chip_button, ghost_action_button, section_header_icon_button, surface_colors};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, IntoElement, MouseButton, Point, ScrollHandle, Stateful,
    TestSupportExt as _, div, px, relative,
};
use kura_core::path::display_name_for_path;
use kura_core::sidebar::SidebarSection;
use std::path::Path;

pub(super) const SECTION_HEADER_HEIGHT: f32 = 30.0;

/// Scroll handles for non-virtualized left-sidebar sections (`Workspaces` and `Bookmarks`).
#[derive(Default)]
pub(super) struct SidebarScrollHandles {
    workspaces: ScrollHandle,
    bookmarks: ScrollHandle,
}

impl SidebarScrollHandles {
    pub(super) fn workspaces(&self) -> &ScrollHandle {
        &self.workspaces
    }

    pub(super) fn bookmarks(&self) -> &ScrollHandle {
        &self.bookmarks
    }

    pub(super) fn scroll_workspace_into_view(&self, index: usize) {
        self.workspaces.scroll_to_item(index);
    }

    pub(super) fn scroll_workspaces_to_bottom(&self) {
        self.workspaces.scroll_to_bottom();
    }

    pub(super) fn scroll_bookmarks_to_bottom(&self) {
        self.bookmarks.scroll_to_bottom();
    }

    pub(super) fn reset_bookmarks(&self) {
        self.bookmarks.set_offset(Point::default());
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SidebarHeightLimits {
    workspaces: Option<f32>,
    bookmarks: Option<f32>,
}

pub(super) struct SectionHeaderConfig {
    pub(super) bar_id: &'static str,
    pub(super) heading_id: &'static str,
    pub(super) title: &'static str,
    pub(super) minimize_id: &'static str,
    pub(super) minimize_aria_label: &'static str,
    pub(super) section: SidebarSection,
    pub(super) show_top_border: bool,
    pub(super) extra_action: Option<AnyElement>,
}

impl KuraApp {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show_workspaces = self.sidebar.is_visible(SidebarSection::Workspaces);
        let show_bookmarks = self.sidebar.is_visible(SidebarSection::Bookmarks);
        let show_folders = self.sidebar.is_visible(SidebarSection::Folders);
        let show_drives = self.sidebar.is_visible(SidebarSection::Drives);

        let bookmark_items: Vec<AnyElement> = if show_bookmarks {
            self.workspaces()
                .bookmarks()
                .iter()
                .enumerate()
                .map(|(ix, path)| Self::render_sidebar_bookmark(ix, path, cx))
                .collect()
        } else {
            Vec::new()
        };

        let drive_chips: Vec<AnyElement> = if show_drives {
            self.drives
                .iter()
                .enumerate()
                .map(|(ix, drive)| {
                    let label = display_name_for_path(drive);
                    let target = drive.clone();
                    chip_button(("drive-chip", ix), cx)
                        .test_support()
                        .on_click(cx.listener(move |this, _ev, window, cx| {
                            this.open_or_focus_path(&target, window, cx);
                        }))
                        .child(ui_icon(IconName::HardDrive, Size::XSmall))
                        .child(label)
                        .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };

        let theme = cx.theme();
        let sidebar_bg = surface_colors(cx).sidebar;
        let sidebar_border = theme.sidebar_border;
        let muted_fg = theme.muted_foreground;
        let limits = sidebar_height_limits(show_workspaces, show_bookmarks, show_folders);

        let bookmark_body_items = if bookmark_items.is_empty() {
            vec![
                div()
                    .id("bookmarks-empty")
                    .test_support()
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(muted_fg)
                    .child("No bookmarks yet")
                    .into_any_element(),
            ]
        } else {
            bookmark_items
        };

        div()
            .id("sidebar-panel")
            .test_support()
            .flex_shrink_0()
            .w(px(255.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(sidebar_border)
            // Upper body: always kept flex_1 so Drives remains bottom-anchored even when
            // upper sections are minimized.
            .child(
                div()
                    .id("sidebar-upper-body")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(show_workspaces, |d| {
                        d.child(self.render_workspaces_section(limits.workspaces, cx))
                    })
                    .when(show_bookmarks, |d| {
                        d.child(
                            apply_sidebar_section_height(
                                div().id("sidebar-bookmarks-section"),
                                limits.bookmarks,
                            )
                            .test_support()
                            .child(Self::render_section_header(
                                SectionHeaderConfig {
                                    bar_id: "sidebar-bookmarks-header",
                                    heading_id: "sidebar-bookmarks-heading",
                                    title: "Bookmarks",
                                    minimize_id: "sidebar-bookmarks-minimize",
                                    minimize_aria_label: "Minimize Bookmarks",
                                    section: SidebarSection::Bookmarks,
                                    show_top_border: show_workspaces,
                                    extra_action: None,
                                },
                                cx,
                            ))
                            .child(render_scrollable_section_body(
                                "sidebar-bookmarks-viewport",
                                "sidebar-bookmarks-list",
                                "sidebar-bookmarks-scrollbar",
                                self.sidebar_scroll.bookmarks(),
                                bookmark_body_items,
                            )),
                        )
                    })
                    .when(show_folders, |d| {
                        d.child(
                            div()
                                .id("sidebar-folders-section")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .child(Self::render_section_header(
                                    SectionHeaderConfig {
                                        bar_id: "sidebar-folders-header",
                                        heading_id: "sidebar-folders-heading",
                                        title: "Folders",
                                        minimize_id: "sidebar-folders-minimize",
                                        minimize_aria_label: "Minimize Folders",
                                        section: SidebarSection::Folders,
                                        show_top_border: show_workspaces || show_bookmarks,
                                        extra_action: None,
                                    },
                                    cx,
                                ))
                                .child(
                                    div()
                                        .id("sidebar-folders-viewport")
                                        .test_support()
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .child(self.folder_tree.clone()),
                                ),
                        )
                    }),
            )
            // Drives quick-jump footer
            .when(show_drives, |d| {
                let refresh_drives_btn = section_header_icon_button("refresh-drives-btn", cx)
                    .aria_label("Refresh drives")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.refresh_drives(cx);
                    }))
                    .child(ui_icon(IconName::RefreshCw, Size::XSmall))
                    .into_any_element();

                d.child(
                    div()
                        .id("sidebar-drives-section")
                        .test_support()
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .child(Self::render_section_header(
                            SectionHeaderConfig {
                                bar_id: "sidebar-drives-header",
                                heading_id: "sidebar-drives-heading",
                                title: "Drives",
                                minimize_id: "sidebar-drives-minimize",
                                minimize_aria_label: "Minimize Drives",
                                section: SidebarSection::Drives,
                                show_top_border: true,
                                extra_action: Some(refresh_drives_btn),
                            },
                            cx,
                        ))
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .children(drive_chips),
                        ),
                )
            })
    }

    pub(super) fn render_section_header(
        config: SectionHeaderConfig,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let header_bg = surface_colors(cx).sidebar_section_header;
        let border_color = theme.sidebar_border;
        let title_fg = theme.sidebar_foreground;

        div()
            .id(config.bar_id)
            .test_support()
            .flex_shrink_0()
            .w_full()
            .h(px(SECTION_HEADER_HEIGHT))
            .px_3()
            .bg(header_bg)
            .when(config.show_top_border, gpui_kit::Styled::border_t_1)
            .border_b_1()
            .border_color(border_color)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .id(config.heading_id)
                    .aria_label(config.title)
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(title_fg)
                    .child(config.title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when_some(config.extra_action, gpui_kit::ParentElement::child)
                    .child(Self::render_section_minimize_button(
                        config.minimize_id,
                        config.minimize_aria_label,
                        config.section,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_section_minimize_button(
        id: &'static str,
        aria_label: &'static str,
        section: SidebarSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        section_header_icon_button(id, cx)
            .aria_label(aria_label)
            .test_support()
            .on_click(cx.listener(move |this, _ev, window, cx| {
                this.minimize_sidebar_section(section, window, cx);
            }))
            .child(ui_icon(IconName::Minus, Size::XSmall))
            .into_any_element()
    }

    fn render_sidebar_bookmark(ix: usize, path: &Path, cx: &mut Context<Self>) -> AnyElement {
        let target = path.to_path_buf();
        let remove_target = target.clone();
        let title_text = display_name_for_path(path);

        let theme = cx.theme();
        let hover_bg = theme.sidebar_accent;
        let label_color = theme.sidebar_foreground;
        let icon_color = theme.muted_foreground;

        div()
            .id(("bookmark-item", ix))
            .aria_label(title_text.clone())
            .test_support()
            .flex_shrink_0()
            .px_2()
            .py_0p5()
            .rounded_md()
            .bg(theme.transparent)
            .hover(move |s| s.bg(hover_bg))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .on_click(cx.listener(move |this, _ev, window, cx| {
                this.open_or_focus_path(&target, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui_icon(IconName::StarFill, Size::Small).text_color(icon_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(label_color)
                            .child(title_text),
                    ),
            )
            .child(
                ghost_action_button(("bookmark-remove", ix), cx)
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        cx.stop_propagation();
                        this.remove_bookmark(&remove_target, cx);
                    }))
                    .child(ui_icon(IconName::Close, Size::XSmall)),
            )
            .into_any_element()
    }
}

/// Applies content-hugging vertical sizing and an optional proportional ceiling to a sidebar section.
pub(super) fn apply_sidebar_section_height(
    el: Stateful<Div>,
    max_height_ratio: Option<f32>,
) -> Stateful<Div> {
    let base = el.min_h_0().overflow_hidden().flex().flex_col();
    match max_height_ratio {
        Some(ratio) => base.flex_shrink_0().max_h(relative(ratio)),
        None => base.flex_initial(),
    }
}

/// Renders an independently vertically scrollable sidebar list with an explicit scrollbar ID.
///
/// Using `Scrollbar::vertical` with an explicit ID avoids element ID collisions caused by
/// `ScrollableElement::vertical_scrollbar`, which derives IDs from `Location::caller()`.
pub(super) fn render_scrollable_section_body(
    viewport_id: &'static str,
    list_id: &'static str,
    scrollbar_id: &'static str,
    scroll_handle: &ScrollHandle,
    items: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(viewport_id)
        .test_support()
        .relative()
        .flex_initial()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .id(list_id)
                .test_support()
                .flex_initial()
                .min_h_0()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(scroll_handle)
                // Right padding of 12px (+ 8px row padding = 20px) keeps trailing buttons clear
                // of the 16px overlay scrollbar track.
                .pl_2()
                .pr_3()
                .py_1p5()
                .flex()
                .flex_col()
                .gap_0p5()
                .children(items),
        )
        .child(
            div().absolute().inset_0().child(
                Scrollbar::vertical(scroll_handle)
                    .id(scrollbar_id)
                    .viewport_from_layout(),
            ),
        )
        .into_any_element()
}

fn sidebar_height_limits(
    show_workspaces: bool,
    show_bookmarks: bool,
    show_folders: bool,
) -> SidebarHeightLimits {
    match (show_workspaces, show_bookmarks, show_folders) {
        // Reserve at least 45% of the upper body for Folders when all three sections are visible.
        (true, true, true) => SidebarHeightLimits {
            workspaces: Some(0.25),
            bookmarks: Some(0.30),
        },
        // Cap Workspaces at 35% when Folders is visible without Bookmarks, or when Folders is
        // minimized so an overflowing Bookmarks list cannot squish Workspaces.
        (true, false, true) | (true, true, false) => SidebarHeightLimits {
            workspaces: Some(0.35),
            bookmarks: None,
        },
        (false, true, true) => SidebarHeightLimits {
            workspaces: None,
            bookmarks: Some(0.40),
        },
        _ => SidebarHeightLimits {
            workspaces: None,
            bookmarks: None,
        },
    }
}

#[cfg(test)]
mod tests;
