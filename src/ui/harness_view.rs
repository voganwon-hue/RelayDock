use crate::app::{home_dir, MainWindow};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{ApiProfile, HarnessId, InstallStatus};
use std::path::PathBuf;

impl MainWindow {
    pub fn render_harness_view(&self, id: HarnessId, cx: &mut Context<Self>) -> Div {
        let info = self.harness(id).clone();
        let status = info.status.clone();
        let supports_api = info.supports_api_config;

        let mut root = div().flex().flex_col().gap_6().w_full();

        // ---------------- Notion-style clean page header ----------------
        let status_fg = status_color(&status);
        let status_bg = status_soft_bg(&status);
        let badge_text = match &status {
            InstallStatus::Installed { version, .. } => match version {
                Some(v) => format!("已安装 · v{v}"),
                None => "已安装".to_string(),
            },
            InstallStatus::NotInstalled => "未安装".to_string(),
            InstallStatus::Installing { progress, .. } => {
                format!("安装中 {}%", (progress * 100.0).round())
            }
            InstallStatus::Checking => "检测中…".to_string(),
            InstallStatus::Error(_) => "安装异常".to_string(),
        };

        let mut header = div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .pb_5()
            .border_b_1()
            .border_color(c(BORDER));

        header = header.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .w_full()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(info.name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_2p5()
                                .py_0p5()
                                .rounded_full()
                                .bg(c(status_bg))
                                .child(status_dot(&status))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(match status {
                                            InstallStatus::NotInstalled
                                            | InstallStatus::Checking => TEXT_SECONDARY,
                                            _ => status_fg,
                                        }))
                                        .child(badge_text),
                                ),
                        ),
                )
                .child(badge(kind_label(info.kind), TEXT_SECONDARY, BG_SUBTLE)),
        );

        header = header.child(
            div()
                .text_sm()
                .text_color(c(TEXT_SECONDARY))
                .child(info.description.clone()),
        );

        match &status {
            InstallStatus::NotInstalled
                if cfg!(all(target_os = "macos", target_arch = "x86_64"))
                    && id == HarnessId::CodexDesktop =>
            {
                header = header.child(
                    callout(
                        "当前设备为 Intel Mac（x86_64），OpenAI 官方 Codex 桌面端仅支持 Apple Silicon（M 系列）芯片，建议使用左侧的 Codex CLI。",
                    )
                    .bg(c(AMBER_SOFT))
                    .border_color(c(0xF0DFB2))
                    .text_color(c(AMBER)),
                );
            }
            InstallStatus::Installed { path, .. } => {
                header = header.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .flex_wrap()
                                .child(
                                    primary_button(
                                        SharedString::from(format!("launch-{}", id.as_str())),
                                        format!("▶ 启动 {}", info.name),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.launch_current(id);
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            subtle_button(
                                                SharedString::from(format!(
                                                    "redetect-{}",
                                                    id.as_str()
                                                )),
                                                "重新检测",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.redetect_harness(id);
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            subtle_button(
                                                SharedString::from(format!(
                                                    "reinstall-{}",
                                                    id.as_str()
                                                )),
                                                "更新 / 重装",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.start_install(id);
                                                cx.notify();
                                            })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child(format!("路径：{}", path.display())),
                        ),
                );
            }
            InstallStatus::NotInstalled => {
                header = header.child(
                    div().flex().items_center().gap_3().pt_1().child(
                        primary_button(
                            SharedString::from(format!("install-{}", id.as_str())),
                            "↓ 一键下载安装（国内镜像优化）",
                        )
                        .on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.start_install(id);
                                cx.notify();
                            },
                        )),
                    ),
                );
            }
            InstallStatus::Checking => {
                header = header.child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("正在检测本地安装状态…"),
                );
            }
            InstallStatus::Installing { progress, stage } => {
                let pct = progress.clamp(0.0, 1.0);
                header = header.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w_full()
                        .pt_1()
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(ACCENT))
                                        .child(format!("正在安装：{stage}")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!("{}%", (pct * 100.0).round())),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(5.0))
                                .rounded_full()
                                .bg(c(BG_SUBTLE))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct))
                                        .rounded_full()
                                        .bg(c(ACCENT)),
                                ),
                        ),
                );
            }
            InstallStatus::Error(err) => {
                header = header.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(RED))
                                .child(format!("安装失败：{err}")),
                        )
                        .child(
                            div().flex().child(
                                primary_button(
                                    SharedString::from(format!("retry-install-{}", id.as_str())),
                                    "重试安装",
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.start_install(id);
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                );
            }
        }

        // Install logs
        if matches!(
            status,
            InstallStatus::Installing { .. } | InstallStatus::Error(_)
        ) && let Some(logs) = self.logs.get(&id)
            && !logs.is_empty()
        {
            let mut log_box = div()
                .id(format!("install-logs-{}", id.as_str()))
                .flex()
                .flex_col()
                .gap_1()
                .w_full()
                .h(px(140.0))
                .overflow_y_scroll()
                .p_3()
                .rounded_md()
                .bg(c(BG_SUBTLE))
                .border_1()
                .border_color(c(BORDER))
                .text_xs()
                .text_color(c(TEXT_SECONDARY));
            for line in logs
                .iter()
                .rev()
                .take(80)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                log_box = log_box.child(div().child(line.clone()));
            }
            header = header.child(log_box);
        }

        root = root.child(header);

        // ---------------- Launch configuration ----------------
        if supports_api {
            root = root.child(self.render_launch_config(id, cx));
            root = root.child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child("隔离模式 · 启动时仅注入环境变量，不修改 ~/.claude 或 ~/.codex"),
            );
        } else {
            root = root.child(callout(
                "Claude Desktop 主要使用官方账号登录，安装后点击上方启动将直接打开应用。",
            ));
        }

        root
    }

    fn render_launch_config(&self, id: HarnessId, cx: &mut Context<Self>) -> Div {
        let mut root = div().flex().flex_col().gap_5().w_full();

        // --- Working directory ---
        let working_dir = self.working_dir_for(id);
        let recent = self.settings.recent_dirs.clone();
        let mut dir_card = card().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child("工作目录"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(subtle_button(
                            SharedString::from(format!("dir-clipboard-{}", id.as_str())),
                            "从剪贴板设置",
                        ).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(text) =
                                    cx.read_from_clipboard().and_then(|item| item.text())
                                {
                                    let trimmed = text.trim().to_string();
                                    if !trimmed.is_empty() {
                                        this.set_working_dir(id, PathBuf::from(trimmed));
                                    } else {
                                        this.set_toast("剪贴板为空，无法设置工作目录", true);
                                    }
                                } else {
                                    this.set_toast("无法读取剪贴板", true);
                                }
                                cx.notify();
                            },
                        )))
                        .child(subtle_button(
                            SharedString::from(format!("dir-home-{}", id.as_str())),
                            "主目录",
                        ).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.set_working_dir(id, home_dir());
                                cx.notify();
                            },
                        ))),
                ),
        );

        dir_card = dir_card.child(
            div()
                .w_full()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(c(BG_SUBTLE))
                .border_1()
                .border_color(c(BORDER))
                .text_sm()
                .text_color(c(TEXT_PRIMARY))
                .child(working_dir.display().to_string()),
        );

        let other_recent: Vec<PathBuf> = recent
            .into_iter()
            .filter(|d| d != &working_dir)
            .take(5)
            .collect();
        if !other_recent.is_empty() {
            let mut chips = div()
                .flex()
                .items_center()
                .gap_1p5()
                .flex_wrap()
                .child(div().text_xs().text_color(c(TEXT_MUTED)).child("最近："));
            for dir in other_recent {
                let label = dir.display().to_string();
                let dir_for_click = dir.clone();
                chips = chips.child(
                    div()
                        .id(SharedString::from(format!("recent-dir-{}", label)))
                        .px_2()
                        .py_0p5()
                        .rounded(px(5.0))
                        .bg(c(BG_SUBTLE))
                        .border_1()
                        .border_color(c(BORDER))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_HOVER)))
                        .text_xs()
                        .text_color(c(TEXT_SECONDARY))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_working_dir(id, dir_for_click.clone());
                            cx.notify();
                        })),
                );
            }
            dir_card = dir_card.child(chips);
        }

        root = root.child(dir_card);

        // --- Unified API & Key selection card ---
        let applicable: Vec<ApiProfile> =
            self.applicable_profiles(id).into_iter().cloned().collect();
        let selected_profile = self.selected_binding_profile(id).cloned();
        let selected_profile_id = selected_profile.as_ref().map(|p| p.id.clone());

        let mut api_card = card().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child("API 配置"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child(format!("{} 个可用", applicable.len())),
                ),
        );

        if applicable.is_empty() {
            api_card = api_card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_SECONDARY))
                            .child("尚未配置 API，添加后即可在启动时自动注入环境变量。"),
                    )
                    .child(
                        secondary_button(
                            SharedString::from(format!("goto-keys-{}", id.as_str())),
                            "前往 API & Key 管理 →",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.page = crate::app::Page::Keys;
                            cx.notify();
                        })),
                    ),
            );
        } else {
            let mut list = div()
                .flex()
                .flex_col()
                .w_full()
                .rounded_md()
                .border_1()
                .border_color(c(BORDER))
                .overflow_hidden();

            let total = applicable.len();
            for (idx, profile) in applicable.iter().enumerate() {
                let is_selected = selected_profile_id.as_deref() == Some(profile.id.as_str());
                let pid = profile.id.clone();
                let target = profile
                    .harness
                    .map(|h| h.display_name().to_string())
                    .unwrap_or_else(|| "通用".to_string());
                let key_text = profile
                    .active_key()
                    .map(|k| k.masked())
                    .unwrap_or_else(|| "未设置 Key".to_string());
                let meta = format!("{} · {}", profile.base_url, key_text);

                let mut row = div()
                    .id(SharedString::from(format!("channel-{}", profile.id)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .w_full()
                    .px_3p5()
                    .py_2p5()
                    .bg(if is_selected {
                        c(0xFBFBFA)
                    } else {
                        c(BG_MAIN)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_SUBTLE)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(7.0))
                                    .rounded_full()
                                    .bg(c(if is_selected { GREEN } else { 0xD3D2CE }))
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(if is_selected {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_color(c(TEXT_PRIMARY))
                                                    .child(profile.name.clone()),
                                            )
                                            .child(badge(target, TEXT_SECONDARY, BG_SUBTLE)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(TEXT_MUTED))
                                            .child(meta),
                                    ),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_harness_profile(id, pid.clone());
                        cx.notify();
                    }));

                if is_selected {
                    row = row.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(GREEN))
                            .child("使用中"),
                    );
                }

                if idx + 1 < total {
                    row = row.border_b_1().border_color(c(BORDER));
                }
                list = list.child(row);
            }
            api_card = api_card.child(list);
        }
        root = root.child(api_card);

        root
    }
}
