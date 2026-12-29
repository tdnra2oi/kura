use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{chip_button, ghost_action_button, section_header_icon_button, surface_colors};
use gpui_kit::base::{ElementExt as _, InteractiveElementExt as _};
use gpui_kit::component::resizable::resize_handle;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Axis, Context, Empty, FontWeight, IntoElement, MouseButton, MouseDownEvent, Point,
    Render, ScrollHandle, TestSupportExt as _, Window, div, px,
};
use kura_core::path::display_name_for_path;
use kura_core::sidebar::{
    ResizableSidebarSection, SidebarSection, SidebarSectionRatios, SidebarVisibility,
};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

pub(super) const SECTION_HEADER_HEIGHT: f32 = 30.0;
pub(super) const MIN_SIDEBAR_SECTION_HEIGHT: f32 = 68.0;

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

/// Drag payload carried by vertical resize handles between upper sidebar sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SidebarSectionDrag {
    upper: ResizableSidebarSection,
    lower: ResizableSidebarSection,
}

impl Render for SidebarSectionDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveSidebarResize {
    upper: ResizableSidebarSection,
    lower: ResizableSidebarSection,
    start_y: f32,
    start_ratios: SidebarSectionRatios,
    container_height: f32,
    changed: bool,
}

/// Tracks the measured upper-sidebar container height and active boundary drag state.
#[derive(Default)]
pub(super) struct SidebarResizeState {
    upper_body_height: Rc<Cell<f32>>,
    pressed_y: Option<f32>,
    active: Option<ActiveSidebarResize>,
}

impl SidebarResizeState {
    pub(super) fn is_dragging(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn record_press(&mut self, y: f32) {
        self.pressed_y = Some(y);
    }

    pub(super) fn start_drag(
        &mut self,
        upper: ResizableSidebarSection,
        lower: ResizableSidebarSection,
        fallback_y: f32,
        start_ratios: SidebarSectionRatios,
    ) {
        let start_y = self.pressed_y.take().unwrap_or(fallback_y);
        let container_height = self.upper_body_height.get();
        if !container_height.is_finite() || container_height <= 0.0 {
            self.active = None;
            return;
        }
        self.active = Some(ActiveSidebarResize {
            upper,
            lower,
            start_y,
            start_ratios,
            container_height,
            changed: false,
        });
    }

    pub(super) fn update_drag(
        &mut self,
        current_y: f32,
        visibility: SidebarVisibility,
        current_ratios: SidebarSectionRatios,
    ) -> Option<SidebarSectionRatios> {
        let active = self.active.as_mut()?;
        let delta_y = current_y - active.start_y;
        let next = active.start_ratios.resize_pair(
            active.upper,
            active.lower,
            visibility,
            delta_y,
            active.container_height,
            MIN_SIDEBAR_SECTION_HEIGHT,
        );
        if next == current_ratios {
            return None;
        }
        active.changed = true;
        Some(next)
    }

    pub(super) fn finish_drag(&mut self) -> bool {
        self.pressed_y = None;
        self.active.take().is_some_and(|active| active.changed)
    }

    fn effective_min_section_height(&self, visible_count: usize) -> f32 {
        let container_height = self.upper_body_height.get();
        if visible_count == 0 || !container_height.is_finite() || container_height <= 0.0 {
            return MIN_SIDEBAR_SECTION_HEIGHT;
        }
        MIN_SIDEBAR_SECTION_HEIGHT.min(container_height / visible_count as f32)
    }

    fn upper_body_height_cell(&self) -> Rc<Cell<f32>> {
        Rc::clone(&self.upper_body_height)
    }
}

struct SectionHeaderConfig {
    bar_id: &'static str,
    heading_id: &'static str,
    title: &'static str,
    minimize_id: &'static str,
    minimize_aria_label: &'static str,
    section: SidebarSection,
    show_top_border: bool,
    extra_action: Option<AnyElement>,
}

impl KuraApp {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show_drives = self.sidebar.is_visible(SidebarSection::Drives);
        let visible_sections: Vec<ResizableSidebarSection> = ResizableSidebarSection::ALL
            .into_iter()
            .filter(|section| self.sidebar.is_visible(section.as_sidebar_section()))
            .collect();
        let visibility = self.sidebar.visibility();
        let ratios = self.sidebar.section_ratios();
        let upper_body_height = self.sidebar_resize.upper_body_height_cell();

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

        let min_section_height = self
            .sidebar_resize
            .effective_min_section_height(visible_sections.len());
        let upper_section_slots: Vec<AnyElement> = visible_sections
            .iter()
            .copied()
            .enumerate()
            .map(|(ix, section)| {
                let upper_sibling = ix.checked_sub(1).map(|prev| visible_sections[prev]);
                self.render_resizable_sidebar_slot(
                    section,
                    upper_sibling,
                    ratios.visible_share(section, visibility),
                    min_section_height,
                    cx,
                )
            })
            .collect();

        let theme = cx.theme();
        let sidebar_bg = surface_colors(cx).sidebar;
        let sidebar_border = theme.sidebar_border;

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
                    .on_prepaint(move |bounds, _window, _cx| {
                        upper_body_height.set(f32::from(bounds.size.height));
                    })
                    .children(upper_section_slots),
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

