use gpui_kit::component::{ActiveTheme as _, Colorize as _, Theme};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, Hsla, Stateful, div, px};

/// Three-tier background surface colors derived from `ActiveTheme`, plus the
/// sidebar section header / tab-bar band and the active-tab / toolbar surface.
///
/// Light mode steps darker outward from the primary file-list canvas; dark mode
/// steps lighter outward so all three panes remain clearly distinct (including
/// when the sidebar is collapsed and the icon rail borders the file list).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SurfaceColors {
    pub(super) icon_rail: Hsla,
    pub(super) sidebar_section_header: Hsla,
    pub(super) tab_bar: Hsla,
    pub(super) tab_active: Hsla,
    pub(super) sidebar: Hsla,
    pub(super) file_list: Hsla,
}

/// Derives the three-tier background surface palette from the active theme.
pub(super) fn surface_colors(cx: &App) -> SurfaceColors {
    surface_colors_for_theme(cx.theme())
}

/// Standard chip-style button used for drive chips.
pub(super) fn chip_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = chip_hover_bg(cx);

    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .bg(theme.secondary)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .text_xs()
        .text_color(theme.secondary_foreground)
}

/// Square toolbar toggle icon button with active/inactive styling and a single hover style.
pub(super) fn icon_toggle_button(
    id: impl Into<ElementId>,
    active: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let (bg, hover_bg, text_color) = if active {
        (theme.list_active, theme.list_active, theme.blue)
    } else {
        (
            theme.secondary,
            chip_hover_bg(cx),
            theme.secondary_foreground,
        )
    };

    div()
        .id(id)
        .w(px(28.0))
        .h(px(26.0))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .text_sm()
        .text_color(text_color)
}

/// Toolbar navigation/action icon button with optional disabled styling.
pub(super) fn icon_button(id: impl Into<ElementId>, enabled: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = chip_hover_bg(cx);
    let text_color = if enabled {
        theme.secondary_foreground
    } else {
        theme.muted_foreground.opacity(0.5)
    };

    div()
        .id(id)
        .w(px(28.0))
        .h(px(26.0))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(theme.secondary)
        .when(enabled, |d| {
            d.hover(move |s| s.bg(hover_bg)).cursor_pointer()
        })
        .text_sm()
        .text_color(text_color)
}

/// Subtle inline row action button (e.g. bookmark remove and tab close).
pub(super) fn ghost_action_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = theme.sidebar_accent;
    let hover_fg = theme.sidebar_accent_foreground;

    div()
        .id(id)
        .w(px(20.0))
        .h(px(20.0))
        .rounded_sm()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_xs()
        .text_color(theme.muted_foreground)
}

/// Compact dismiss button (`×`) embedded inside an inline error banner.
pub(super) fn error_banner_dismiss_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = theme.red.opacity(0.18);
    let fg = theme.red;

    div()
        .id(id)
        .w(px(20.0))
        .h(px(20.0))
        .rounded_sm()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .text_xs()
        .text_color(fg)
}

/// Compact filled inline pill button (e.g. folder "+Tab").
pub(super) fn pill_action_button(
    id: impl Into<ElementId>,
    text_color: Hsla,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = theme.primary;
    let hover_fg = theme.primary_foreground;

    div()
        .id(id)
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .flex()
        .items_center()
        .justify_center()
        .gap_0p5()
        .bg(theme.secondary)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_xs()
        .text_color(text_color)
}

/// Square toggle button on the far-left vertical icon rail.
///
/// Consolidates active/inactive hover styling in a single `.hover(...)` call.
pub(super) fn rail_icon_button(id: impl Into<ElementId>, active: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let surfaces = surface_colors_for_theme(theme);
    let (bg, hover_bg, text_color, hover_fg) = if active {
        let active_bg = rail_active_bg(theme);
        (active_bg, active_bg, theme.blue, theme.blue)
    } else {
        (
            theme.transparent,
            rail_hover_bg(theme, surfaces.icon_rail),
            theme.muted_foreground,
            theme.sidebar_foreground,
        )
    };

    div()
        .id(id)
        .w(px(28.0))
        .h(px(28.0))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_sm()
        .text_color(text_color)
}

