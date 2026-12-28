use super::app::KuraApp;
use super::icons::{IconName, ui_icon};
use super::shortcuts::{
    QuickSwitcherClose, QuickSwitcherConfirm, QuickSwitcherMoveDown, QuickSwitcherMoveUp,
};
use super::transient_inputs::FocusPolicy;
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, FontWeight, HighlightStyle, Hsla,
    IntoElement, MouseButton, ScrollStrategy, StyledText, Subscription, TestSupportExt as _,
    UniformListScrollHandle, Window, div, hsla, px, relative, rems, uniform_list,
};
use kura_core::quick_switcher::{
    QuickSwitcherCandidate, QuickSwitcherKind, QuickSwitcherMatch, QuickSwitcherScope,
    QuickSwitcherTarget, collect_candidates, search_candidates,
};

/// Key context attached to the `Ctrl+K` quick switcher modal panel.
pub(super) const QUICK_SWITCHER_KEY_CONTEXT: &str = "QuickSwitcher";

const PALETTE_WIDTH: f32 = 560.0;
const PALETTE_TOP_OFFSET: f32 = 64.0;
const LIST_MAX_HEIGHT: f32 = 360.0;
const ROW_HEIGHT: f32 = 48.0;

/// Holds the transient state of Kura's `Ctrl+K` quick switcher palette.
///
/// Dropping this value releases its `InputState` subscription automatically via RAII.
pub(super) struct QuickSwitcher {
    input: Entity<InputState>,
    candidates: Vec<QuickSwitcherCandidate>,
    matches: Vec<QuickSwitcherMatch>,
    selected_index: usize,
    scroll_handle: UniformListScrollHandle,
    _subscription: Subscription,
}

impl QuickSwitcher {
    fn new(
        input: Entity<InputState>,
        candidates: Vec<QuickSwitcherCandidate>,
        subscription: Subscription,
    ) -> Self {
        let matches = search_candidates(&candidates, "");
        Self {
            input,
            candidates,
            matches,
            selected_index: 0,
            scroll_handle: UniformListScrollHandle::new(),
            _subscription: subscription,
        }
    }

    pub(super) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub(super) fn selected_target(&self) -> Option<QuickSwitcherTarget> {
        let matched = self.matches.get(self.selected_index)?;
        self.candidates
            .get(matched.candidate_index)
            .map(|candidate| candidate.target.clone())
    }

    fn apply_query(&mut self, query: &str) {
        self.matches = search_candidates(&self.candidates, query);
        self.selected_index = 0;
        if !self.matches.is_empty() {
            self.scroll_handle
                .scroll_to_item(0, ScrollStrategy::Nearest);
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.matches.len();
        if len == 0 {
            self.selected_index = 0;
            return;
        }
        let next = (self.selected_index as isize + delta).rem_euclid(len as isize) as usize;
        self.selected_index = next;
        self.scroll_handle
            .scroll_to_item(next, ScrollStrategy::Nearest);
    }

    fn matched_entry(
        &self,
        match_ix: usize,
    ) -> Option<(&QuickSwitcherCandidate, &QuickSwitcherMatch)> {
        let matched = self.matches.get(match_ix)?;
        let candidate = self.candidates.get(matched.candidate_index)?;
        Some((candidate, matched))
    }

    #[cfg(test)]
    pub(super) fn matched_count(&self) -> usize {
        self.matches.len()
    }

    #[cfg(test)]
    pub(super) fn selected_index(&self) -> usize {
        self.selected_index
    }

    #[cfg(test)]
    pub(super) fn matched_titles(&self) -> Vec<&str> {
        self.matches
            .iter()
            .filter_map(|m| self.candidates.get(m.candidate_index))
            .map(|c| c.title.as_str())
            .collect()
    }
}

impl KuraApp {
    /// Toggles the `Ctrl+K` quick switcher palette open or closed.
    pub(super) fn toggle_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inputs.has_quick_switcher() {
            self.close_quick_switcher(FocusPolicy::RestoreFileTable, window, cx);
        } else {
            self.open_quick_switcher(window, cx);
        }
    }

