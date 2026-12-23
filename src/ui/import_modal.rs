use crate::app::MainWindow;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{ImportMergeMode, ImportPayload};

impl MainWindow {
    pub fn render_import_modal(&self, cx: &mut Context<Self>) -> Div {
        let Some(modal) = self.import_modal.as_ref() else {
            return div();
        };
        let payload: ImportPayload = modal.payload.clone();
        let merge_mode = modal.merge_mode;
        let error = modal.error.clone();

        let source = payload
            .source
            .clone()
            .unwrap_or_else(|| "AIRelay.site".to_string());

        let mut panel = div()
            .flex()
            .flex_col()
            .gap_4()
            .w(px(640.0))
            .p_6()
            .rounded(px(18.0))
            .bg(c(BG_CARD))
            .border_1()
            .border_color(c(BORDER_STRONG))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child("确认导入网页配置"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(badge(format!("来源：{source}"), ACCENT, ACCENT_SOFT))
                            .child(badge(
                                format!("{} 个渠道配置", payload.profiles.len()),
                                TEXT_SECONDARY,
                                BG_SUBTLE,
                            )),
                    ),
            );

        if let Some(err) = &error {
            panel = panel.child(
                div()
                    .w_full()
                    .px_3p5()
                    .py_2p5()
                    .rounded(px(10.0))
                    .bg(c(RED_SOFT))
                    .border_1()
                    .border_color(c(RED_BORDER))
                    .text_sm()
                    .text_color(c(RED))
                    .child(err.clone()),
            );
        }

        // Preview list
        let mut list = div()
            .id("import-preview-scroll")
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .h(px(300.0))
            .overflow_y_scroll()
            .pr_1();

        if payload.profiles.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(c(TEXT_SECONDARY))
                    .child("该链接中没有可导入的配置。"),
            );
        }

        for draft in &payload.profiles {
            let target = draft
                .harness
                .map(|h| h.display_name().to_string())
                .unwrap_or_else(|| "通用".to_string());
            let mut item = inset_box()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(draft.name.clone()),
                        )
                        .child(badge(target, ACCENT, ACCENT_SOFT)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_SECONDARY))
                        .child(format!("Base URL：{}", draft.base_url)),
                );

            if let Some(model) = &draft.default_model {
                item = item.child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child(format!("默认模型：{model}")),
                );
            }

            if draft.keys.is_empty() {
                item = item.child(
                    div()
                        .text_xs()
                        .text_color(c(AMBER))
                        .child("该配置不包含 Key"),
                );
            } else {
                let mut keys_box = div().flex().flex_col().gap_1p5();
                for key in &draft.keys {
                    keys_box = keys_box.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_3()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(c(BG_CARD))
                            .border_1()
                            .border_color(c(BORDER))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(key.label.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(mask_key(&key.api_key)),
                            ),
                    );
                }
                item = item.child(keys_box);
            }
            list = list.child(item);
        }
        panel = panel.child(list);

        // Merge mode selector (connected segmented pills)
        let modes = [
            (ImportMergeMode::MergeKeys, "合并 Key（推荐）"),
            (ImportMergeMode::CreateNew, "新建副本"),
            (ImportMergeMode::Overwrite, "覆盖同名"),
        ];
        let mut mode_row = div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .child(section_label("冲突处理方式"));
        let mut mode_buttons = div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_full()
            .bg(c(BG_INSET))
            .border_1()
            .border_color(c(BORDER))
            .flex_wrap();
        for (idx, (mode, label)) in modes.into_iter().enumerate() {
            let active = merge_mode == mode;
            let btn = div()
                .id(("merge-mode", idx))
                .px_3()
                .py_1p5()
                .rounded_full()
                .bg(if active {
                    c(ACCENT_SOFT)
                } else {
                    rgba(0x00000000)
                })
                .border_1()
                .border_color(if active {
                    c(ACCENT_BORDER)
                } else {
                    rgba(0x00000000)
                })
                .text_xs()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    c(ACCENT)
                } else {
                    c(TEXT_SECONDARY)
                })
                .cursor_pointer()
                .hover(|s| {
                    if active {
                        s.bg(c(ACCENT_SOFT_HOVER))
                    } else {
                        s.bg(c(BG_HOVER)).text_color(c(TEXT_PRIMARY))
                    }
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_merge_mode(mode);
                    cx.notify();
                }));
            mode_buttons = mode_buttons.child(btn);
        }
        mode_row = mode_row.child(mode_buttons);
        panel = panel.child(mode_row);

        // Action buttons
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .w_full()
                .pt_3()
                .border_t_1()
                .border_color(c(BORDER))
                .child(
                    secondary_button("import-cancel", "取消").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.close_import_modal();
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button("import-confirm", "确认导入").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.confirm_import();
                            cx.notify();
                        },
                    )),
                ),
        );

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x06080BB8))
            .child(panel)
    }
}

pub fn mask_key(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = chars.iter().take(6).collect();
    let suffix: String = chars.iter().rev().take(4).rev().collect();
    format!("{prefix}••••{suffix}")
}
