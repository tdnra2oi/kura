use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::theme::{section_header_icon_button, surface_colors, tab_close_button, tab_hover_bg};
use gpui_kit::base::{ScrollableMask, Tab as BaseTab, Tabs as BaseTabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, Context, FontWeight, IntoElement, MouseButton, SharedString,
    TestSupportExt as _, div, px,
};
use kura_core::model::{Tab, TabId};

/// Outer height of the horizontal tab bar (4px top breathing room + 30px tab height).
pub(super) const TAB_BAR_HEIGHT: f32 = 34.0;

const TAB_IDEAL_WIDTH: f32 = 180.0;
const TAB_MIN_WIDTH: f32 = 108.0;
const TAB_MAX_WIDTH: f32 = 200.0;

impl KuraApp {
    pub(super) fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs = self.workspaces().tabs();
        let tab_count = tabs.len();
        let active_id = self.workspaces().active_tab_id();
        let can_close = tab_count > 1;

        let tab_elements: Vec<AnyElement> = tabs
            .iter()
            .enumerate()
            .map(|(ix, tab)| {
                self.render_tab_item(ix, tab_count, tab, tab.id == active_id, can_close, cx)
            })
            .collect();

        let tab_metas: Vec<(TabId, SharedString, bool)> = tabs
            .iter()
            .map(|tab| (tab.id, tab.title.clone().into(), tab.id == active_id))
            .collect();
        let app_weak = cx.weak_entity();

        let theme = cx.theme();
        let surfaces = surface_colors(cx);
        let tab_bar_bg = surfaces.tab_bar;
        let border_color = theme.border;

        let new_tab_btn = div()
            .h_full()
            .pb(px(1.0))
            .flex()
            .items_center()
            .flex_shrink_0()
            .child(
                section_header_icon_button("new-tab-btn", cx)
                    .aria_label("New tab")
                    .test_support()
                    .on_click(cx.listener(|this, _ev, window, cx| {
                        this.open_new_tab(window, cx);
                    }))
                    .child(ui_icon(IconName::Plus, Size::Small)),
            );

        let all_tabs_menu = div()
            .ml_auto()
            .h_full()
            .pb(px(1.0))
            .flex()
            .items_center()
            .flex_shrink_0()
            .child(
                Button::new("tab-bar-menu")
                    .xsmall()
                    .ghost()
                    .icon(IconName::ChevronDown)
                    .dropdown_menu(move |mut menu, _window, _cx| {
                        menu = menu.scrollable(true);
                        for (tab_id, title, is_active) in &tab_metas {
                            let tab_id = *tab_id;
                            let app_weak = app_weak.clone();
                            menu = menu.item(
                                PopupMenuItem::new(title.clone())
                                    .checked(*is_active)
                                    .on_click(move |_ev, window, cx| {
                                        if let Some(app) = app_weak.upgrade() {
                                            app.update(cx, |app, cx| {
                                                app.select_tab(tab_id, window, cx);
                                            });
                                        }
                                    }),
                            );
                        }
                        menu
                    })
                    .anchor(Anchor::TopRight),
            );

