use gpui_kit::component::{ActiveTheme as _, Colorize as _};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// Standard chip-style button used for drive chips and "+ Tab".
pub(super) fn chip_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    chip_toggle_button(id, false, cx)
}

/// Chip-style toggle button with active/inactive styling and a single hover style.
pub(super) fn chip_toggle_button(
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
        .px_2()
        .py_1()
        .rounded_md()
        .bg(bg)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .text_xs()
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
        .px_2()
        .py_1()
        .rounded_md()
        .bg(theme.secondary)
        .when(enabled, |d| {
            d.hover(move |s| s.bg(hover_bg)).cursor_pointer()
        })
        .text_sm()
        .text_color(text_color)
}

/// Highlighted primary CTA button (e.g. "Return Home").
pub(super) fn accent_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = theme.primary_hover;

    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .bg(theme.primary)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.primary_foreground)
}

/// Subtle inline row action button (e.g. tab Pin/Unpin and Close).
pub(super) fn ghost_action_button(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover_bg = theme.sidebar_accent;
    let hover_fg = theme.sidebar_accent_foreground;

    div()
        .id(id)
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_xs()
        .text_color(theme.muted_foreground)
}

/// Compact filled inline pill button (e.g. tab Home and folder "+Tab").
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
        .bg(theme.secondary)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .cursor_pointer()
        .text_xs()
        .text_color(text_color)
}

fn chip_hover_bg(cx: &App) -> Hsla {
    let theme = cx.theme();
    if theme.is_dark() {
        theme.secondary.lighten(0.2)
    } else {
        theme.secondary.darken(0.08)
    }
}
