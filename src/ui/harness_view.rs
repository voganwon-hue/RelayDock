use crate::app::{home_dir, MainWindow};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{ApiProfile, HarnessId, HarnessKind, InstallStatus};
use std::path::PathBuf;

impl MainWindow {
    pub fn render_harness_view(&self, id: HarnessId, cx: &mut Context<Self>) -> Div {
        let info = self.harness(id).clone();
        let status = info.status.clone();
        let supports_api = info.supports_api_config;

        let mut root = div().flex().flex_col().gap_5().w_full();

        // ---------------- Hero Overview Card ----------------
        let status_fg = status_color(&status);
        let status_bg = status_soft_bg(&status);
        let status_bd = status_border_color(&status);
        let badge_text = match &status {
            InstallStatus::Installed { version, .. } => match version {
                Some(v) => format!("已安装 · v{v}"),
                None => "已安装".to_string(),
            },
            InstallStatus::NotInstalled => "未安装".to_string(),
            InstallStatus::Installing { progress, .. } => {
                format!("安装中 {}%", (progress * 100.0).round())
            }
            InstallStatus::AwaitingWizard => "等待安装".to_string(),
            InstallStatus::Checking => "检测中…".to_string(),
            InstallStatus::Error(_) => "安装异常".to_string(),
        };

        let selected_profile = if supports_api {
            self.selected_binding_profile(id).cloned()
        } else {
            None
        };

        let status_metric = match &status {
            InstallStatus::Installed { version, .. } => version
                .as_ref()
                .map(|v| format!("v{v}"))
                .unwrap_or_else(|| "已就绪".to_string()),
            InstallStatus::NotInstalled => "未安装".to_string(),
            InstallStatus::Installing { progress, .. } => {
                format!("{}%", (progress * 100.0).round())
            }
            InstallStatus::AwaitingWizard => "等待安装".to_string(),
            InstallStatus::Checking => "检测中".to_string(),
            InstallStatus::Error(_) => "异常".to_string(),
        };

        let channel_metric = if !supports_api {
            "官方账号".to_string()
        } else {
            selected_profile
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "未选择".to_string())
        };

        let runtime_metric = match info.kind {
            HarnessKind::Cli => self.settings.preferred_terminal.display_name().to_string(),
            HarnessKind::Desktop => "桌面应用".to_string(),
        };

        let mut hero = div()
            .flex()
            .flex_col()
            .gap_5()
            .w_full()
            .p_6()
            .rounded(px(18.0))
            .bg(c(BG_CARD))
            .border_1()
            .border_color(c(BORDER));