/// Neutral action button on the icon rail (e.g. collapse-all / restore-all).
pub(super) fn rail_action_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    rail_icon_button(id, false, cx)
}

/// Square ghost icon button inside a sidebar panel header bar (e.g. minimize `−`).
pub(super) fn section_header_icon_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let surfaces = surface_colors_for_theme(theme);
    let hover_bg = section_header_hover_bg(theme, surfaces.sidebar_section_header);
    let hover_fg = theme.sidebar_foreground;

    div()
        .id(id)
        .w(px(22.0))
        .h(px(22.0))
        .rounded_sm()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_xs()
        .text_color(theme.muted_foreground)
}

/// Compact close button (`×`) embedded inside a horizontal tab item.
///
/// Uses a single `.hover(...)` call to satisfy GPUI's hover-style invariant while
/// maintaining visible contrast on both active and hovered inactive tabs.
pub(super) fn tab_close_button(
    id: impl Into<ElementId>,
    is_active: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let surfaces = surface_colors_for_theme(theme);
    let base_bg = if is_active {
        surfaces.tab_active
    } else {
        tab_hover_bg_for_theme(theme, surfaces.tab_bar)
    };
    let hover_bg = if theme.is_dark() {
        base_bg.lighten(0.5)
    } else {
        base_bg.darken(0.1)
    };
    let text_color = if is_active {
        theme.muted_foreground
    } else {
        theme.muted_foreground.opacity(0.85)
    };
    let hover_fg = theme.foreground;

    div()
        .id(id)
        .w(px(18.0))
        .h(px(18.0))
        .rounded_sm()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_xs()
        .text_color(text_color)
}

/// Hover background for inactive horizontal tabs sitting on the tab-bar band.
pub(super) fn tab_hover_bg(cx: &App) -> Hsla {
    let theme = cx.theme();
    let surfaces = surface_colors_for_theme(theme);
    tab_hover_bg_for_theme(theme, surfaces.tab_bar)
}

fn surface_colors_for_theme(theme: &Theme) -> SurfaceColors {
    let file_list = theme.table;
    let sidebar = theme.tab_bar;
    let tab_active = theme.title_bar;
    let (sidebar_section_header, icon_rail) = if theme.is_dark() {
        (sidebar.lighten(0.25), sidebar.lighten(0.35))
    } else {
        (sidebar.darken(0.03), sidebar.darken(0.04))
    };

    SurfaceColors {
        icon_rail,
        sidebar_section_header,
        tab_bar: sidebar_section_header,
        tab_active,
        sidebar,
        file_list,
    }
}

fn tab_hover_bg_for_theme(theme: &Theme, tab_bar_bg: Hsla) -> Hsla {
    if theme.is_dark() {
        tab_bar_bg.lighten(0.35)
    } else {
        tab_bar_bg.darken(0.05)
    }
}

fn section_header_hover_bg(theme: &Theme, header_bg: Hsla) -> Hsla {
    if theme.is_dark() {
        header_bg.lighten(0.45)
    } else {
        header_bg.darken(0.08)
    }
}

fn rail_hover_bg(theme: &Theme, icon_rail_bg: Hsla) -> Hsla {
    if theme.is_dark() {
        icon_rail_bg.lighten(0.45)
    } else {
        icon_rail_bg.darken(0.07)
    }
}

fn rail_active_bg(theme: &Theme) -> Hsla {
    if theme.is_dark() {
        theme.blue.opacity(0.18)
    } else {
        theme.blue.opacity(0.14)
    }
}

