use crate::app::{MainWindow, Page};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{HarnessId, HarnessKind, InstallStatus};

impl MainWindow {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let top_pad = if cfg!(target_os = "macos") {
            px(46.0)
        } else {
            px(16.0)
        };

        let mut content = div()
            .flex()
            .flex_col()
            .w(px(220.0))
            .h_full()
            .flex_shrink_0()
            .bg(c(BG_SIDEBAR))
            .border_r_1()
            .border_color(c(BORDER_SUBTLE))
            .px_3()
            .pt(top_pad)
            .pb_4()
            .gap_5();

        // Brand header
        content = content.child(
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .px_2()
                .pb_4()
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(34.0))
                        .rounded(px(10.0))
                        .bg(c(BG_CARD))
                        .border_1()
                        .border_color(c(BORDER_STRONG))
                        .flex_shrink_0()
                        .child(
                            img(std::sync::Arc::new(gpui::Image::from_bytes(
                                gpui::ImageFormat::Png,
                                include_bytes!("../../assets/icon-128.png").to_vec(),
                            )))
                            .size(px(26.0))
                            .rounded(px(6.0)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child("RelayDock"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child("AIRelay.site"),
                        ),
                ),
        );

        // Harness groups
        for (kind, title) in [
            (HarnessKind::Cli, "CLI 工具"),
            (HarnessKind::Desktop, "桌面应用"),
        ] {
            let mut group = div().flex().flex_col().gap_1().child(section_label(title));
            for &id in HarnessId::all() {
                if id.kind() != kind {
                    continue;
                }
                let status = self.harness(id).status.clone();
                let active = self.page == Page::Harness(id);
                group = group.child(
                    div()
                        .id(format!("nav-{}", id.as_str()))
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .w_full()
                        .px_2p5()
                        .py_2()
                        .rounded(px(10.0))
                        .bg(if active {
                            c(BG_ACTIVE)
                        } else {
                            rgba(0x00000000)
                        })
                        .border_1()
                        .border_color(if active {
                            c(BORDER_STRONG)
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| {
                            if active {
                                s.bg(c(BG_ACTIVE))
                            } else {
                                s.bg(c(BG_HOVER))
                            }
                        })
                        .child(status_dot(&status))
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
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
                                .child(id.display_name()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(match status {
                                    InstallStatus::Installed { .. } => GREEN,
                                    InstallStatus::Installing { .. } => ACCENT,
                                    InstallStatus::AwaitingWizard => AMBER,
                                    InstallStatus::Error(_) => RED,
                                    _ => TEXT_MUTED,
                                }))
                                .child(status_short(&status)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page = Page::Harness(id);
                            cx.notify();
                        })),
                );
            }
            content = content.child(group);
        }

        // Management group
        let mut manage = div().flex().flex_col().gap_1().child(section_label("工作区"));
        let nav_items = [
            ("keys", "API & Key 管理", Page::Keys),
            ("settings", "网络与终端设置", Page::Settings),
        ];
        for (key, label, page) in nav_items {
            let active = self.page == page;
            manage = manage.child(
                div()
                    .id(format!("nav-{}", key))
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .w_full()
                    .px_2p5()
                    .py_2()
                    .rounded(px(10.0))
                    .bg(if active {
                        c(BG_ACTIVE)
                    } else {
                        rgba(0x00000000)
                    })
                    .border_1()
                    .border_color(if active {
                        c(BORDER_STRONG)
                    } else {
                        rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .hover(|s| {
                        if active {
                            s.bg(c(BG_ACTIVE))
                        } else {
                            s.bg(c(BG_HOVER))
                        }
                    })
                    .child(
                        div()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(if active { c(ACCENT) } else { c(TEXT_MUTED) })
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_sm()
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
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = page;
                        cx.notify();
                    })),
            );
        }
        content = content.child(manage).child(div().flex_1());

        // Bottom sidebar actions
        let installed_count = self
            .harnesses
            .iter()
            .filter(|h| matches!(h.status, InstallStatus::Installed { .. }))
            .count();
        let total_count = self.harnesses.len();

        content = content.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_3()
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child("已就绪工具"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(format!("{installed_count} / {total_count}")),
                        ),
                )
                .child(
                    accent_pill_button("sidebar-import", "+ 添加渠道配置")
                        .w_full()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_add_modal(window, cx);
                            cx.notify();
                        })),
                )
                .child(
                    subtle_button("sidebar-rescan", "↻ 重新扫描环境")
                        .w_full()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.rescan(cx);
                        })),
                ),
        );

        content
    }

    fn render_top_bar(&self, cx: &mut Context<Self>) -> Div {
        let profile_count = self.profiles.profiles.len();
        let top_pad = if cfg!(target_os = "macos") {
            px(14.0)
        } else {
            px(12.0)
        };

        div()
            .w_full()
            .pt(top_pad)
            .pb_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .w_full()
                    .max_w(px(860.0))
                    .mx_auto()
                    .px_6()
                    .child(
                        // Floating status banner pill (inspired by reference top bar)
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .flex_1()
                            .min_w_0()
                            .h(px(34.0))
                            .px_3p5()
                            .rounded_full()
                            .bg(c(BG_CARD))
                            .border_1()
                            .border_color(c(BORDER))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .size(px(6.5))
                                            .rounded_full()
                                            .bg(c(ACCENT))
                                            .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(TEXT_SECONDARY))
                                            .child("隔离模式已启用 · 启动时按次注入环境变量，不改动本地配置"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("topbar-goto-keys")
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(c(TEXT_PRIMARY)))
                                    .child(format!("{profile_count} 个渠道 ›"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.page = Page::Keys;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                subtle_button("topbar-sync", "↻ 同步").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.rescan(cx);
                                    },
                                )),
                            )
                            .child(
                                subtle_button("topbar-settings", "设置").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.page = Page::Settings;
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> Div {
        let Some(toast) = &self.toast else {
            return div();
        };
        let (dot_color, border, fg) = if toast.is_error {
            (c(RED), c(RED_BORDER), c(RED))
        } else {
            (c(GREEN), c(BORDER_STRONG), c(TEXT_PRIMARY))
        };
        div()
            .absolute()
            .top_4()
            .right_5()
            .w(px(380.0))
            .flex()
            .items_start()
            .justify_between()
            .gap_2p5()
            .px_4()
            .py_3()
            .rounded(px(14.0))
            .bg(c(BG_CARD))
            .border_1()
            .border_color(border)
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .mt(px(4.5))
                            .size(px(7.0))
                            .rounded_full()
                            .bg(dot_color)
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(fg)
                            .child(toast.message.clone()),
                    ),
            )
            .child(
                div()
                    .id("toast-close")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .px_1()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .hover(|s| s.text_color(c(TEXT_PRIMARY)))
                    .child("✕")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toast = None;
                        cx.notify();
                    })),
            )
    }
}

