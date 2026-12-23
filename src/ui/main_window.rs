use crate::app::{MainWindow, Page};
use crate::ui::*;
use gpui::prelude::*;
use gpui::*;
use relaydock::types::{HarnessId, HarnessKind, InstallStatus};

impl MainWindow {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut content = div()
            .flex()
            .flex_col()
            .w(px(240.0))
            .h_full()
            .flex_shrink_0()
            .bg(c(BG_SIDEBAR))
            .border_r_1()
            .border_color(c(BORDER))
            .px_3()
            .py_4()
            .gap_4();

        // Brand header
        content = content.child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .px_2()
                .pb_3()
                .border_b_1()
                .border_color(c(BORDER))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            img(std::sync::Arc::new(gpui::Image::from_bytes(
                                gpui::ImageFormat::Png,
                                include_bytes!("../../assets/icon-128.png").to_vec(),
                            )))
                            .size(px(28.0))
                            .rounded(px(6.0))
                            .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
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
                )
                .child(
                    div()
                        .id("sidebar-import")
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .h(px(28.0))
                        .px_2()
                        .rounded(px(5.0))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_SECONDARY))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_HOVER)).text_color(c(TEXT_PRIMARY)))
                        .child("+ 添加配置")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_add_modal(window, cx);
                            cx.notify();
                        })),
                ),
        );

        // Harness groups
        for (kind, title) in [
            (HarnessKind::Cli, "CLI 工具"),
            (HarnessKind::Desktop, "桌面应用"),
        ] {
            let mut group = div().flex().flex_col().gap_0p5().child(section_label(title));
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
                        .py_1p5()
                        .rounded_md()
                        .bg(if active {
                            c(BG_ACTIVE)
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_HOVER)))
                        .child(status_dot(&status))
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(c(TEXT_PRIMARY))
                                .child(id.display_name()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(match status {
                                    InstallStatus::Installed { .. } => GREEN,
                                    InstallStatus::Installing { .. } => ACCENT,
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
        let mut manage = div().flex().flex_col().gap_0p5().child(section_label("工作区"));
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
                    .py_1p5()
                    .rounded_md()
                    .bg(if active {
                        c(BG_ACTIVE)
                    } else {
                        rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_HOVER)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(c(TEXT_PRIMARY))
                            .child(label),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = page;
                        cx.notify();
                    })),
            );
        }
        content = content.child(manage).child(div().flex_1());

        content = content.child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(c(BORDER))
                .child(
                    div()
                        .id("sidebar-rescan")
                        .flex()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .h(px(28.0))
                        .px_2p5()
                        .rounded(px(5.0))
                        .text_xs()
                        .text_color(c(TEXT_SECONDARY))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_HOVER)).text_color(c(TEXT_PRIMARY)))
                        .child("↻ 重新扫描")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.rescan(cx);
                        })),
                ),
        );

        content
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> Div {
        let Some(toast) = &self.toast else {
            return div();
        };
        let (dot_color, border, fg) = if toast.is_error {
            (c(RED), c(0xF5C2C2), c(RED))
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
            .px_3p5()
            .py_2p5()
            .rounded_lg()
            .bg(c(BG_MAIN))
            .border_1()
            .border_color(border)
            .shadow_md()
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
        InstallStatus::Error(_) => "异常",
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.render_sidebar(cx);

        let inner = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(820.0))
            .mx_auto()
            .px_10()
            .py_8()
            .child(match self.page {
                Page::Harness(id) => self.render_harness_view(id, cx),
                Page::Keys => self.render_keys_view(cx),
                Page::Settings => self.render_settings_view(cx),
            });

        let content_area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .id("content-scroll")
            .overflow_y_scroll()
            .bg(c(BG_MAIN))
            .child(inner);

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
            .bg(c(BG_MAIN))
            .text_color(c(TEXT_PRIMARY))
            .child(sidebar)
            .child(content_area);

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
