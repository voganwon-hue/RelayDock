use crate::app::MainWindow;
use crate::ui::text_input::TextInput;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::HarnessId;

impl MainWindow {
    pub fn render_edit_modal(&self, cx: &mut Context<Self>) -> Div {
        let Some(modal) = self.edit_modal.as_ref() else {
            return div();
        };

        let is_create = modal.profile_id.is_none();
        let selected_harness = modal.harness;
        let name_input = modal.name_input.clone();
        let url_input = modal.url_input.clone();
        let model_input = modal.model_input.clone();
        let key_input = modal.key_input.clone();
        let fetched_models = modal.fetched_models.clone();
        let fetching_models = modal.fetching_models;
        let dropdown_open = modal.model_dropdown_open;
        let current_model = model_input.read(cx).text();
        let error = modal.error.clone();

        let mut panel = div()
            .flex()
            .flex_col()
            .gap_4()
            .w(px(550.0))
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
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(if is_create {
                                "添加渠道配置"
                            } else {
                                "编辑渠道配置"
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_MUTED))
                            .child("支持鼠标点击定位、拖拽选中、双击全选及 Cmd/Ctrl+A/C/X/V"),
                    ),
            );

        if let Some(err) = error {
            panel = panel.child(
                div()
                    .w_full()
                    .px_3p5()
                    .py_2p5()
                    .rounded(px(10.0))
                    .bg(c(RED_SOFT))
                    .border_1()
                    .border_color(c(RED_BORDER))
                    .text_xs()
                    .text_color(c(RED))
                    .child(err),
            );
        }

        // Model combobox: input + direct dropdown toggle + "获取模型列表"
        let model_input_for_clear = model_input.clone();
        let model_actions = div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(
                accent_pill_button(
                    "edit-model-fetch",
                    if fetching_models {
                        "获取中…"
                    } else {
                        "获取模型列表"
                    },
                )
                .h(px(24.0))
                .px_2p5()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fetch_edit_models(cx);
                    cx.notify();
                })),
            )
            .child(
                subtle_button("edit-model-clear", "清空")
                    .h(px(24.0))
                    .px_2p5()
                    .on_click(cx.listener(move |_this, _, window, cx| {
                        model_input_for_clear.update(cx, |inp, cx| {
                            inp.set_text("", window, cx);
                            inp.focus(window, cx);
                        });
                    })),
            );

        let model_box_row = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .child(
                div()
                    .id("edit-model-input-wrap")
                    .flex_1()
                    .min_w_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.open_model_dropdown_if_ready();
                            cx.notify();
                        }),
                    )
                    .child(model_input),
            )
            .child(
                div()
                    .id("edit-model-chevron")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(36.0))
                    .h(px(36.0))
                    .flex_shrink_0()
                    .rounded(px(10.0))
                    .bg(c(BG_INSET))
                    .border_1()
                    .border_color(c(BORDER))
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(c(BG_HOVER))
                            .border_color(c(BORDER_STRONG))
                            .text_color(c(TEXT_PRIMARY))
                    })
                    .child(if fetching_models {
                        "…"
                    } else if dropdown_open {
                        "▴"
                    } else {
                        "▾"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_model_dropdown(cx);
                        cx.notify();
                    })),
            );

        let mut model_section = div()
            .flex()
            .flex_col()
            .gap_1p5()
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(TEXT_SECONDARY))
                            .child("默认模型（可选）"),
                    )
                    .child(model_actions),
            )
            .child(model_box_row);

        if dropdown_open && !fetched_models.is_empty() {
            let query = current_model.trim().to_lowercase();
            let filtered: Vec<&String> = if query.is_empty() {
                fetched_models.iter().collect()
            } else {
                let matched: Vec<&String> = fetched_models
                    .iter()
                    .filter(|m| m.to_lowercase().contains(&query))
                    .collect();
                if matched.len() == 1 && matched[0].to_lowercase() == query {
                    fetched_models.iter().collect()
                } else {
                    matched
                }
            };

            let mut dropdown = div()
                .id("edit-model-dropdown")
                .flex()
                .flex_col()
                .w_full()
                .max_h(px(180.0))
                .overflow_y_scroll()
                .p_1p5()
                .rounded(px(12.0))
                .bg(c(BG_INSET))
                .border_1()
                .border_color(c(BORDER_STRONG))
                .shadow_md();

            if filtered.is_empty() {
                dropdown = dropdown.child(
                    div()
                        .px_2p5()
                        .py_2()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("没有匹配的模型"),
                );
            } else {
                for model_id in filtered {
                    let is_active = current_model.trim() == model_id.as_str();
                    let m_clone = model_id.clone();
                    dropdown = dropdown.child(
                        div()
                            .id(SharedString::from(format!("model-opt-{model_id}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .px_3()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(if is_active {
                                c(ACCENT_SOFT)
                            } else {
                                rgba(0x00000000)
                            })
                            .cursor_pointer()
                            .hover(|s| {
                                s.bg(if is_active {
                                    c(ACCENT_SOFT_HOVER)
                                } else {
                                    c(BG_HOVER)
                                })
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(if is_active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_active {
                                        c(ACCENT)
                                    } else {
                                        c(TEXT_PRIMARY)
                                    })
                                    .child(model_id.clone()),
                            )
                            .child(if is_active {
                                div().text_xs().text_color(c(ACCENT)).child("✓")
                            } else {
                                div()
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_edit_model(m_clone.clone(), window, cx);
                                cx.notify();
                            })),
                    );
                }
            }
            model_section = model_section.child(dropdown);
        }

        // Harness target selector (connected segmented pills)
        let harness_choices: [(Option<HarnessId>, &str); 4] = [
            (None, "通用"),
            (Some(HarnessId::ClaudeCode), "Claude Code"),
            (Some(HarnessId::CodexCli), "Codex CLI"),
            (Some(HarnessId::CodexDesktop), "Codex App"),
        ];
        let mut harness_pills = div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_full()
            .bg(c(BG_INSET))
            .border_1()
            .border_color(c(BORDER))
            .flex_wrap();
        for (idx, (choice, label)) in harness_choices.into_iter().enumerate() {
            let active = selected_harness == choice;
            harness_pills = harness_pills.child(
                div()
                    .id(("edit-harness-opt", idx))
                    .px_3()
                    .py_1()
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
                        this.set_edit_harness(choice);
                        cx.notify();
                    })),
            );
        }
        let harness_section = div()
            .flex()
            .flex_col()
            .gap_1p5()
            .w_full()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_SECONDARY))
                    .child("适用工具"),
            )
            .child(harness_pills);

        panel = panel
            .child(render_input_row("edit-name", "名称", name_input, cx))
            .child(harness_section)
            .child(render_input_row("edit-url", "接口地址", url_input, cx))
            .child(model_section)
            .child(render_input_row("edit-key", "API Key", key_input, cx));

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
                    secondary_button("edit-cancel", "取消").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.close_edit_modal();
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button("edit-save", if is_create { "添加配置" } else { "保存修改" })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_edit_modal(cx);
                            cx.notify();
                        })),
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

fn render_input_row(
    id: &'static str,
    label: &'static str,
    input: Entity<TextInput>,
    cx: &mut Context<MainWindow>,
) -> Div {
    let input_for_clear = input.clone();
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_SECONDARY))
                        .child(label),
                )
                .child(
                    subtle_button(SharedString::from(format!("{id}-clear")), "清空")
                        .h(px(22.0))
                        .px_2p5()
                        .on_click(cx.listener(move |_this, _, window, cx| {
                            input_for_clear.update(cx, |inp, cx| {
                                inp.set_text("", window, cx);
                                inp.focus(window, cx);
                            });
                        })),
                ),
        )
        .child(input)
}