fn status_short(status: &InstallStatus) -> &'static str {
    match status {
        InstallStatus::Installed { .. } => "已安装",
        InstallStatus::NotInstalled => "未安装",
        InstallStatus::Installing { .. } => "安装中",
        InstallStatus::Checking => "检测中",
        InstallStatus::AwaitingWizard => "等待安装",
        InstallStatus::Error(_) => "异常",
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.render_sidebar(cx);
        let top_bar = self.render_top_bar(cx);

        let inner = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(860.0))
            .mx_auto()
            .px_6()
            .pt_2()
            .pb_6()
            .child(match self.page {
                Page::Harness(id) => self.render_harness_view(id, cx),
                Page::Keys => self.render_keys_view(cx),
                Page::Settings => self.render_settings_view(cx),
            });

        let scroll_area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .id("content-scroll")
            .overflow_y_scroll()
            .child(inner);

        let content_column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(c(BG_MAIN))
            .child(top_bar)
            .child(scroll_area);

        let mut root = div()
            .relative()
            .flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.edit_modal.is_some() {
                    this.handle_edit_key_down(event, window, cx);
                }
            }))
            .bg(c(BG_SHELL))
            .text_color(c(TEXT_PRIMARY))
            .child(sidebar)
            .child(content_column);

        if self.import_modal.is_some() {
            root = root.child(self.render_import_modal(cx));
        }
        if self.edit_modal.is_some() {
            root = root.child(self.render_edit_modal(cx));
        }
        if self.toast.is_some() {
            root = root.child(self.render_toast(cx));
        }

        root
    }
}
