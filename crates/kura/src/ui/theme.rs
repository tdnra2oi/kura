use gpui_kit::prelude::*;
use gpui_kit::*;

// Dark theme palette
pub(super) const BG_SIDEBAR: u32 = 0x181a20;
pub(super) const BG_MAIN: u32 = 0x1f222a;
pub(super) const BG_TOOLBAR: u32 = 0x252832;
pub(super) const BG_ROW_HOVER: u32 = 0x2b2f3b;
pub(super) const BG_ROW_ACTIVE: u32 = 0x323b4e;
pub(super) const BG_CHIP: u32 = 0x2a2e39;
pub(super) const BG_ACCENT: u32 = 0x3b82f6;
pub(super) const BORDER_SUBTLE: u32 = 0x2e323d;
pub(super) const TEXT_PRIMARY: u32 = 0xe5e7eb;
pub(super) const TEXT_MUTED: u32 = 0x9ca3af;
pub(super) const TEXT_DIM: u32 = 0x6b7280;
pub(super) const TEXT_ACCENT: u32 = 0x93c5fd;
pub(super) const TEXT_ON_ACCENT: u32 = 0xffffff;
pub(super) const TEXT_ERROR: u32 = 0xfca5a5;
pub(super) const BG_ERROR: u32 = 0x451a1a;

/// Standard chip-style button used for drive chips, "+ Tab", and toolbar toggles.
pub(super) fn chip_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(BG_CHIP))
        .hover(|s| s.bg(rgb(BG_ROW_HOVER)))
        .cursor_pointer()
        .text_xs()
        .text_color(rgb(TEXT_PRIMARY))
}

/// Toolbar navigation/action icon button with optional disabled styling.
pub(super) fn icon_button(id: impl Into<ElementId>, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(BG_CHIP))
        .when(enabled, |d| {
            d.hover(|s| s.bg(rgb(BG_ROW_HOVER))).cursor_pointer()
        })
        .text_sm()
        .text_color(rgb(if enabled { TEXT_PRIMARY } else { TEXT_DIM }))
}

/// Highlighted accent CTA button (e.g. "Return Home").
pub(super) fn accent_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(BG_ACCENT))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(TEXT_ON_ACCENT))
}

/// Subtle inline row action button (e.g. tab Pin/Unpin and Close).
pub(super) fn ghost_action_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .hover(|s| s.bg(rgb(BG_CHIP)))
        .cursor_pointer()
        .text_xs()
        .text_color(rgb(TEXT_DIM))
}

/// Compact filled inline pill button (e.g. tab Home and folder "+Tab").
pub(super) fn pill_action_button(id: impl Into<ElementId>, text_color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(rgb(BG_CHIP))
        .hover(|s| s.bg(rgb(BG_ACCENT)))
        .cursor_pointer()
        .text_xs()
        .text_color(rgb(text_color))
}