    /// Opens the quick switcher palette, dismissing any exclusive inline editor
    /// while preserving an active folder filter bar.
    pub(super) fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_inline_editor(FocusPolicy::KeepCurrent, window, cx);

        let candidates = collect_candidates(self.workspaces());
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search tabs and bookmarks..."));
        input.update(cx, |state, cx| {
            state.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_quick_switcher_input_event);

        self.inputs
            .set_quick_switcher(QuickSwitcher::new(input, candidates, subscription));
        cx.notify();
    }

    /// Closes the quick switcher palette if open.
    pub(super) fn close_quick_switcher(
        &mut self,
        focus: FocusPolicy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inputs.clear_quick_switcher() {
            if focus == FocusPolicy::RestoreFileTable {
                self.focus_file_table(window, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn quick_switcher_move_up(&mut self, cx: &mut Context<Self>) {
        if let Some(switcher) = self.inputs.quick_switcher_mut() {
            switcher.move_selection(-1);
            cx.notify();
        }
    }

    pub(super) fn quick_switcher_move_down(&mut self, cx: &mut Context<Self>) {
        if let Some(switcher) = self.inputs.quick_switcher_mut() {
            switcher.move_selection(1);
            cx.notify();
        }
    }

    pub(super) fn quick_switcher_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .inputs
            .quick_switcher()
            .and_then(QuickSwitcher::selected_target);
        if let Some(target) = target {
            self.activate_quick_switcher_target(target, window, cx);
        }
    }

    pub(super) fn render_quick_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(switcher) = self.inputs.quick_switcher() else {
            return div().into_any_element();
        };

        let input = switcher.input.clone();
        let query_non_empty = !input.read(cx).value().trim().is_empty();
        let matched_count = switcher.matches.len();
        let total_count = switcher.candidates.len();
        let scroll_handle = switcher.scroll_handle.clone();

        let theme = cx.theme();
        let backdrop_bg = if theme.is_dark() {
            hsla(0.0, 0.0, 0.0, 0.40)
        } else {
            hsla(0.0, 0.0, 0.0, 0.18)
        };
        let panel_bg = theme.popover;
        let panel_fg = theme.popover_foreground;
        let border_color = theme.border;
        let muted_fg = theme.muted_foreground;
        let count_fg = if query_non_empty && matched_count == 0 {
            theme.red
        } else {
            muted_fg
        };

        let list_body = if matched_count == 0 {
            div()
                .id("quick-switcher-empty")
                .test_support()
                .w_full()
                .py_8()
                .px_4()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(muted_fg)
                .child("No matching tabs or bookmarks")
                .into_any_element()
        } else {
            let list_height = (matched_count as f32 * ROW_HEIGHT).min(LIST_MAX_HEIGHT);
            div()
                .id("quick-switcher-list-viewport")
                .test_support()
                .relative()
                .flex_initial()
                .min_h_0()
                .w_full()
                .h(px(list_height))
                .child(
                    uniform_list(
                        "quick-switcher-list",
                        matched_count,
                        cx.processor(|this, range, _window, cx| {
                            this.render_quick_switcher_rows(range, cx)
                        }),
                    )
                    .h_full()
                    .w_full()
                    .track_scroll(&scroll_handle),
                )
                .child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&scroll_handle)
                            .id("quick-switcher-scrollbar")
                            .viewport_from_layout(),
                    ),
                )
                .into_any_element()
        };

