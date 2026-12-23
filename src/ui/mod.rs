pub mod edit_modal;
pub mod harness_view;
pub mod import_modal;
pub mod keys_view;
pub mod main_window;
pub mod settings_view;
pub mod text_input;

use gpui::*;
use relaydock::types::{HarnessKind, InstallStatus};

// Notion-inspired light minimalist palette
pub const BG_MAIN: u32 = 0xFFFFFF;
pub const BG_SIDEBAR: u32 = 0xF7F7F5;
pub const BG_SUBTLE: u32 = 0xF7F7F5;
pub const BG_CARD: u32 = 0xFFFFFF;
pub const BG_HOVER: u32 = 0xEFEFED;
pub const BG_ACTIVE: u32 = 0xEAEAE6;
pub const BORDER: u32 = 0xECECE9;
pub const BORDER_STRONG: u32 = 0xDFDFDC;

pub const TEXT_PRIMARY: u32 = 0x37352F;
pub const TEXT_SECONDARY: u32 = 0x787774;
pub const TEXT_MUTED: u32 = 0x9B9A97;

pub const ACCENT: u32 = 0x2383E2;
pub const ACCENT_HOVER: u32 = 0x1B6EC2;
pub const ACCENT_SOFT: u32 = 0xEBF5FE;

pub const GREEN: u32 = 0x0F7B6C;
pub const GREEN_SOFT: u32 = 0xEDF7F1;

pub const AMBER: u32 = 0xD9730D;
pub const AMBER_SOFT: u32 = 0xFBF3DB;

pub const RED: u32 = 0xE03E3E;
pub const RED_SOFT: u32 = 0xFBE4E4;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .p_5()
        .gap_3()
        .rounded_lg()
        .bg(c(BG_CARD))
        .border_1()
        .border_color(c(BORDER))
}

pub fn badge(text: impl Into<SharedString>, fg: u32, bg: u32) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded_md()
        .bg(c(bg))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(fg))
        .child(text.into())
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
        .h(px(28.0))
        .px_3()
        .rounded(px(6.0))
        .bg(c(ACCENT))
        .text_xs()
        .text_color(c(0xFFFFFF))
        .font_weight(FontWeight::MEDIUM)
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
        .h(px(28.0))
        .px_3()
        .rounded(px(6.0))
        .bg(c(BG_MAIN))
        .border_1()
        .border_color(c(BORDER_STRONG))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(TEXT_PRIMARY))
        .cursor_pointer()
        .hover(|s| s.bg(c(BG_SUBTLE)))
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
        .h(px(26.0))
        .px_2()
        .rounded(px(5.0))
        .text_xs()
        .text_color(c(TEXT_SECONDARY))
        .cursor_pointer()
        .hover(|s| s.bg(c(BG_HOVER)).text_color(c(TEXT_PRIMARY)))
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
        .h(px(26.0))
        .px_2()
        .rounded(px(5.0))
        .text_xs()
        .text_color(c(RED))
        .cursor_pointer()
        .hover(|s| s.bg(c(RED_SOFT)))
        .child(label.into())
}

pub fn status_color(status: &InstallStatus) -> u32 {
    match status {
        InstallStatus::Installed { .. } => GREEN,
        InstallStatus::NotInstalled => 0xB4B3AF,
        InstallStatus::Installing { .. } => ACCENT,
        InstallStatus::Checking => 0xC4C3BF,
        InstallStatus::Error(_) => RED,
    }
}

pub fn status_soft_bg(status: &InstallStatus) -> u32 {
    match status {
        InstallStatus::Installed { .. } => GREEN_SOFT,
        InstallStatus::NotInstalled => BG_SUBTLE,
        InstallStatus::Installing { .. } => ACCENT_SOFT,
        InstallStatus::Checking => BG_SUBTLE,
        InstallStatus::Error(_) => RED_SOFT,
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
        .gap_2()
        .w_full()
        .px_4()
        .py_3()
        .rounded_md()
        .bg(c(BG_SUBTLE))
        .border_1()
        .border_color(c(BORDER))
        .text_xs()
        .text_color(c(TEXT_SECONDARY))
        .child(text.into())
}

pub fn section_label(text: impl Into<SharedString>) -> Div {
    div()
        .px_2()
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
