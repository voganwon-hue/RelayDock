use crate::app::MainWindow;
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{TerminalApp, DEFAULT_NODE_MIRROR};

impl MainWindow {
    pub fn render_settings_view(&self, cx: &mut Context<Self>) -> Div {
        let mut root = div()
            .flex()
            .flex_col()
            .gap_6()
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .pb_5()
                    .border_b_1()
                    .border_color(c(BORDER))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child("网络与终端设置"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_SECONDARY))
                            .child("配置首选终端与中国大陆下载镜像源。"),
                    ),
            );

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
                        .child("用于启动 Claude Code / Codex CLI"),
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
                .gap_0p5()
                .w(px(176.0))
                .px_3p5()
                .py_2p5()
                .rounded_md()
                .bg(if selected { c(ACCENT_SOFT) } else { c(BG_MAIN) })
                .border_1()
                .border_color(if selected { c(ACCENT) } else { c(BORDER) })
                .cursor_pointer()
                .hover(|s| {
                    s.bg(if selected {
                        c(ACCENT_SOFT)
                    } else {
                        c(BG_SUBTLE)
                    })
                })
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_PRIMARY))
                        .child(terminal.display_name()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if selected {
                            c(ACCENT)
                        } else {
                            c(TEXT_MUTED)
                        })
                        .child(if selected { "当前首选" } else { "点击选择" }),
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
                        .child("加速 npm 与 Node.js 下载"),
                ),
        );

        // npm registry
        let npm_mirror = "https://registry.npmmirror.com";
        let current_npm = self.settings.npm_registry.clone();
        let npm_selected_mirror = current_npm == npm_mirror;
        download_card = download_card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .w_full()
                .px_3p5()
                .py_2p5()
                .rounded_md()
                .bg(c(BG_SUBTLE))
                .border_1()
                .border_color(c(BORDER))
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
                                .text_color(c(TEXT_SECONDARY))
                                .child(current_npm),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .id("settings-npm-mirror")
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(if npm_selected_mirror {
                                    c(ACCENT_SOFT)
                                } else {
                                    c(BG_MAIN)
                                })
                                .border_1()
                                .border_color(if npm_selected_mirror {
                                    c(ACCENT)
                                } else {
                                    c(BORDER_STRONG)
                                })
                                .text_xs()
                                .text_color(if npm_selected_mirror {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .cursor_pointer()
                                .child("npmmirror")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_npm_registry("https://registry.npmmirror.com");
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("settings-npm-official")
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(if !npm_selected_mirror {
                                    c(ACCENT_SOFT)
                                } else {
                                    c(BG_MAIN)
                                })
                                .border_1()
                                .border_color(if !npm_selected_mirror {
                                    c(ACCENT)
                                } else {
                                    c(BORDER_STRONG)
                                })
                                .text_xs()
                                .text_color(if !npm_selected_mirror {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .cursor_pointer()
                                .child("官方源")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_npm_registry("https://registry.npmjs.org");
                                    cx.notify();
                                })),
                        ),
                ),
        );

        // Node.js mirror
        let node_official = "https://nodejs.org/dist";
        let current_node = self.settings.node_mirror.clone();
        let node_mirror_selected = current_node == DEFAULT_NODE_MIRROR;
        download_card = download_card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .w_full()
                .px_3p5()
                .py_2p5()
                .rounded_md()
                .bg(c(BG_SUBTLE))
                .border_1()
                .border_color(c(BORDER))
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
                                .text_color(c(TEXT_SECONDARY))
                                .child(current_node),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .id("settings-node-mirror")
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(if node_mirror_selected {
                                    c(ACCENT_SOFT)
                                } else {
                                    c(BG_MAIN)
                                })
                                .border_1()
                                .border_color(if node_mirror_selected {
                                    c(ACCENT)
                                } else {
                                    c(BORDER_STRONG)
                                })
                                .text_xs()
                                .text_color(if node_mirror_selected {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .cursor_pointer()
                                .child("npmmirror")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_node_mirror(DEFAULT_NODE_MIRROR);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("settings-node-official")
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(if !node_mirror_selected {
                                    c(ACCENT_SOFT)
                                } else {
                                    c(BG_MAIN)
                                })
                                .border_1()
                                .border_color(if !node_mirror_selected {
                                    c(ACCENT)
                                } else {
                                    c(BORDER_STRONG)
                                })
                                .text_xs()
                                .text_color(if !node_mirror_selected {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .cursor_pointer()
                                .child("官方源")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_node_mirror(node_official);
                                    cx.notify();
                                })),
                        ),
                ),
        );

        // Download proxy
        let proxy_text = self
            .settings
            .download_proxy
            .clone()
            .unwrap_or_else(|| "未设置（直连）".to_string());
        download_card = download_card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .w_full()
                .px_3p5()
                .py_2p5()
                .rounded_md()
                .bg(c(BG_SUBTLE))
                .border_1()
                .border_color(c(BORDER))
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
                                .child("下载代理"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_SECONDARY))
                                .child(proxy_text),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(subtle_button("settings-proxy-clipboard", "从剪贴板设置").on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(text) =
                                    cx.read_from_clipboard().and_then(|item| item.text())
                                {
                                    let trimmed = text.trim().to_string();
                                    if trimmed.is_empty() {
                                        this.set_toast("剪贴板为空，无法设置代理", true);
                                    } else {
                                        this.set_download_proxy(Some(trimmed));
                                    }
                                } else {
                                    this.set_toast("无法读取剪贴板内容", true);
                                }
                                cx.notify();
                            }),
                        ))
                        .child(subtle_button("settings-proxy-clear", "清除").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.set_download_proxy(None);
                                cx.notify();
                            }),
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