        div()
            .id("quick-switcher-backdrop")
            .test_support()
            .absolute()
            .inset_0()
            .bg(backdrop_bg)
            .flex()
            .flex_col()
            .items_center()
            .pt(px(PALETTE_TOP_OFFSET))
            .pb_4()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, window, cx| {
                    cx.stop_propagation();
                    this.close_quick_switcher(FocusPolicy::RestoreFileTable, window, cx);
                }),
            )
            .on_mouse_down(MouseButton::Right, |_ev, _win, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Middle, |_ev, _win, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("quick-switcher-panel")
                    .test_support()
                    .key_context(QUICK_SWITCHER_KEY_CONTEXT)
                    .w(px(PALETTE_WIDTH))
                    .max_w(relative(0.9))
                    .max_h(relative(1.0))
                    .rounded_lg()
                    .bg(panel_bg)
                    .text_color(panel_fg)
                    .border_1()
                    .border_color(border_color)
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Middle, |_ev, _win, cx| {
                        cx.stop_propagation();
                    })
                    .on_action(cx.listener(|this, _: &QuickSwitcherMoveUp, _window, cx| {
                        this.quick_switcher_move_up(cx);
                    }))
                    .on_action(cx.listener(|this, _: &QuickSwitcherMoveDown, _window, cx| {
                        this.quick_switcher_move_down(cx);
                    }))
                    .on_action(cx.listener(|this, _: &QuickSwitcherConfirm, window, cx| {
                        this.quick_switcher_confirm(window, cx);
                    }))
                    // Handle both `QuickSwitcherClose` (panel focus) and `input::Escape`
                    // (propagated from the focused search `Input`).
                    .on_action(cx.listener(|this, _: &QuickSwitcherClose, window, cx| {
                        this.close_quick_switcher(FocusPolicy::RestoreFileTable, window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &Escape, window, cx| {
                        this.close_quick_switcher(FocusPolicy::RestoreFileTable, window, cx);
                    }))
                    // Search header
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(border_color)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(ui_icon(IconName::Search, Size::Small).text_color(muted_fg))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(rems(1.5))
                                    .flex()
                                    .items_center()
                                    .child(
                                        Input::new(&input)
                                            .id("quick-switcher-input")
                                            .appearance(false)
                                            .small()
                                            .w_full()
                                            .aria_label("Search tabs and bookmarks"),
                                    ),
                            )
                            .when(query_non_empty, |d| {
                                d.child(
                                    div()
                                        .id("quick-switcher-count")
                                        .test_support()
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(count_fg)
                                        .child(format!("{matched_count} / {total_count}")),
                                )
                            }),
                    )
                    // Candidate list
                    .child(list_body)
                    // Footer hint bar
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_3()
                            .py_1p5()
                            .border_t_1()
                            .border_color(border_color)
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(muted_fg)
                            .child("↑↓ Navigate  ·  Enter Open  ·  Esc Close")
                            .child(format!("{total_count} items")),
                    ),
            )
            .into_any_element()
    }

    fn render_quick_switcher_rows(
        &self,
        range: std::ops::Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let Some(switcher) = self.inputs.quick_switcher() else {
            return Vec::new();
        };

        let selected_index = switcher.selected_index;
        let theme = cx.theme();
        let active_row_bg = theme.list_active;
        let hover_row_bg = theme.list_hover;
        let fg = theme.popover_foreground;
        let muted_fg = theme.muted_foreground;
        let accent_fg = theme.blue;
        let badge_bg = theme.secondary;
        let badge_fg = theme.secondary_foreground;

        range
            .filter_map(|match_ix| {
                let (candidate, matched) = switcher.matched_entry(match_ix)?;
                let is_selected = match_ix == selected_index;
                let target = candidate.target.clone();

                let (leading_icon, leading_color) = match (candidate.scope, candidate.kind) {
                    (QuickSwitcherScope::ActiveWorkspace, QuickSwitcherKind::Tab)
                        if candidate.is_active_tab =>
                    {
                        (IconName::FolderOpen, accent_fg)
                    }
                    (QuickSwitcherScope::ActiveWorkspace, QuickSwitcherKind::Tab) => {
                        (IconName::Folder, muted_fg)
                    }
                    (_, QuickSwitcherKind::Bookmark) => (IconName::StarFill, accent_fg),
                    (QuickSwitcherScope::OtherWorkspace, QuickSwitcherKind::Tab) => {
                        (IconName::SquareStack, muted_fg)
                    }
                };

                let kind_label = match candidate.kind {
                    QuickSwitcherKind::Tab => "Tab",
                    QuickSwitcherKind::Bookmark => "Bookmark",
                };
                let is_other_ws = candidate.scope == QuickSwitcherScope::OtherWorkspace;
                let show_tab_bookmark_star =
                    candidate.kind == QuickSwitcherKind::Tab && candidate.is_bookmarked;

                let row = div()
                    .id(("quick-switcher-item", match_ix))
                    .test_support()
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .cursor_pointer()
                    .when(is_selected, |d| d.bg(active_row_bg))
                    .when(!is_selected, |d| d.hover(move |s| s.bg(hover_row_bg)))
                    .on_click(cx.listener(move |this, _ev, window, cx| {
                        this.activate_quick_switcher_target(target.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .text_color(leading_color)
                            .child(ui_icon(leading_icon, Size::Small)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap_0p5()
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .font_weight(
                                                if is_selected || candidate.is_active_tab {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                },
                                            )
                                            .text_color(fg)
                                            .child(render_highlighted_text(
                                                &candidate.title,
                                                &matched.title_match_indices,
                                                accent_fg,
                                            )),
                                    )
                                    .when(show_tab_bookmark_star, |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_color(accent_fg)
                                                .child(ui_icon(IconName::StarFill, Size::XSmall)),
                                        )
                                    })
                                    .when(candidate.is_active_tab, |d| {
                                        d.child(render_badge(
                                            "Current",
                                            accent_fg.opacity(0.14),
                                            accent_fg,
                                        ))
                                    })
                                    .when(is_other_ws, |d| {
                                        d.child(render_badge(
                                            candidate.workspace_name.clone(),
                                            badge_bg,
                                            badge_fg,
                                        ))
                                    })
                                    .child(render_badge(kind_label, badge_bg, muted_fg)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(render_highlighted_text(
                                        &candidate.path_display,
                                        &matched.path_match_indices,
                                        accent_fg,
                                    )),
                            ),
                    )
                    .into_any_element();

                Some(row)
            })
            .collect()
    }

    fn on_quick_switcher_input_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            let query = input.read(cx).value().to_string();
            if let Some(switcher) = self.inputs.quick_switcher_mut() {
                switcher.apply_query(&query);
                cx.notify();
            }
        }
    }
}