        // Title & status row
        hero = hero.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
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
                                        .border_1()
                                        .border_color(c(status_bd))
                                        .child(status_dot(&status))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(match status {
                                                    InstallStatus::NotInstalled => TEXT_SECONDARY,
                                                    _ => status_fg,
                                                }))
                                                .child(badge_text),
                                        ),
                                ),
                        )
                        .child(badge(kind_label(info.kind), TEXT_SECONDARY, BG_SUBTLE)),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(c(TEXT_SECONDARY))
                        .child(info.description.clone()),
                ),
        );

        // Telemetry summary strip (inspired by reference metric readouts)
        hero = hero.child(
            div()
                .flex()
                .items_stretch()
                .gap_3()
                .w_full()
                .child(metric_tile(
                    "状态 · STATUS",
                    status_metric,
                    status_color(&status),
                ))
                .child(metric_tile(
                    "渠道 · CHANNEL",
                    channel_metric,
                    if selected_profile.is_some() || !supports_api {
                        ACCENT
                    } else {
                        TEXT_MUTED
                    },
                ))
                .child(metric_tile("运行环境 · RUNTIME", runtime_metric, CYAN)),
        );

        // Primary action area
        match &status {
            InstallStatus::NotInstalled
                if cfg!(all(target_os = "macos", target_arch = "x86_64"))
                    && id == HarnessId::CodexDesktop =>
            {
                hero = hero.child(
                    callout(
                        "当前设备为 Intel Mac（x86_64），OpenAI 官方 Codex 桌面端仅支持 Apple Silicon（M 系列）芯片，建议使用左侧的 Codex CLI。",
                    )
                    .bg(c(AMBER_SOFT))
                    .border_color(c(AMBER_BORDER))
                    .text_color(c(AMBER)),
                );
            }
            InstallStatus::Installed { path, .. } => {
                hero = hero.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2p5()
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
                                        if self.launching_desktop == Some(id) {
                                            format!("正在启动 {}…", info.name)
                                        } else {
                                            format!("▶  启动 {}", info.name)
                                        },
                                    )
                                    .h(px(36.0))
                                    .px_5()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.launch_current(id, window, cx);
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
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
                                .child(format!("安装路径：{}", path.display())),
                        ),
                );
            }
            InstallStatus::NotInstalled => {
                hero = hero.child(
                    div().flex().items_center().gap_3().pt_1().child(
                        primary_button(
                            SharedString::from(format!("install-{}", id.as_str())),
                            "↓  一键下载安装（国内镜像优化）",
                        )
                        .h(px(36.0))
                        .px_5()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.start_install(id);
                            cx.notify();
                        })),
                    ),
                );
            }
            InstallStatus::AwaitingWizard => {
                hero = hero.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_xs()
                        .text_color(c(AMBER))
                        .child("请在系统向导中完成安装，然后重新检测。")
                        .child(
                            primary_button(
                                SharedString::from(format!("redetect-{}", id.as_str())),
                                "重新检测",
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.redetect_harness(id);
                                cx.notify();
                            })),
                        ),
                );
            }
            InstallStatus::Checking => {
                hero = hero.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .text_color(c(TEXT_SECONDARY))
                        .child(div().size(px(7.0)).rounded_full().bg(c(AMBER)))
                        .child("正在检测本地安装状态…"),
                );
            }
            InstallStatus::Installing { progress, stage } => {
                let pct = progress.clamp(0.0, 1.0);
                hero = hero.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w_full()
                        .p_3p5()
                        .rounded(px(12.0))
                        .bg(c(BG_INSET))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(ACCENT))
                                        .child(format!("正在安装：{stage}")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(format!("{}%", (pct * 100.0).round())),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(c(BG_SUBTLE))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct))
                                        .rounded_full()
                                        .bg(c(CYAN)),
                                ),
                        ),
                );
            }
            InstallStatus::Error(err) => {
                hero = hero.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2p5()
                        .p_3p5()
                        .rounded(px(12.0))
                        .bg(c(RED_SOFT))
                        .border_1()
                        .border_color(c(RED_BORDER))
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
            InstallStatus::Installing { .. } | InstallStatus::AwaitingWizard | InstallStatus::Error(_)
        ) && let Some(logs) = self.logs.get(&id)
            && !logs.is_empty()
        {
            let mut log_box = div()
                .id(format!("install-logs-{}", id.as_str()))
                .flex()
                .flex_col()
                .gap_1()
                .w_full()
                .h(px(148.0))
                .overflow_y_scroll()
                .p_3p5()
                .rounded(px(12.0))
                .bg(c(BG_INSET))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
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
            hero = hero.child(log_box);
        }

        root = root.child(hero);

        // ---------------- Launch configuration Bento cards ----------------
        if supports_api {
            root = root.child(self.render_launch_config(id, cx));
        } else {
            root = root.child(callout(
                "Claude Desktop 主要使用官方账号登录，安装后点击上方启动按钮将直接打开应用。",
            ));
        }

        root
    }

    fn render_launch_config(&self, id: HarnessId, cx: &mut Context<Self>) -> Div {
        let mut root = div().flex().flex_col().gap_4().w_full();

        // --- Unified API & Key selection card (inspired by reference node selector) ---
        let applicable: Vec<ApiProfile> =
            self.applicable_profiles(id).into_iter().cloned().collect();
        let selected_profile = self.selected_binding_profile(id).cloned();
        let selected_profile_id = selected_profile.as_ref().map(|p| p.id.clone());

        let mut api_card = card().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child("渠道选择"),
                        )
                        .child(badge(
                            format!("{} 个可用", applicable.len()),
                            if applicable.is_empty() {
                                TEXT_MUTED
                            } else {
                                GREEN
                            },
                            if applicable.is_empty() {
                                BG_SUBTLE
                            } else {
                                GREEN_SOFT
                            },
                        )),
                )
                .child(
                    accent_pill_button(
                        SharedString::from(format!("goto-keys-header-{}", id.as_str())),
                        "管理渠道 ›",
                    )
                    .h(px(26.0))
                    .px_3()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.page = crate::app::Page::Keys;
                        cx.notify();
                    })),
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
                    .p_4()
                    .rounded(px(12.0))
                    .bg(c(BG_INSET))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_SECONDARY))
                            .child("尚未配置 API 渠道，添加后即可在启动时自动注入环境变量。"),
                    )
                    .child(
                        accent_pill_button(
                            SharedString::from(format!("goto-keys-{}", id.as_str())),
                            "+ 添加配置",
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_add_modal(window, cx);
                            cx.notify();
                        })),
                    ),
            );
        } else {
            let mut list = inset_box().flex().flex_col().overflow_hidden();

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
                let meta = format!("{}  ·  {}", profile.base_url, key_text);

                let mut row = div()
                    .id(SharedString::from(format!("channel-{}", profile.id)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .w_full()
                    .px_4()
                    .py_3()
                    .bg(if is_selected {
                        c(BG_ACTIVE)
                    } else {
                        rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(if is_selected {
                            c(BG_ACTIVE)
                        } else {
                            c(BG_HOVER)
                        })
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(7.5))
                                    .rounded_full()
                                    .bg(c(if is_selected { GREEN } else { BORDER_STRONG }))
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
                                                        FontWeight::MEDIUM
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
                            .px_2p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(c(GREEN_SOFT))
                            .border_1()
                            .border_color(c(GREEN_BORDER))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(GREEN))
                            .child("使用中"),
                    );
                }

                if idx + 1 < total {
                    row = row.border_b_1().border_color(c(BORDER_SUBTLE));
                }
                list = list.child(row);
            }
            api_card = api_card.child(list);
        }
        root = root.child(api_card);

        // --- Working directory card ---
        let working_dir = self.working_dir_for(id);
        let recent = self.settings.recent_dirs.clone();
        let mut dir_card = card().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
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
                        .child(
                            subtle_button(
                                SharedString::from(format!("dir-clipboard-{}", id.as_str())),
                                "从剪贴板设置",
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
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
                            })),
                        )
                        .child(
                            subtle_button(
                                SharedString::from(format!("dir-home-{}", id.as_str())),
                                "主目录",
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_working_dir(id, home_dir());
                                cx.notify();
                            })),
                        ),
                ),
        );

        dir_card = dir_card.child(
            inset_box()
                .px_3p5()
                .py_2p5()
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
                        .px_2p5()
                        .py_1()
                        .rounded_full()
                        .bg(c(BG_SUBTLE))
                        .border_1()
                        .border_color(c(BORDER))
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(c(BG_HOVER))
                                .border_color(c(BORDER_STRONG))
                                .text_color(c(TEXT_PRIMARY))
                        })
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
        root
    }
}

fn metric_tile(label: &'static str, value: String, dot_hex: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .flex_1()
        .min_w_0()
        .px_4()
        .py_3()
        .rounded(px(12.0))
        .bg(c(BG_INSET))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .child(
            div()
                .text_xs()
                .text_color(c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .size(px(7.0))
                        .rounded_full()
                        .bg(c(dot_hex))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child(value),
                ),
        )
}
