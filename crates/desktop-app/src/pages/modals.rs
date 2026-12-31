//! Glossy overlay modals & slide-in AI Agent drawer with smooth GPU entrance animations.

use crate::{
    app::FingerBoxApp,
    theme::{self, danger_btn, glass_btn, glass_card, glossy_primary_btn, status_pill},
};
use gpui::{
    div, prelude::FluentBuilder as _, px, rgb, rgba, Animation, AnimationExt, Context,
    InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;
use std::time::Duration;

impl FingerBoxApp {
    pub fn render_overlays(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let has_overlay = self.profile_modal.is_some()
            || self.batch_create_modal.is_some()
            || self.kernel_modal_open
            || self.update_modal_open
            || self.feedback_modal.is_some()
            || self.ai_drawer_open;
        if !has_overlay {
            return None;
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .when(self.profile_modal.is_some(), |el| {
                    el.child(self.render_profile_modal(window, cx))
                })
                .when(self.batch_create_modal.is_some(), |el| {
                    el.child(self.render_batch_create_modal(cx))
                })
                .when(self.kernel_modal_open, |el| {
                    el.child(self.render_kernel_modal(cx))
                })
                .when(self.update_modal_open, |el| {
                    el.child(self.render_update_modal(cx))
                })
                .when(self.feedback_modal.is_some(), |el| {
                    el.child(self.render_feedback_modal(cx))
                })
                .when(self.ai_drawer_open, |el| {
                    el.child(self.render_ai_agent_drawer(cx))
                }),
        )
    }

    fn modal_backdrop(id: &'static str, card: gpui::Div) -> impl IntoElement {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .size_full()
            .p(px(24.))
            .bg(rgba(0x0F172A66))
            .flex()
            .items_center()
            .justify_center()
            .child(card.with_animation(
                (id, 1u32),
                Animation::new(Duration::from_millis(200)).with_easing(gpui::ease_out_quint()),
                |el, delta| el.opacity(0.3 + delta * 0.7).mt(px((1.0 - delta) * 14.0)),
            ))
    }

    fn render_profile_modal(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(inputs) = &self.profile_modal else {
            return div().into_any_element();
        };
        let editing = self.editing_profile_id.is_some();
        let card = glass_card()
            .w(px(560.))
            .p(px(24.))
            .rounded(px(18.))
            .shadow(theme::shadow_modal())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::ink())
                            .child(if editing { "编辑浏览器窗口" } else { "新建浏览器窗口" }),
                    )
                    .child(
                        div()
                            .id("pm-close")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.profile_modal = None;
                                cx.notify();
                            }))
                            .child(glass_btn("pm-close-in", "关闭")),
                    ),
            )
            .child(theme::hairline())
            .child(Self::labeled_input("窗口名称", Input::new(&inputs.name)))
            .child(Self::labeled_input("启动网址 (URL)", Input::new(&inputs.url)))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(130.))
                            .child(Self::labeled_input("代理协议", Input::new(&inputs.proxy_type))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Self::labeled_input("代理主机", Input::new(&inputs.proxy_host))),
                    )
                    .child(
                        div()
                            .w(px(100.))
                            .child(Self::labeled_input("端口", Input::new(&inputs.proxy_port))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .child(Self::labeled_input("代理用户名（可选）", Input::new(&inputs.proxy_user))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Self::labeled_input("代理密码（可选）", Input::new(&inputs.proxy_pass).mask_toggle())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(160.))
                            .child(Self::labeled_input("模拟系统 (Windows/macOS/Linux)", Input::new(&inputs.os))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Self::labeled_input("备注", Input::new(&inputs.remark))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(10.))
                    .pt(px(6.))
                    .child(
                        div()
                            .id("pm-cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.profile_modal = None;
                                cx.notify();
                            }))
                            .child(glass_btn("pm-cancel-in", "取消")),
                    )
                    .child(
                        div()
                            .id("pm-save")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_profile_modal(window, cx);
                            }))
                            .child(glossy_primary_btn("pm-save-in", "保存窗口配置")),
                    ),
            );

        Self::modal_backdrop("modal-profile", card).into_any_element()
    }

    fn render_batch_create_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(inputs) = &self.batch_create_modal else {
            return div().into_any_element();
        };
        let card = glass_card()
            .w(px(460.))
            .p(px(24.))
            .rounded(px(18.))
            .shadow(theme::shadow_modal())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::ink())
                            .child("批量创建指纹窗口"),
                    )
                    .child(
                        div()
                            .id("bc-close")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.batch_create_modal = None;
                                cx.notify();
                            }))
                            .child(glass_btn("bc-close-in", "关闭")),
                    ),
            )
            .child(theme::hairline())
            .child(Self::labeled_input("创建数量 (1~100)", Input::new(&inputs.count)))
            .child(Self::labeled_input("名称前缀", Input::new(&inputs.prefix)))
            .child(Self::labeled_input("默认打开网址", Input::new(&inputs.url)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.))
                    .pt(px(6.))
                    .child(
                        div()
                            .id("bc-submit")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_batch_create(window, cx);
                            }))
                            .child(glossy_primary_btn("bc-submit-in", "立即批量创建")),
                    ),
            );
        Self::modal_backdrop("modal-batch-create", card).into_any_element()
    }

    fn render_kernel_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut kernel_rows = div().flex().flex_col().gap(px(8.));
        if let Some(k) = &self.kernel {
            for (idx, item) in k.kernels.iter().enumerate() {
                let maj = item.major.clone();
                let ver = item.version.clone();
                kernel_rows = kernel_rows.child(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(12.))
                        .bg(theme::surface_subtle())
                        .border_1()
                        .border_color(theme::border_glass())
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::ink())
                                        .child(format!("Chromium {} ({})", item.major, item.version)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(theme::ink_muted())
                                        .child(if item.downloading {
                                            format!("{} ({}%)", item.download_message, item.download_percent)
                                        } else if item.installed {
                                            format!("已就绪 · {}", item.executable_path)
                                        } else {
                                            format!("未安装 · 约 {:.0} MB", item.size_mb)
                                        }),
                                ),
                        )
                        .child(if item.installed {
                            div()
                                .id(("k-del", idx))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.delete_kernel(ver.clone(), cx);
                                }))
                                .child(danger_btn(("k-del-in", idx), "移除"))
                        } else {
                            div()
                                .id(("k-dl", idx))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.download_kernel(maj.clone(), cx);
                                }))
                                .child(glossy_primary_btn(("k-dl-in", idx), "下载安装"))
                        }),
                );
            }
        }

        let card = glass_card()
            .w(px(580.))
            .p(px(24.))
            .rounded(px(18.))
            .shadow(theme::shadow_modal())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::ink())
                            .child("Chromium 指纹内核管理"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("km-pick")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pick_custom_kernel(cx);
                                    }))
                                    .child(glass_btn("km-pick-in", "选择本机内核")),
                            )
                            .child(
                                div()
                                    .id("km-close")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.kernel_modal_open = false;
                                        cx.notify();
                                    }))
                                    .child(glass_btn("km-close-in", "关闭")),
                            ),
                    ),
            )
            .child(theme::hairline())
            .child(kernel_rows);

        Self::modal_backdrop("modal-kernel", card)
    }

    fn render_update_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let st = &self.update_status;
        let card = glass_card()
            .w(px(480.))
            .p(px(24.))
            .rounded(px(18.))
            .shadow(theme::shadow_modal())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::ink())
                            .child("客户端版本与更新"),
                    )
                    .child(status_pill(
                        format!("v{}", st.current_version),
                        theme::primary(),
                        theme::primary_soft(),
                        None,
                    )),
            )
            .child(theme::hairline())
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme::ink_secondary())
                    .child(if st.message.is_empty() {
                        "点击“检查更新”获取最新版本".to_owned()
                    } else {
                        st.message.clone()
                    }),
            )
            .when(st.state == "downloading", |el| {
                let pct = st.download_percent.min(100) as f32 / 100.0;
                el.child(
                    div()
                        .w_full()
                        .h(px(8.))
                        .rounded_full()
                        .bg(rgba(0xE2E8F0FF))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(px(430. * pct))
                                .bg(theme::primary()),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("upd-close")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_modal_open = false;
                                cx.notify();
                            }))
                            .child(glass_btn("upd-close-in", "关闭")),
                    )
                    .child(
                        div()
                            .id("upd-check")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.check_app_update(cx);
                            }))
                            .child(glass_btn("upd-check-in", "检查更新")),
                    )
                    .when(st.state == "available", |el| {
                        el.child(
                            div()
                                .id("upd-dl")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.download_app_update(cx);
                                }))
                                .child(glossy_primary_btn("upd-dl-in", "下载更新包")),
                        )
                    })
                    .when(st.state == "ready", |el| {
                        el.child(
                            div()
                                .id("upd-defer")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.update_status = this.updater.defer_install(this.opened_windows.len());
                                    this.update_modal_open = false;
                                    this.notify("已推迟安装更新，可随时在顶栏或设置中重新启动", "info", cx);
                                }))
                                .child(glass_btn("upd-defer-in", "稍后安装")),
                        )
                    })
                    .when(st.state == "ready" || st.state == "deferred", |el| {
                        el.child(
                            div()
                                .id("upd-apply")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.apply_app_update(cx);
                                }))
                                .child(glossy_primary_btn("upd-apply-in", "立即重启并更新")),
                        )
                    }),
            );
        Self::modal_backdrop("modal-update", card)
    }

    fn render_feedback_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(inputs) = &self.feedback_modal else {
            return div().into_any_element();
        };
        let card = glass_card()
            .w(px(520.))
            .p(px(24.))
            .rounded(px(18.))
            .shadow(theme::shadow_modal())
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::ink())
                            .child("问题反馈与功能建议"),
                    )
                    .child(
                        div()
                            .id("fb-close")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.feedback_modal = None;
                                cx.notify();
                            }))
                            .child(glass_btn("fb-close-in", "关闭")),
                    ),
            )
            .child(theme::hairline())
            .child(Self::labeled_input("标题", Input::new(&inputs.title)))
            .child(Self::labeled_input("详细描述", Input::new(&inputs.desc)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("fb-submit")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_feedback(cx);
                            }))
                            .child(glossy_primary_btn("fb-submit-in", "提交反馈")),
                    ),
            );
        Self::modal_backdrop("modal-feedback", card).into_any_element()
    }

    fn render_ai_agent_drawer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut msg_list = div()
            .id("ai-msg-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.));
        if self.agent_messages.is_empty() {
            msg_list = msg_list.child(
                div()
                    .p(px(16.))
                    .rounded(px(12.))
                    .bg(theme::primary_soft())
                    .border_1()
                    .border_color(theme::border_primary_soft())
                    .text_size(px(12.5))
                    .text_color(theme::ink_secondary())
                    .child("我是 FingerBox 内置的 AI Agent 助手，可直接调用本机浏览器自动化与 MCP 工具操控窗口、抓图、填表与执行流程。"),
            );
        } else {
            for msg in &self.agent_messages {
                let is_user = msg.role == "user";
                msg_list = msg_list.child(
                    div()
                        .p(px(12.))
                        .rounded(px(12.))
                        .bg(if is_user {
                            theme::primary()
                        } else {
                            theme::surface_subtle()
                        })
                        .text_color(if is_user {
                            rgb(0xFFFFFF).into()
                        } else {
                            theme::ink()
                        })
                        .text_size(px(12.5))
                        .child(msg.content.clone()),
                );
            }
        }

        div()
            .id("ai-drawer-backdrop")
            .absolute()
            .inset_0()
            .size_full()
            .bg(rgba(0x0F172A40))
            .flex()
            .child(
                div()
                    .id("ai-drawer-dismiss")
                    .flex_1()
                    .h_full()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_ai_drawer(window, cx);
                    })),
            )
            .child(
                glass_card()
                    .w(px(440.))
                    .h_full()
                    .rounded(px(0.))
                    .rounded_l(px(20.))
                    .p(px(20.))
                    .shadow(theme::shadow_modal())
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .with_animation(
                        "ai-drawer-slide",
                        Animation::new(Duration::from_millis(240))
                            .with_easing(gpui::ease_out_quint()),
                        |el, delta| el.mr(px((delta - 1.0) * 60.0)).opacity(0.4 + delta * 0.6),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(16.))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(theme::ink())
                                            .child("AI Agent 自动化助手"),
                                    )
                                    .child(status_pill(
                                        if self.agent_running { "执行中" } else { "就绪" },
                                        if self.agent_running { theme::warning() } else { theme::violet() },
                                        if self.agent_running { theme::warning_soft() } else { theme::violet_soft() },
                                        if self.agent_running { Some("ai-pulse".into()) } else { None },
                                    )),
                            )
                            .child(
                                div()
                                    .id("ai-close")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_ai_drawer(window, cx);
                                    }))
                                    .child(glass_btn("ai-close-in", "收起")),
                            ),
                    )
                    .child(theme::hairline())
                    .child(msg_list)
                    .when_some(self.agent_prompt_input.clone(), |el, prompt_input| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().flex_1().child(Input::new(&prompt_input)))
                                .child(
                                    div()
                                        .id("ai-send")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.send_agent_prompt(window, cx);
                                        }))
                                        .child(glossy_primary_btn("ai-send-in", "发送")),
                                ),
                        )
                    }),
            )
    }

    fn labeled_input(label: &'static str, input: impl IntoElement) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme::ink_secondary())
                    .child(label),
            )
            .child(input)
    }
}