fn render_highlighted_text(
    text: &str,
    match_char_indices: &[usize],
    highlight_color: Hsla,
) -> AnyElement {
    let ranges = char_indices_to_byte_ranges(text, match_char_indices);
    if ranges.is_empty() {
        return text.to_string().into_any_element();
    }

    let style = HighlightStyle {
        color: Some(highlight_color),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> =
        ranges.into_iter().map(|range| (range, style)).collect();

    StyledText::new(text.to_string())
        .with_highlights(highlights)
        .into_any_element()
}

fn char_indices_to_byte_ranges(
    text: &str,
    match_char_indices: &[usize],
) -> Vec<std::ops::Range<usize>> {
    if match_char_indices.is_empty() {
        return Vec::new();
    }

    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut target_iter = match_char_indices.iter().copied().peekable();

    for (char_ix, (byte_start, ch)) in text.char_indices().enumerate() {
        while target_iter.peek().is_some_and(|&target| target < char_ix) {
            target_iter.next();
        }
        if target_iter.peek() == Some(&char_ix) {
            target_iter.next();
            let byte_end = byte_start + ch.len_utf8();
            if let Some(last) = ranges.last_mut()
                && last.end == byte_start
            {
                last.end = byte_end;
            } else {
                ranges.push(byte_start..byte_end);
            }
        }
    }

    ranges
}

fn render_badge(label: impl Into<gpui_kit::SharedString>, bg: Hsla, fg: Hsla) -> gpui_kit::Div {
    div()
        .flex_shrink_0()
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(bg)
        .text_xs()
        .text_color(fg)
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use crate::ui::test_helpers::{
        flush_async, open_test_app, open_test_app_with_session, open_test_app_with_workspace,
        temp_fixture_dir, workspace_from_paths,
    };
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Focusable as _, TestAppContext};
    use kura_core::path::{display_name_for_path, paths_equal};
    use kura_core::session::{PersistedTab, PersistedWorkspace, SessionData};
    use kura_core::sidebar::SidebarState;
    use std::fs;
    use std::path::Path;

    fn persisted_tab(path: &Path) -> PersistedTab {
        PersistedTab {
            title: display_name_for_path(path),
            current_path: path.to_path_buf(),
        }
    }

    #[test]
    fn char_indices_to_byte_ranges_coalesces_adjacent_ascii_and_unicode_spans() {
        use super::char_indices_to_byte_ranges;

        assert_eq!(
            char_indices_to_byte_ranges("kura-core", &[]),
            Vec::<std::ops::Range<usize>>::new()
        );
        assert_eq!(
            char_indices_to_byte_ranges("kura-core", &[0, 1, 5, 7]),
            vec![0..2, 5..6, 7..8]
        );
        // Japanese 3-byte UTF-8 characters (`議事録_2026`): chars 0,1,2 -> bytes 0..9
        assert_eq!(
            char_indices_to_byte_ranges("議事録_2026", &[0, 1, 2, 4]),
            vec![0..9, 10..11]
        );
    }

    #[gpui_kit::test]
    fn ctrl_k_toggles_palette_and_escape_or_backdrop_restores_file_table_focus(
        cx: &mut TestAppContext,
    ) {
        let dir_a = temp_fixture_dir("qs_toggle_a");
        let dir_b = temp_fixture_dir("qs_toggle_b");
        fs::write(dir_a.path().join("a.txt"), b"a").expect("write a.txt");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[dir_a.path(), dir_b.path()]);

        // 1. Ctrl+K opens palette and focuses search input; Ctrl+K again closes and restores focus.
        vcx.update(|window, cx| {
            assert!(window.try_find("quick-switcher-panel").is_none());

            window.press("ctrl-k", cx);
            window.render_frame(cx);
            assert!(window.find("quick-switcher-panel").visible());
            assert!(
                app.read(cx)
                    .inputs
                    .quick_switcher()
                    .expect("quick switcher open")
                    .is_focused(window, cx)
            );

            window.press("ctrl-k", cx);
            window.render_frame(cx);
            assert!(window.try_find("quick-switcher-panel").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
        });

        // 2. Escape closes immediately on first press even with non-empty query.
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);
            window.input("toggle", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("quick-switcher-count").visible());

            window.press("escape", cx);
            window.render_frame(cx);
            assert!(window.try_find("quick-switcher-panel").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
        });

        // 3. Clicking the backdrop dismisses palette and restores focus to file_table.
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);
            assert!(window.find("quick-switcher-panel").visible());

            // Click at top-left corner of backdrop (outside centered panel).
            window.click_at(
                "quick-switcher-backdrop",
                gpui_kit::point(gpui_kit::px(8.0), gpui_kit::px(8.0)),
                cx,
            );
            window.render_frame(cx);

            assert!(window.try_find("quick-switcher-panel").is_none());
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn fuzzy_substring_and_japanese_search_with_arrow_wrap_and_enter_switches_tabs(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("qs_search");
        let dir_alpha = root.path().join("alpha");
        let dir_core = root.path().join("crates").join("kura-core");
        let dir_jp = root.path().join("議事録_2026");
        fs::create_dir_all(&dir_alpha).expect("create alpha");
        fs::create_dir_all(&dir_core).expect("create kura-core");
        fs::create_dir_all(&dir_jp).expect("create jp");
        fs::write(dir_core.join("lib.rs"), b"core").expect("write lib.rs");
        fs::write(dir_jp.join("memo.txt"), b"memo").expect("write memo.txt");

        let ws = workspace_from_paths(&[], &[&dir_alpha, &dir_core, &dir_jp]);
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_workspace(cx, ws);

        // 1. Arrow wrap-around (0 -> 2 via Up, 2 -> 0 -> 1 via Down) + Enter switches to kura-core.
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);

            let qs = app.read(cx).inputs.quick_switcher().expect("open");
            assert_eq!(qs.matched_count(), 3);
            assert_eq!(qs.selected_index(), 0);

            window.press("up", cx);
            assert_eq!(
                app.read(cx)
                    .inputs
                    .quick_switcher()
                    .expect("open")
                    .selected_index(),
                2
            );

            window.press("down", cx);
            assert_eq!(
                app.read(cx)
                    .inputs
                    .quick_switcher()
                    .expect("open")
                    .selected_index(),
                0
            );

            window.press("down", cx);
            assert_eq!(
                app.read(cx)
                    .inputs
                    .quick_switcher()
                    .expect("open")
                    .selected_index(),
                1
            );

            window.press("enter", cx);
            window.render_frame(cx);

            assert!(window.try_find("quick-switcher-panel").is_none());
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &dir_core
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
        });

        // 2. Fuzzy query ("krcre" -> kura-core) and Japanese query ("議事録" -> 議事録_2026).
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);
            window.input("krcre", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            let qs = app.read(cx).inputs.quick_switcher().expect("open");
            assert_eq!(qs.matched_titles(), vec!["kura-core"]);
            window.press("escape", cx);
            window.render_frame(cx);

            window.press("ctrl-k", cx);
            window.render_frame(cx);
            window.input("議事録", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            let qs = app.read(cx).inputs.quick_switcher().expect("open");
            assert_eq!(qs.matched_titles(), vec!["議事録_2026"]);
            window.press("enter", cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &dir_jp
            ));
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("memo.txt")
            );
        });

        // 3. No-match query shows empty state and Enter is a safe no-op.
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);
            window.input("zzzz_no_match", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.find("quick-switcher-empty").visible());
            let saves_before = saved_sessions.borrow().len();
            window.press("enter", cx);
            window.render_frame(cx);
            assert!(window.find("quick-switcher-panel").visible());
            assert_eq!(saved_sessions.borrow().len(), saves_before);
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn bookmarks_and_other_workspaces_jump_in_single_save_and_support_click(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("qs_multi_ws");
        let dev_main = root.path().join("dev_main");
        let dev_bm = root.path().join("dev_bookmark");
        let fin_tab = root.path().join("fin_invoices");
        let fin_bm = root.path().join("fin_receipts");
        for dir in [&dev_main, &dev_bm, &fin_tab, &fin_bm] {
            fs::create_dir(dir).expect("create dir");
        }
        fs::write(fin_tab.join("dec.pdf"), b"pdf").expect("write dec.pdf");

        let session = SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Dev".to_string(),
                    bookmarks: vec![dev_main.clone(), dev_bm.clone()],
                    tabs: vec![persisted_tab(&dev_main)],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Finance".to_string(),
                    bookmarks: vec![fin_bm.clone()],
                    tabs: vec![persisted_tab(&fin_tab)],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };

        let (app, saved_sessions, opened_files, mut vcx) =
            open_test_app_with_session(cx, session, Vec::new());

        let (dev_ws_id, fin_ws_id) = vcx.update(|_window, cx| {
            let list = app.read(cx).workspaces().workspaces();
            (list[0].id(), list[1].id())
        });

        // 1. Active workspace bookmark (`dev_main` deduplicated -> 4 total candidates).
        //    Confirming `dev_bookmark` opens it as a new tab in Dev in a single save.
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);
            let qs = app.read(cx).inputs.quick_switcher().expect("open");
            assert_eq!(
                qs.matched_titles(),
                vec!["dev_main", "dev_bookmark", "fin_invoices", "fin_receipts"]
            );

            window.input("dev_bookmark", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
            window.render_frame(cx);

            assert_eq!(app.read(cx).workspaces().active_workspace_id(), dev_ws_id);
            assert_eq!(app.read(cx).workspaces().tab_count(), 2);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &dev_bm
            ));
            assert_eq!(saved_sessions.borrow().len(), 1);
        });

        // 2. Selecting another workspace's tab (`fin_invoices`) via click switches workspace
        //    and loads that tab in a single session save.
        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);
            window.input("finance inv", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(
                app.read(cx)
                    .inputs
                    .quick_switcher()
                    .expect("open")
                    .matched_titles(),
                vec!["fin_invoices"]
            );

            window.click(("quick-switcher-item", 0usize), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(window.try_find("quick-switcher-panel").is_none());
            assert_eq!(app.read(cx).workspaces().active_workspace_id(), fin_ws_id);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &fin_tab
            ));
            assert_eq!(saved_sessions.borrow().len(), 2);
            assert_eq!(
                app.read(cx)
                    .file_table
                    .read(cx)
                    .delegate()
                    .entry(0)
                    .map(|e| e.name.as_str()),
                Some("dec.pdf")
            );
            assert!(app.read(cx).file_table.focus_handle(cx).is_focused(window));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn quick_switcher_isolates_background_shortcuts_preserves_filter_and_renders_both_themes(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("qs_iso_theme");
        let child = root.path().join("child");
        fs::create_dir(&child).expect("create child");
        fs::write(child.join("invoice.txt"), b"1").expect("write invoice");
        fs::write(child.join("notes.txt"), b"2").expect("write notes");

        let (app, opened_files, mut vcx) = open_test_app(cx, &[&child]);

        // 1. Activate folder filter, open address bar, then press Ctrl+K:
        //    address bar is dismissed while folder filter stays active.
        vcx.update(|window, cx| {
            window.press("ctrl-f", cx);
            window.render_frame(cx);
            window.input("invoice", cx);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.press("ctrl-l", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_some());

            window.press("ctrl-k", cx);
            window.render_frame(cx);
            assert!(app.read(cx).inputs.address_bar_editor().is_none());
            assert!(window.find("quick-switcher-panel").visible());
            assert!(window.find("file-filter-bar").visible());
            assert_eq!(app.read(cx).file_table.read(cx).delegate().entries_len(), 1);

            // 2. Pressing Backspace / Alt+Left / '/' on empty quick switcher input must not
            //    navigate up to `root` behind the palette.
            window.press("backspace", cx);
            window.press("alt-left", cx);
            window.press("/", cx);
            window.render_frame(cx);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &child
            ));
            assert!(window.find("quick-switcher-panel").visible());

            // 3. Renders cleanly in both Light and Dark themes.
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("quick-switcher-panel").visible());
                assert!(window.find(("quick-switcher-item", 0usize)).visible());
            }
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn quick_switcher_clamps_within_short_window_bounds(cx: &mut TestAppContext) {
        use crate::ui::test_helpers::open_test_app_with_session_and_size;
        use gpui_kit::{px, size};

        let root = temp_fixture_dir("qs_short_win");
        let mut tabs = Vec::new();
        for i in 0..12 {
            let dir = root.path().join(format!("folder_{i:02}"));
            fs::create_dir(&dir).expect("create numbered dir");
            tabs.push(persisted_tab(&dir));
        }

        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: "Default".to_string(),
                bookmarks: Vec::new(),
                tabs,
                active_index: 0,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };

        let (_app, _saved, opened_files, mut vcx) = open_test_app_with_session_and_size(
            cx,
            session,
            Vec::new(),
            size(px(900.0), px(360.0)),
        );

        vcx.update(|window, cx| {
            window.press("ctrl-k", cx);
            window.render_frame(cx);

            let panel_bounds = window.find("quick-switcher-panel").bounds();
            let viewport_bounds = window.find("quick-switcher-list-viewport").bounds();
            assert!(
                panel_bounds.bottom() <= px(360.0),
                "expected palette bottom ({:?}) to stay inside 360px window",
                panel_bounds.bottom()
            );
            assert!(
                viewport_bounds.size.height > px(0.0),
                "expected list viewport to remain visible in short window"
            );
            assert!(opened_files.borrow().is_empty());
        });
    }
}