    fn render_resizable_sidebar_slot(
        &self,
        section: ResizableSidebarSection,
        upper_sibling: Option<ResizableSidebarSection>,
        weight: f32,
        min_section_height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = match section {
            ResizableSidebarSection::Workspaces => self.render_workspaces_panel(cx),
            ResizableSidebarSection::Bookmarks => self.render_bookmarks_panel(cx),
            ResizableSidebarSection::Folders => self.render_folders_panel(cx),
        };

        let mut slot = div()
            .id(section_slot_id(section))
            .relative()
            .flex_basis(px(0.0))
            .flex_shrink_1()
            .min_h(px(min_section_height))
            .flex()
            .flex_col()
            .child(content)
            .when_some(upper_sibling, |d, upper| {
                d.child(Self::render_section_resize_handle(upper, section, cx))
            });
        slot.style().flex_grow = Some(weight);
        slot.into_any_element()
    }

    fn render_workspaces_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let new_workspace_btn = Self::render_new_workspace_button(cx);
        let workspace_items = self.render_workspace_items(cx);

        div()
            .id("sidebar-workspaces-section")
            .test_support()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(Self::render_section_header(
                SectionHeaderConfig {
                    bar_id: "sidebar-workspaces-header",
                    heading_id: "sidebar-workspaces-heading",
                    title: "Workspaces",
                    minimize_id: "sidebar-workspaces-minimize",
                    minimize_aria_label: "Minimize Workspaces",
                    section: SidebarSection::Workspaces,
                    show_top_border: false,
                    extra_action: Some(new_workspace_btn),
                },
                cx,
            ))
            .child(render_scrollable_section_body(
                "sidebar-workspaces-viewport",
                "sidebar-workspaces-list",
                "sidebar-workspaces-scrollbar",
                self.sidebar_scroll.workspaces(),
                workspace_items,
            ))
            .into_any_element()
    }

    fn render_bookmarks_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let bookmark_items: Vec<AnyElement> = self
            .workspaces()
            .bookmarks()
            .iter()
            .enumerate()
            .map(|(ix, path)| Self::render_sidebar_bookmark(ix, path, cx))
            .collect();
        let muted_fg = cx.theme().muted_foreground;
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
            .id("sidebar-bookmarks-section")
            .test_support()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(Self::render_section_header(
                SectionHeaderConfig {
                    bar_id: "sidebar-bookmarks-header",
                    heading_id: "sidebar-bookmarks-heading",
                    title: "Bookmarks",
                    minimize_id: "sidebar-bookmarks-minimize",
                    minimize_aria_label: "Minimize Bookmarks",
                    section: SidebarSection::Bookmarks,
                    show_top_border: false,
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
            ))
            .into_any_element()
    }

    fn render_folders_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("sidebar-folders-section")
            .test_support()
            .size_full()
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
                    show_top_border: false,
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
            )
            .into_any_element()
    }

    fn render_section_resize_handle(
        upper: ResizableSidebarSection,
        lower: ResizableSidebarSection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = cx.weak_entity();
        resize_handle(section_resize_handle_id(upper, lower), Axis::Vertical)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _window, _cx| {
                    this.sidebar_resize.record_press(f32::from(ev.position.y));
                }),
            )
            .on_double_click(cx.listener(|this, _ev, _window, cx| {
                this.reset_sidebar_section_ratios(cx);
            }))
            .on_drag(
                SidebarSectionDrag { upper, lower },
                move |drag, _position, window, cx| {
                    let start_y = f32::from(window.mouse_position().y);
                    if let Err(err) = app.update(cx, |this, _cx| {
                        this.begin_sidebar_section_resize(drag.upper, drag.lower, start_y);
                    }) {
                        tracing::trace!(
                            error = %err,
                            "KuraApp dropped before starting sidebar section resize"
                        );
                    }
                    cx.new(|_| *drag)
                },
            )
            .into_any_element()
    }

    fn render_section_header(config: SectionHeaderConfig, cx: &mut Context<Self>) -> AnyElement {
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

/// Renders an independently vertically scrollable sidebar list with an explicit scrollbar ID.
///
/// Using `Scrollbar::vertical` with an explicit ID avoids element ID collisions caused by
/// `ScrollableElement::vertical_scrollbar`, which derives IDs from `Location::caller()`.
fn render_scrollable_section_body(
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
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .id(list_id)
                .test_support()
                .flex_1()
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

const fn section_slot_id(section: ResizableSidebarSection) -> &'static str {
    match section {
        ResizableSidebarSection::Workspaces => "sidebar-workspaces-slot",
        ResizableSidebarSection::Bookmarks => "sidebar-bookmarks-slot",
        ResizableSidebarSection::Folders => "sidebar-folders-slot",
    }
}

const fn section_resize_handle_id(
    upper: ResizableSidebarSection,
    lower: ResizableSidebarSection,
) -> &'static str {
    match (upper, lower) {
        (ResizableSidebarSection::Workspaces, ResizableSidebarSection::Bookmarks) => {
            "sidebar-resize-workspaces-bookmarks"
        }
        (ResizableSidebarSection::Bookmarks, ResizableSidebarSection::Folders) => {
            "sidebar-resize-bookmarks-folders"
        }
        _ => "sidebar-resize-workspaces-folders",
    }
}

#[cfg(test)]
mod tests;
