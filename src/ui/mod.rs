pub mod edit_modal;
pub mod harness_view;
pub mod import_modal;
pub mod keys_view;
pub mod main_window;
pub mod settings_view;
pub mod text_input;

use gpui::*;
use relaydock::types::{HarnessKind, InstallStatus};

// Obsidian matte dark palette inspired by modern macOS network utilities
pub const BG_SHELL: u32 = 0x101215;
pub const BG_SIDEBAR: u32 = 0x121418;
pub const BG_MAIN: u32 = 0x16191D;
pub const BG_CARD: u32 = 0x1C1F25;
pub const BG_CARD_ALT: u32 = 0x191C21;
pub const BG_INSET: u32 = 0x13161A;
pub const BG_SUBTLE: u32 = 0x20242B;
pub const BG_HOVER: u32 = 0x262B33;
pub const BG_ACTIVE: u32 = 0x2A303A;

pub const BORDER: u32 = 0x252A33;
pub const BORDER_STRONG: u32 = 0x333946;
pub const BORDER_SUBTLE: u32 = 0x1E2229;

pub const TEXT_PRIMARY: u32 = 0xF1F4F8;
pub const TEXT_SECONDARY: u32 = 0x9BA3B2;
pub const TEXT_MUTED: u32 = 0x677080;

pub const ACCENT: u32 = 0x58A6FF;
pub const ACCENT_SOLID: u32 = 0x2B7DE9;
pub const ACCENT_HOVER: u32 = 0x3B8BF5;
pub const ACCENT_SOFT: u32 = 0x1B2D42;
pub const ACCENT_SOFT_HOVER: u32 = 0x223953;
pub const ACCENT_BORDER: u32 = 0x2F5278;

pub const CYAN: u32 = 0x4FD1C5;

pub const GREEN: u32 = 0x3FD087;
pub const GREEN_SOFT: u32 = 0x162C22;
pub const GREEN_BORDER: u32 = 0x234A38;

pub const AMBER: u32 = 0xE59A4B;
pub const AMBER_SOFT: u32 = 0x2C2116;
pub const AMBER_BORDER: u32 = 0x4C3721;

pub const RED: u32 = 0xF26D6D;
pub const RED_SOFT: u32 = 0x2E1A1C;
pub const RED_BORDER: u32 = 0x532A2E;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .p_5()
        .gap_3p5()
        .rounded(px(16.0))
        .bg(c(BG_CARD))
        .border_1()
        .border_color(c(BORDER))
}

pub fn inset_box() -> Div {
    div()
        .w_full()
        .rounded(px(12.0))
        .bg(c(BG_INSET))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
}

pub fn badge(text: impl Into<SharedString>, fg: u32, bg: u32) -> Div {
    div()
        .px_2p5()
        .py_0p5()
        .rounded_full()
        .bg(c(bg))
        .border_1()
        .border_color(c(BORDER))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(fg))
        .child(text.into())
}

pub fn accent_pill_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(30.0))
        .px_3p5()
        .rounded_full()
        .bg(c(ACCENT_SOFT))
        .border_1()
        .border_color(c(ACCENT_BORDER))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(ACCENT))
        .cursor_pointer()
        .hover(|s| s.bg(c(ACCENT_SOFT_HOVER)).border_color(c(ACCENT)))
        .child(label.into())
}

pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(32.0))
        .px_4()
        .rounded_full()
        .bg(c(ACCENT_SOLID))
        .border_1()
        .border_color(c(ACCENT))
        .text_xs()
        .text_color(c(0xFFFFFF))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.bg(c(ACCENT_HOVER)))
        .child(label.into())
}

pub fn secondary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(30.0))
        .px_3p5()
        .rounded_full()
        .bg(c(BG_SUBTLE))
        .border_1()
        .border_color(c(BORDER_STRONG))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_PRIMARY))
        .cursor_pointer()
        .hover(|s| s.bg(c(BG_HOVER)).border_color(c(0x454D5E)))
        .child(label.into())
}

pub fn subtle_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(28.0))
        .px_3()
        .rounded_full()
        .bg(c(BG_SUBTLE))
        .border_1()
        .border_color(c(BORDER))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_SECONDARY))
        .cursor_pointer()
        .hover(|s| {
            s.bg(c(BG_HOVER))
                .border_color(c(BORDER_STRONG))
                .text_color(c(TEXT_PRIMARY))
        })
        .child(label.into())
}

pub fn danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .h(px(28.0))
        .px_3()
        .rounded_full()
        .bg(rgba(0x00000000))
        .border_1()
        .border_color(rgba(0x00000000))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(RED))
        .cursor_pointer()
        .hover(|s| s.bg(c(RED_SOFT)).border_color(c(RED_BORDER)))
        .child(label.into())
}

pub fn status_color(status: &InstallStatus) -> u32 {
    match status {
        InstallStatus::Installed { .. } => GREEN,
        InstallStatus::NotInstalled => TEXT_MUTED,
        InstallStatus::Installing { .. } => ACCENT,
        InstallStatus::Checking | InstallStatus::AwaitingWizard => AMBER,
        InstallStatus::Error(_) => RED,
    }
}

pub fn status_soft_bg(status: &InstallStatus) -> u32 {
    match status {
        InstallStatus::Installed { .. } => GREEN_SOFT,
        InstallStatus::NotInstalled => BG_SUBTLE,
        InstallStatus::Installing { .. } => ACCENT_SOFT,
        InstallStatus::Checking | InstallStatus::AwaitingWizard => AMBER_SOFT,
        InstallStatus::Error(_) => RED_SOFT,
    }
}

pub fn status_border_color(status: &InstallStatus) -> u32 {
    match status {
        InstallStatus::Installed { .. } => GREEN_BORDER,
        InstallStatus::NotInstalled => BORDER,
        InstallStatus::Installing { .. } => ACCENT_BORDER,
        InstallStatus::Checking | InstallStatus::AwaitingWizard => AMBER_BORDER,
        InstallStatus::Error(_) => RED_BORDER,
    }
}

pub fn status_dot(status: &InstallStatus) -> Div {
    div()
        .size(px(7.0))
        .rounded_full()
        .bg(c(status_color(status)))
        .flex_shrink_0()
}

pub fn callout(text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2p5()
        .w_full()
        .px_4()
        .py_3()
        .rounded(px(12.0))
        .bg(c(BG_CARD_ALT))
        .border_1()
        .border_color(c(BORDER))
        .text_xs()
        .text_color(c(TEXT_SECONDARY))
        .child(text.into())
}

pub fn section_label(text: impl Into<SharedString>) -> Div {
    div()
        .px_2p5()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_MUTED))
        .child(text.into())
}

pub fn kind_label(kind: HarnessKind) -> &'static str {
    match kind {
        HarnessKind::Cli => "CLI 工具",
        HarnessKind::Desktop => "桌面应用",
    }
}