fn chip_hover_bg(cx: &App) -> Hsla {
    let theme = cx.theme();
    if theme.is_dark() {
        theme.secondary.lighten(0.2)
    } else {
        theme.secondary.darken(0.08)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        rail_active_bg, rail_hover_bg, section_header_hover_bg, surface_colors, tab_hover_bg,
    };
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};

    #[gpui_kit::test]
    fn surface_colors_define_three_distinct_tiers_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);

        // Light mode: file_list > sidebar > sidebar_section_header > icon_rail
        cx.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            let theme = cx.theme();
            let surfaces = surface_colors(cx);

            assert_eq!(surfaces.file_list, theme.table);
            assert_ne!(surfaces.file_list, surfaces.sidebar);
            assert_ne!(surfaces.sidebar, surfaces.icon_rail);
            assert_ne!(surfaces.file_list, surfaces.icon_rail);

            assert!(
                surfaces.file_list.l > surfaces.sidebar.l,
                "light mode expected file_list ({}) brighter than sidebar ({})",
                surfaces.file_list.l,
                surfaces.sidebar.l
            );
            assert!(
                surfaces.sidebar.l > surfaces.sidebar_section_header.l,
                "light mode expected sidebar ({}) brighter than sidebar_section_header ({})",
                surfaces.sidebar.l,
                surfaces.sidebar_section_header.l
            );
            assert!(
                surfaces.sidebar_section_header.l > surfaces.icon_rail.l,
                "light mode expected sidebar_section_header ({}) brighter than icon_rail ({})",
                surfaces.sidebar_section_header.l,
                surfaces.icon_rail.l
            );
            assert!(
                (surfaces.file_list.l - surfaces.sidebar.l) >= 0.03,
                "light mode file_list/sidebar delta too small: {}",
                surfaces.file_list.l - surfaces.sidebar.l
            );
            assert!(
                (surfaces.sidebar.l - surfaces.sidebar_section_header.l) >= 0.02,
                "light mode sidebar/section_header delta too small: {}",
                surfaces.sidebar.l - surfaces.sidebar_section_header.l
            );
            assert!(
                (surfaces.sidebar_section_header.l - surfaces.icon_rail.l) >= 0.005,
                "light mode section_header/icon_rail delta too small: {}",
                surfaces.sidebar_section_header.l - surfaces.icon_rail.l
            );
            assert!(
                (surfaces.sidebar.l - surfaces.icon_rail.l) >= 0.03,
                "light mode sidebar/icon_rail delta too small: {}",
                surfaces.sidebar.l - surfaces.icon_rail.l
            );

            let header_hover = section_header_hover_bg(theme, surfaces.sidebar_section_header);
            assert!(
                (surfaces.sidebar_section_header.l - header_hover.l) >= 0.04,
                "light mode section header hover delta too small: {}",
                surfaces.sidebar_section_header.l - header_hover.l
            );

            let rail_hover = rail_hover_bg(theme, surfaces.icon_rail);
            assert_ne!(rail_hover, surfaces.icon_rail);
            assert!(
                (surfaces.icon_rail.l - rail_hover.l) >= 0.04,
                "light mode rail hover delta too small: {}",
                surfaces.icon_rail.l - rail_hover.l
            );

            let rail_active = rail_active_bg(theme);
            assert_ne!(rail_active, surfaces.icon_rail);
            assert!(rail_active.a > 0.0);

            assert_eq!(surfaces.tab_bar, surfaces.sidebar_section_header);
            assert_eq!(surfaces.tab_active, theme.title_bar);
            assert!(
                surfaces.tab_active.l > surfaces.tab_bar.l,
                "light mode expected tab_active ({}) brighter than tab_bar ({})",
                surfaces.tab_active.l,
                surfaces.tab_bar.l
            );
            assert!(
                (surfaces.tab_active.l - surfaces.tab_bar.l) >= 0.03,
                "light mode tab_active/tab_bar delta too small: {}",
                surfaces.tab_active.l - surfaces.tab_bar.l
            );
            let inactive_tab_hover = tab_hover_bg(cx);
            assert_ne!(inactive_tab_hover, surfaces.tab_bar);
            assert!(
                (surfaces.tab_bar.l - inactive_tab_hover.l) >= 0.03,
                "light mode tab hover delta too small: {}",
                surfaces.tab_bar.l - inactive_tab_hover.l
            );

            assert_ne!(surfaces.sidebar, theme.secondary);
            assert_ne!(surfaces.sidebar, theme.sidebar_border);
        });

        // Dark mode: file_list < sidebar < sidebar_section_header < icon_rail
        cx.update(|cx| {
            Theme::change(ThemeMode::Dark, None, cx);
            let theme = cx.theme();
            let surfaces = surface_colors(cx);

            assert_eq!(surfaces.file_list, theme.table);
            assert_ne!(surfaces.file_list, surfaces.sidebar);
            assert_ne!(surfaces.sidebar, surfaces.icon_rail);
            assert_ne!(surfaces.file_list, surfaces.icon_rail);

            assert!(
                surfaces.file_list.l < surfaces.sidebar.l,
                "dark mode expected file_list ({}) darker than sidebar ({})",
                surfaces.file_list.l,
                surfaces.sidebar.l
            );
            assert!(
                surfaces.sidebar.l < surfaces.sidebar_section_header.l,
                "dark mode expected sidebar ({}) darker than sidebar_section_header ({})",
                surfaces.sidebar.l,
                surfaces.sidebar_section_header.l
            );
            assert!(
                surfaces.sidebar_section_header.l < surfaces.icon_rail.l,
                "dark mode expected sidebar_section_header ({}) darker than icon_rail ({})",
                surfaces.sidebar_section_header.l,
                surfaces.icon_rail.l
            );
            assert!(
                (surfaces.sidebar.l - surfaces.file_list.l) >= 0.03,
                "dark mode sidebar/file_list delta too small: {}",
                surfaces.sidebar.l - surfaces.file_list.l
            );
            assert!(
                (surfaces.sidebar_section_header.l - surfaces.sidebar.l) >= 0.02,
                "dark mode section_header/sidebar delta too small: {}",
                surfaces.sidebar_section_header.l - surfaces.sidebar.l
            );
            assert!(
                (surfaces.icon_rail.l - surfaces.sidebar.l) >= 0.03,
                "dark mode icon_rail/sidebar delta too small: {}",
                surfaces.icon_rail.l - surfaces.sidebar.l
            );

            let header_hover = section_header_hover_bg(theme, surfaces.sidebar_section_header);
            assert!(
                (header_hover.l - surfaces.sidebar_section_header.l) >= 0.04,
                "dark mode section header hover delta too small: {}",
                header_hover.l - surfaces.sidebar_section_header.l
            );

            let rail_hover = rail_hover_bg(theme, surfaces.icon_rail);
            assert_ne!(rail_hover, surfaces.icon_rail);
            assert!(
                (rail_hover.l - surfaces.icon_rail.l) >= 0.04,
                "dark mode rail hover delta too small: {}",
                rail_hover.l - surfaces.icon_rail.l
            );

            let rail_active = rail_active_bg(theme);
            assert_ne!(rail_active, surfaces.icon_rail);
            assert!(rail_active.a > 0.0);

            assert_eq!(surfaces.tab_bar, surfaces.sidebar_section_header);
            assert_eq!(surfaces.tab_active, theme.title_bar);
            assert!(
                surfaces.tab_active.l < surfaces.tab_bar.l,
                "dark mode expected tab_active ({}) darker than tab_bar ({})",
                surfaces.tab_active.l,
                surfaces.tab_bar.l
            );
            assert!(
                (surfaces.tab_bar.l - surfaces.tab_active.l) >= 0.02,
                "dark mode tab_bar/tab_active delta too small: {}",
                surfaces.tab_bar.l - surfaces.tab_active.l
            );
            let inactive_tab_hover = tab_hover_bg(cx);
            assert_ne!(inactive_tab_hover, surfaces.tab_bar);
            assert!(
                (inactive_tab_hover.l - surfaces.tab_bar.l) >= 0.03,
                "dark mode tab hover delta too small: {}",
                inactive_tab_hover.l - surfaces.tab_bar.l
            );

            assert_ne!(surfaces.sidebar, theme.secondary);
            assert_ne!(surfaces.sidebar, theme.sidebar_border);
        });
    }
}