        div()
            .id("tab-bar")
            .test_support()
            .relative()
            .w_full()
            .h(px(TAB_BAR_HEIGHT))
            .px_2()
            .pt(px(4.0))
            .bg(tab_bar_bg)
            .flex()
            .items_end()
            .gap_1()
            // Bottom divider drawn behind tabs so the active tab's background cleanly masks it
            // and flows seamlessly into the toolbar below.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.0))
                    .bg(border_color),
            )
            // No `flex_1()` here so `+ Tab` sits immediately after the last tab when everything
            // fits, while shrinking and horizontally scrolling once tabs exceed the bar width.
            .child(
                div()
                    .id("tab-bar-viewport")
                    .test_support()
                    .relative()
                    .min_w_0()
                    .h_full()
                    .overflow_x_hidden()
                    .flex()
                    .items_end()
                    .child(
                        BaseTabs::new("tab-bar-list")
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_end()
                            .gap_0p5()
                            .overflow_x_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&self.tab_bar_scroll)
                            .children(tab_elements),
                    )
                    // Sibling of `BaseTabs` so `scroll_to_item(ix)` indices match tab items 1:1.
                    .child(ScrollableMask::vertical_wheel(&self.tab_bar_scroll)),
            )
            .child(new_tab_btn)
            .child(all_tabs_menu)
    }

    /// Scrolls the horizontal tab strip so the currently active tab stays visible.
    pub(super) fn scroll_active_tab_into_view(&self) {
        let active_id = self.workspaces().active_tab_id();
        if let Some(ix) = self
            .workspaces()
            .tabs()
            .iter()
            .position(|tab| tab.id == active_id)
        {
            self.tab_bar_scroll.scroll_to_item(ix);
        }
    }

    fn render_tab_item(
        &self,
        ix: usize,
        total: usize,
        tab: &Tab,
        is_active: bool,
        can_close: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab_id = tab.id;
        let theme = cx.theme();
        let surfaces = surface_colors(cx);
        let active_bg = surfaces.tab_active;
        let hover_bg = tab_hover_bg(cx);
        let active_fg = theme.foreground;
        let inactive_fg = theme.muted_foreground;
        let border_color = theme.border;
        let accent_color = theme.blue;
        let (folder_icon, folder_icon_color) = if is_active {
            (IconName::FolderOpen, accent_color)
        } else {
            (IconName::Folder, inactive_fg)
        };

        let mut tab_el = BaseTab::new(("tab-item", tab_id.0))
            .selected(is_active)
            .accessibility_label(tab.title.clone())
            .set_position(ix + 1, total)
            .w(px(TAB_IDEAL_WIDTH))
            .min_w(px(TAB_MIN_WIDTH))
            .max_w(px(TAB_MAX_WIDTH))
            .flex_shrink(1.0)
            .h_full()
            .px_2p5()
            .rounded_t_md()
            .overflow_hidden()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap_1p5()
            .cursor_pointer()
            .when(is_active, |el| {
                el.bg(active_bg)
                    .border_t_1()
                    .border_l_1()
                    .border_r_1()
                    .border_color(border_color)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(2.0))
                            .bg(accent_color),
                    )
            })
            .when(!is_active, |el| el.bg(theme.transparent).mb(px(1.0)))
            // Register hover on both active and inactive tabs so GPUI always refreshes cached
            // hover state when selection changes.
            .hover(move |s| {
                if is_active {
                    s.bg(active_bg)
                } else {
                    s.bg(hover_bg).text_color(active_fg)
                }
            })
            .on_click(cx.listener(move |this, _ev, window, cx| {
                this.select_tab(tab_id, window, cx);
            }))
            .child(ui_icon(folder_icon, Size::Small).text_color(folder_icon_color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .when(is_active, |d| {
                        d.font_weight(FontWeight::MEDIUM).text_color(active_fg)
                    })
                    .when(!is_active, |d| d.text_color(inactive_fg))
                    .child(tab.title.clone()),
            );

        if can_close {
            tab_el = tab_el.child(
                tab_close_button(("tab-close", tab_id.0), is_active, cx)
                    .aria_label(format!("Close {}", tab.title))
                    .test_support()
                    .on_mouse_down(MouseButton::Left, |_ev, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |this, _ev, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(tab_id, window, cx);
                    }))
                    .child(ui_icon(IconName::Close, Size::XSmall)),
            );
        }

        tab_el.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{TAB_BAR_HEIGHT, TAB_IDEAL_WIDTH, TAB_MAX_WIDTH, TAB_MIN_WIDTH};
    use crate::ui::test_helpers::{
        flush_async, open_test_app_with_session, open_test_app_with_workspace, temp_fixture_dir,
        workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
    use gpui_kit::{MouseButton, ScrollDelta, TestAppContext, point, px};
    use kura_core::path::{display_name_for_path, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    const SIDEBAR_PANEL_WIDTH: f32 = 255.0;

    fn session_with_tabs(paths: &[&Path], active_index: usize) -> SessionData {
        SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: Vec::new(),
                tabs: paths
                    .iter()
                    .map(|p| PersistedTab {
                        title: display_name_for_path(p),
                        current_path: p.to_path_buf(),
                    })
                    .collect(),
                active_index,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        }
    }

    #[gpui_kit::test]
    fn tab_bar_renders_above_toolbar_and_table_spanning_main_content_width(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("tb_layout_a");
        let dir_b = temp_fixture_dir("tb_layout_b");
        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (_app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, _cx| {
            let main_bounds = window.find("main-content").bounds();
            let tab_bar_bounds = window.find("tab-bar").bounds();
            let toolbar_bounds = window.find("toolbar").bounds();
            let table_bounds = window.find("table").bounds();

            assert!(
                (f32::from(tab_bar_bounds.top()) - f32::from(main_bounds.top())).abs() <= 1.0,
                "expected tab-bar flush at top of main-content"
            );
            assert!(
                (f32::from(tab_bar_bounds.size.width) - f32::from(main_bounds.size.width)).abs()
                    <= 1.0,
                "expected tab-bar width to match main-content width"
            );
            assert!(
                (f32::from(tab_bar_bounds.size.height) - TAB_BAR_HEIGHT).abs() <= 1.0,
                "expected tab-bar height ~{TAB_BAR_HEIGHT}px, got {}px",
                f32::from(tab_bar_bounds.size.height)
            );
            assert!(
                (f32::from(toolbar_bounds.top()) - f32::from(tab_bar_bounds.bottom())).abs() <= 1.0,
                "expected toolbar directly below tab-bar"
            );
            assert!(
                f32::from(table_bounds.top()) >= f32::from(toolbar_bounds.bottom()) - 1.0,
                "expected table below toolbar"
            );
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn switching_closing_and_protecting_final_tab_preserve_bookmarks(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_ops_a");
        let dir_b = temp_fixture_dir("tb_ops_b");
        fs::write(dir_b.path().join("only_b.txt"), b"b").expect("write only_b.txt");

        let ws = workspace_from_paths(&[dir_a.path()], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[1].id)
        });

        vcx.update(|window, cx| {
            assert_eq!(window.find(("tab-item", tab_a_id.0)).selected(), Some(true));
            assert_eq!(
                window.find(("tab-item", tab_b_id.0)).selected(),
                Some(false)
            );
            assert!(window.find(("tab-close", tab_a_id.0)).visible());
            assert!(window.find(("tab-close", tab_b_id.0)).visible());

            // Click inactive tab_b -> activates tab_b and reloads directory
            window.click(("tab-item", tab_b_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b_id);
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);
            assert_eq!(window.find(("tab-item", tab_b_id.0)).selected(), Some(true));

            // Close inactive tab_a -> active tab stays tab_b, bookmark remains, last tab hides ×
            window.click(("tab-close", tab_a_id.0), cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces().tab_count(), 1);
            assert_eq!(app_ref.workspaces().active_tab_id(), tab_b_id);
            assert!(app_ref.workspaces().is_bookmarked(dir_a.path()));
            assert!(window.try_find(("tab-close", tab_b_id.0)).is_none());
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert_eq!(saved_sessions.borrow()[1].workspaces[0].tabs.len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn closing_active_tab_via_close_button_switches_to_neighbor_and_syncs_file_list(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("tb_close_active_a");
        let dir_b = temp_fixture_dir("tb_close_active_b");
        fs::write(dir_a.path().join("a_file.txt"), b"a").expect("write a_file.txt");
        fs::write(dir_b.path().join("b_file.txt"), b"b").expect("write b_file.txt");

        let ws = workspace_from_paths(&[], &[dir_a.path(), dir_b.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[1].id)
        });

        vcx.update(|window, cx| {
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_a_id);
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("a_file.txt")
            );

            // Close the currently active tab via its `×` button.
            window.click(("tab-close", tab_a_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces().tab_count(), 1);
            assert_eq!(app_ref.workspaces().active_tab_id(), tab_b_id);
            assert!(paths_equal(
                &app_ref
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                dir_b.path()
            ));
            let table = app_ref.file_table.read(cx);
            assert_eq!(table.delegate().entries_len(), 1);
            assert_eq!(
                table.delegate().entry(0).map(|e| e.name.as_str()),
                Some("b_file.txt")
            );
            assert_eq!(window.find(("tab-item", tab_b_id.0)).selected(), Some(true));
            assert!(window.try_find(("tab-close", tab_b_id.0)).is_none());
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert_eq!(saved_sessions.borrow()[0].workspaces[0].tabs.len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn new_tab_button_duplicates_active_folder_and_persists_session(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_new_a");
        let ws = workspace_from_paths(&[dir_a.path()], &[dir_a.path()]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        vcx.update(|window, cx| {
            assert!(window.try_find("toolbar-home").is_none());
            assert!(window.try_find("toolbar-pin").is_none());

            window.click("new-tab-btn", cx);
            window.render_frame(cx);

            let app_ref = app.read(cx);
            assert_eq!(app_ref.workspaces().tab_count(), 2);
            assert!(paths_equal(
                &app_ref.workspaces().tabs()[0].current_path,
                dir_a.path()
            ));
            assert!(paths_equal(
                &app_ref.workspaces().tabs()[1].current_path,
                dir_a.path()
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn tab_bar_stays_visible_and_functional_when_sidebar_is_collapsed(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_collapse_a");
        let dir_b = temp_fixture_dir("tb_collapse_b");
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            session_with_tabs(&[dir_a.path(), dir_b.path()], 0),
            Vec::new(),
        );

        let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[1].id)
        });

        vcx.update(|window, cx| {
            let width_expanded = f32::from(window.find("tab-bar").bounds().size.width);

            window.click("rail-toggle-all", cx);
            window.render_frame(cx);

            assert!(window.try_find("sidebar-panel").is_none());
            assert!(window.find("tab-bar").visible());
            let width_collapsed = f32::from(window.find("tab-bar").bounds().size.width);
            assert!(
                ((width_collapsed - width_expanded) - SIDEBAR_PANEL_WIDTH).abs() <= 1.0,
                "expected tab-bar to grow by ~{SIDEBAR_PANEL_WIDTH}px when sidebar collapses (expanded={width_expanded}px, collapsed={width_collapsed}px)"
            );

            // Switch tabs and open a new tab while sidebar stays collapsed.
            window.click(("tab-item", tab_b_id.0), cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b_id);

            window.click("new-tab-btn", cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 3);

            window.click(("tab-close", tab_a_id.0), cx);
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().tab_count(), 2);
            assert_eq!(saved_sessions.borrow().len(), 4);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn tabs_stay_ideal_shrink_before_scrolling_and_pin_new_tab_on_overflow(
        cx: &mut TestAppContext,
    ) {
        // 1. Two tabs: ideal width (~180px) with `+ Tab` directly after tab 2.
        let d1 = temp_fixture_dir("tb_fit_1");
        let d2 = temp_fixture_dir("tb_fit_2");
        let (app2, saved2, opened2, mut vcx2) = open_test_app_with_session(
            cx,
            session_with_tabs(&[d1.path(), d2.path()], 0),
            Vec::new(),
        );
        let (id1, id2) = vcx2.update(|_window, cx| {
            let tabs = app2.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[1].id)
        });
        vcx2.update(|window, _cx| {
            let t1_bounds = window.find(("tab-item", id1.0)).bounds();
            let t2_bounds = window.find(("tab-item", id2.0)).bounds();
            let new_btn = window.find("new-tab-btn").bounds();
            let t1_w = f32::from(t1_bounds.size.width);
            assert!(
                (t1_w - TAB_IDEAL_WIDTH).abs() <= 2.0,
                "expected 2-tab width near {TAB_IDEAL_WIDTH}px, got {t1_w}px"
            );
            let gap = f32::from(new_btn.left()) - f32::from(t2_bounds.right());
            assert!(
                (0.0..=24.0).contains(&gap),
                "expected + Tab right beside last tab when tabs fit, got gap={gap}px"
            );
            assert!(saved2.borrow().is_empty());
            assert!(opened2.borrow().is_empty());
        });

        // 2. Six tabs in 1180px window (~885px main area): tabs shrink smoothly without overflowing.
        let six_dirs: Vec<TempDir> = (0..6)
            .map(|i| temp_fixture_dir(&format!("tb_shrink_{i}")))
            .collect();
        let six_paths: Vec<&Path> = six_dirs.iter().map(TempDir::path).collect();
        let (app6, saved6, opened6, mut vcx6) =
            open_test_app_with_session(cx, session_with_tabs(&six_paths, 0), Vec::new());
        let six_ids: Vec<_> = vcx6.update(|_window, cx| {
            app6.read(cx)
                .workspaces()
                .tabs()
                .iter()
                .map(|t| t.id)
                .collect()
        });
        vcx6.update(|window, _cx| {
            let bar_bounds = window.find("tab-bar").bounds();
            let new_btn = window.find("new-tab-btn").bounds();
            let first_w = f32::from(window.find(("tab-item", six_ids[0].0)).bounds().size.width);
            let last_right = f32::from(window.find(("tab-item", six_ids[5].0)).bounds().right());
            assert!(
                (TAB_MIN_WIDTH - 0.5..TAB_IDEAL_WIDTH).contains(&first_w),
                "expected 6 tabs to shrink into {TAB_MIN_WIDTH}..{TAB_IDEAL_WIDTH}px, got {first_w}px"
            );
            assert!(
                last_right <= f32::from(new_btn.left()) + 0.5,
                "expected all 6 shrunk tabs to fit left of + Tab (last_right={last_right}px, new_btn_left={}px)",
                f32::from(new_btn.left())
            );
            assert!(
                new_btn.right() <= bar_bounds.right(),
                "expected + Tab inside tab-bar bounds"
            );
            assert!(saved6.borrow().is_empty());
            assert!(opened6.borrow().is_empty());
        });

        // 3. Twelve tabs including a very long folder name: clamped width, single-line bar,
        //    pinned `+ Tab`, vertical-wheel horizontal scroll, and auto-scroll on `+ Tab`.
        let mut twelve_dirs: Vec<TempDir> = (0..11)
            .map(|i| temp_fixture_dir(&format!("tb_over_{i}")))
            .collect();
        twelve_dirs.push(temp_fixture_dir(
            "very_long_folder_name_that_must_truncate_inside_tab_bar_bounds",
        ));
        let twelve_paths: Vec<&Path> = twelve_dirs.iter().map(TempDir::path).collect();
        let (app12, saved12, opened12, mut vcx12) =
            open_test_app_with_session(cx, session_with_tabs(&twelve_paths, 0), Vec::new());
        let (first_id, last_id) = vcx12.update(|_window, cx| {
            let tabs = app12.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[11].id)
        });
        vcx12.update(|window, cx| {
            let bar_bounds = window.find("tab-bar").bounds();
            let viewport_bounds = window.find("tab-bar-viewport").bounds();
            let new_btn = window.find("new-tab-btn").bounds();
            let long_w = f32::from(window.find(("tab-item", last_id.0)).bounds().size.width);

            assert!(
                (TAB_MIN_WIDTH - 0.5..=TAB_MAX_WIDTH + 0.5).contains(&long_w),
                "expected overflowing long tab width clamped to {TAB_MIN_WIDTH}..={TAB_MAX_WIDTH}px, got {long_w}px"
            );
            assert!(
                (f32::from(bar_bounds.size.height) - TAB_BAR_HEIGHT).abs() <= 1.0,
                "expected single-line tab-bar height ~{TAB_BAR_HEIGHT}px"
            );
            assert!(
                new_btn.right() <= bar_bounds.right(),
                "expected + Tab pinned inside tab-bar on overflow"
            );

            // Vertical mouse wheel over tab-bar-viewport scrolls horizontally.
            let before_x = f32::from(window.find(("tab-item", first_id.0)).bounds().origin.x);
            window.scroll("tab-bar-viewport", ScrollDelta::Lines(point(0.0, -3.0)), cx);
            window.render_frame(cx);
            let after_x = f32::from(window.find(("tab-item", first_id.0)).bounds().origin.x);
            assert!(
                after_x < before_x,
                "expected vertical mouse wheel to scroll tabs left (before={before_x}px, after={after_x}px)"
            );

            // Clicking + Tab creates and scrolls the new active tab into view.
            window.click("new-tab-btn", cx);
            window.render_frame(cx);
            let created_id = app12.read(cx).workspaces().active_tab_id();
            assert_eq!(app12.read(cx).workspaces().tab_count(), 13);
            let created_bounds = window.find(("tab-item", created_id.0)).bounds();
            assert!(
                created_bounds.right() <= viewport_bounds.right() + px(2.0),
                "expected newly created tab to scroll into viewport ({created_bounds:?} vs {viewport_bounds:?})"
            );
            assert_eq!(saved12.borrow().len(), 1);
            assert!(opened12.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn tab_bar_menu_lists_all_tabs_and_switches_active_tab(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_menu_a");
        let dir_b = temp_fixture_dir("tb_menu_b");
        let title_b = display_name_for_path(dir_b.path());
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            session_with_tabs(&[dir_a.path(), dir_b.path()], 0),
            Vec::new(),
        );
        let tab_b_id = vcx.update(|_window, cx| app.read(cx).workspaces().tabs()[1].id);

        vcx.update(|window, cx| {
            window.click("tab-bar-menu", cx);
            window.render_frame(cx);
            assert!(window.find("popup-menu").visible());
            let target = window.within("popup-menu").find_by_label(title_b.as_str());
            assert!(target.visible());
            let center = target.bounds().center();
            window.pointer_down(center, MouseButton::Left, cx);
            window.pointer_up(center, MouseButton::Left, cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(app.read(cx).workspaces().active_tab_id(), tab_b_id);
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn renders_tab_bar_in_light_and_dark_themes_expanded_and_collapsed(cx: &mut TestAppContext) {
        let dir_a = temp_fixture_dir("tb_theme_a");
        let dir_b = temp_fixture_dir("tb_theme_b");
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            session_with_tabs(&[dir_a.path(), dir_b.path()], 0),
            Vec::new(),
        );
        let (tab_a_id, tab_b_id) = vcx.update(|_window, cx| {
            let tabs = app.read(cx).workspaces().tabs();
            (tabs[0].id, tabs[1].id)
        });

        vcx.update(|window, cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("tab-bar").visible());
                assert_eq!(window.find(("tab-item", tab_a_id.0)).selected(), Some(true));
                assert_eq!(
                    window.find(("tab-item", tab_b_id.0)).selected(),
                    Some(false)
                );
            }

            window.click("rail-toggle-all", cx);
            window.render_frame(cx);
            assert!(window.try_find("sidebar-panel").is_none());
            assert!(window.find("tab-bar").visible());
            assert_eq!(window.find(("tab-item", tab_a_id.0)).selected(), Some(true));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());
        });
    }
}
