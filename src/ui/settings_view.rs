use crate::app::MainWindow;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{TerminalApp, DEFAULT_NODE_MIRROR};

impl MainWindow {
    fn update_card(&self, cx: &mut Context<Self>) -> Div {
        use crate::app::UpdateDownload;
        use relaydock::update::CURRENT;

        let checking = self.update_rx.is_some();
        let latest = self.updates.available();
        let downloading = matches!(self.update_download, UpdateDownload::Downloading(_));
        let ready = matches!(self.update_download, UpdateDownload::Ready(_));
        let status = if downloading {
            "正在下载并校验更新包…".to_string()
        } else if ready {
            format!("v{} 已就绪，安装后将重启应用", latest.unwrap_or_default())
        } else if checking {
            "正在检查更新…".to_string()
        } else if self.updates.failed {
            "检查失败，请检查网络或代理后重试".to_string()
        } else if let Some(version) = latest {
            format!("发现新版本 v{version}")
        } else if self.updates.checked() {
            "已是最新版本".to_string()
        } else {
            "尚未检查".to_string()
        };
        let automatic = !self.settings.auto_update_check_disabled;
        let mut options = div()
            .flex()
            .items_center()
            .p_1()
            .rounded_full()
            .bg(c(BG_SHELL))
            .border_1()
            .border_color(c(BORDER));
        for (id, label, enabled) in [
            ("update-daily", "每天一次", true),
            ("update-off", "关闭", false),
        ] {
            options = options.child(segmented_item(id, label, automatic == enabled).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.set_auto_update_check(enabled);
                    cx.notify();
                }),
            ));
        }
        card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("RelayDock v{CURRENT}")),
                            )
                            .child(div().text_xs().text_color(c(TEXT_SECONDARY)).child(status)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(ready, |row| {
                                row.child(primary_button("update-install", "安装并重启").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.install_update(cx);
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(
                                !ready && !downloading && !checking && latest.is_some(),
                                |row| {
                                    row.child(
                                        primary_button("update-download", "下载更新").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.download_update();
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                },
                            )
                            .when(!ready && !downloading && !checking, |row| {
                                row.child(secondary_button("update-check", "检查更新").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.check_updates();
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt_3()
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_PRIMARY))
                            .child("自动检查更新"),
                    )
                    .child(options),
            )
    }

    pub fn render_settings_view(&self, cx: &mut Context<Self>) -> Div {
        let mut root = div()
            .flex()
            .flex_col()
            .gap_5()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_5()
                    .rounded(px(18.0))
                    .bg(c(BG_CARD))
                    .border_1()
                    .border_color(c(BORDER))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child("高级设置"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child("管理应用更新、首选终端、镜像源与下载代理。"),
                    ),
            );

        root = root.child(self.update_card(cx));

        // ---------------- Terminal selection ----------------
        let mut terminal_card = card().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child("首选终端"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("用于启动 CLI 工具"),
                ),
        );

        let mut terminals = self.available_terminals.clone();
        if terminals.is_empty() {
            terminals = TerminalApp::platform_choices().to_vec();
        }
        let mut grid = div().flex().gap_2p5().flex_wrap().w_full();
        let current_terminal = self.settings.preferred_terminal;
        for terminal in terminals {
            let selected = terminal == current_terminal;
            let card_el = div()
                .id(format!("terminal-{}", terminal.display_name()))
                .flex()
                .flex_col()
                .gap_1()
                .w(px(180.0))
                .px_4()
                .py_3()
                .rounded(px(12.0))
                .bg(if selected { c(ACCENT_SOFT) } else { c(BG_INSET) })
                .border_1()
                .border_color(if selected {
                    c(ACCENT_BORDER)
                } else {
                    c(BORDER_SUBTLE)
                })
                .cursor_pointer()
                .hover(|s| {
                    s.bg(if selected {
                        c(ACCENT_SOFT_HOVER)
                    } else {
                        c(BG_HOVER)
                    })
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .size(px(7.0))
                                .rounded_full()
                                .bg(c(if selected { GREEN } else { BORDER_STRONG }))
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(terminal.display_name()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if selected {
                            c(ACCENT)
                        } else {
                            c(TEXT_MUTED)
                        })
                        .child(if selected { "当前首选" } else { "点击切换" }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_terminal(terminal);
                    cx.notify();
                }));
            grid = grid.child(card_el);
        }
        terminal_card = terminal_card.child(grid);
        root = root.child(terminal_card);

        // ---------------- Download optimization ----------------
        let mut download_card = card().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child("中国大陆下载优化"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("加速 npm 与 Node.js 安装下载"),
                ),
        );

        // npm registry (connected segmented control)
        let npm_mirror = "https://registry.npmmirror.com";
        let current_npm = self.settings.npm_registry.clone();
        let npm_selected_mirror = current_npm == npm_mirror;
        download_card = download_card.child(
            inset_box()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px_4()
                .py_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_PRIMARY))
                                .child("npm 镜像源"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child(current_npm),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .p_1()
                        .rounded_full()
                        .bg(c(BG_SHELL))
                        .border_1()
                        .border_color(c(BORDER))
                        .child(
                            segmented_item(
                                "settings-npm-mirror",
                                "npmmirror",
                                npm_selected_mirror,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_npm_registry("https://registry.npmmirror.com");
                                cx.notify();
                            })),
                        )
                        .child(
                            segmented_item(
                                "settings-npm-official",
                                "官方源",
                                !npm_selected_mirror,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_npm_registry("https://registry.npmjs.org");
                                cx.notify();
                            })),
                        ),
                ),
        );

        // Node.js mirror (connected segmented control)
        let node_official = "https://nodejs.org/dist";
        let current_node = self.settings.node_mirror.clone();
        let node_mirror_selected = current_node == DEFAULT_NODE_MIRROR;
        download_card = download_card.child(
            inset_box()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px_4()
                .py_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_PRIMARY))
                                .child("Node.js 镜像源"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child(current_node),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .p_1()
                        .rounded_full()
                        .bg(c(BG_SHELL))
                        .border_1()
                        .border_color(c(BORDER))
                        .child(
                            segmented_item(
                                "settings-node-mirror",
                                "npmmirror",
                                node_mirror_selected,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_node_mirror(DEFAULT_NODE_MIRROR);
                                cx.notify();
                            })),
                        )
                        .child(
                            segmented_item(
                                "settings-node-official",
                                "官方源",
                                !node_mirror_selected,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_node_mirror(node_official);
                                cx.notify();
                            })),
                        ),
                ),
        );

        // Download proxy
        download_card = download_card.child(
            inset_box()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_3()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_PRIMARY))
                        .child("下载代理"),
                )
                .child(div().flex_1().min_w_0().child(self.proxy_input.clone()))
                .child(
                    primary_button("settings-proxy-save", "保存").on_click(cx.listener(
                        |this, _, window, cx| {
                            let value = this.proxy_input.read(cx).text();
                            this.save_download_proxy(&value, window, cx);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    subtle_button("settings-proxy-clear", "清除").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.save_download_proxy("", window, cx);
                            cx.notify();
                        },
                    )),
                ),
        );

        download_card = download_card.child(
            div()
                .text_xs()
                .text_color(c(TEXT_MUTED))
                .child("示例代理地址：http://127.0.0.1:7890（适用于本地代理）。"),
        );
        root = root.child(download_card);
        root
    }
}

fn segmented_item(id: &'static str, label: &'static str, active: bool) -> Stateful<Div> {
    let mut item = div()
        .id(id)
        .flex()
        .items_center()
        .gap_1p5()
        .px_3()
        .py_1()
        .rounded_full()
        .bg(if active {
            c(BG_ACTIVE)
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
            c(TEXT_PRIMARY)
        } else {
            c(TEXT_SECONDARY)
        })
        .cursor_pointer();

    if active {
        item = item.child(div().size(px(6.0)).rounded_full().bg(c(GREEN)));
    }
    item.child(label)
}
