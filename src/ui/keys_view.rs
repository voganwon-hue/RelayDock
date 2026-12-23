use crate::app::MainWindow;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::ApiProfile;

impl MainWindow {
    pub fn render_keys_view(&self, cx: &mut Context<Self>) -> Div {
        let mut root = div().flex().flex_col().gap_6().w_full();
        let reveal = self.reveal_keys;

        // ---------------- Clean single-row page header ----------------
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .w_full()
            .pb_4()
            .border_b_1()
            .border_color(c(BORDER))
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_PRIMARY))
                    .child("API & Key 管理"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        subtle_button(
                            "keys-toggle-reveal",
                            if reveal { "隐藏明文" } else { "显示明文" },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_reveal_keys();
                            cx.notify();
                        })),
                    )
                    .child(
                        secondary_button("keys-import-clipboard", "从剪贴板导入").on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(text) =
                                    cx.read_from_clipboard().and_then(|item| item.text())
                                {
                                    this.open_import_from_raw(&text);
                                } else {
                                    this.set_toast("剪贴板为空，请先复制导入链接或 JSON", true);
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        primary_button("keys-add-new", "+ 添加配置").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.open_add_modal(window, cx);
                                cx.notify();
                            },
                        )),
                    ),
            );
        root = root.child(header);

        let profiles: Vec<ApiProfile> = self.profiles.profiles.clone();

        if profiles.is_empty() {
            return root.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_1p5()
                    .w_full()
                    .py_12()
                    .rounded_lg()
                    .bg(c(BG_SUBTLE))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(TEXT_PRIMARY))
                            .child("尚未添加任何渠道"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child("从 AIRelay.site 网页一键导入，或点击右上角「从剪贴板导入」"),
                    ),
            );
        }

        // ---------------- Borderless Notion-style flat list ----------------
        let mut list = div().flex().flex_col().w_full();

        for profile in &profiles {
            let pid_edit = profile.id.clone();
            let pid_clone = profile.id.clone();
            let pid_del = profile.id.clone();

            let target = profile
                .harness
                .map(|h| h.display_name().to_string())
                .unwrap_or_else(|| "通用".to_string());
            let source = profile
                .source
                .clone()
                .unwrap_or_else(|| "本地".to_string());

            let key_display = match profile.active_key() {
                Some(k) => {
                    if reveal {
                        k.api_key.clone()
                    } else {
                        k.masked()
                    }
                }
                None => "未设置 Key".to_string(),
            };

            let mut meta_parts = vec![profile.base_url.clone()];
            if let Some(model) = &profile.default_model {
                meta_parts.push(model.clone());
            }
            meta_parts.push(key_display);
            let meta_line = meta_parts.join("  ·  ");

            list = list.child(
                div()
                    .id(SharedString::from(format!("profile-row-{}", profile.id)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .w_full()
                    .px_3()
                    .py_3p5()
                    .rounded_md()
                    .border_b_1()
                    .border_color(c(BORDER))
                    .hover(|s| s.bg(c(BG_SUBTLE)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(profile.name.clone()),
                                    )
                                    .child(badge(target, TEXT_SECONDARY, BG_SUBTLE))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(TEXT_MUTED))
                                            .child(source),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(meta_line),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .child(
                                subtle_button(
                                    SharedString::from(format!("profile-edit-{}", profile.id)),
                                    "编辑",
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_edit_modal(&pid_edit, window, cx);
                                    cx.notify();
                                })),
                            )
                            .child(
                                subtle_button(
                                    SharedString::from(format!("profile-clone-{}", profile.id)),
                                    "克隆",
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.clone_profile(&pid_clone);
                                    cx.notify();
                                })),
                            )
                            .child(
                                danger_button(
                                    SharedString::from(format!("profile-delete-{}", profile.id)),
                                    "删除",
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.delete_profile_by_id(&pid_del);
                                    cx.notify();
                                })),
                            ),
                    ),
            );
        }

        root.child(list)
    }
}
