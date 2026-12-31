//! Glossy overlay modals & slide-in AI Agent drawer with smooth GPU entrance animations.

use crate::{
    app::FingerBoxApp,
    theme::{self, danger_btn, ghost_btn, glass_btn, glass_card, glossy_primary_btn, status_pill},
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
            || self.feedback_modal.is_some();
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
        let is_direct = inputs.proxy_type == "noproxy";

        let mut proxy_type_picker = div()
            .p(px(3.))
            .rounded(px(8.))
            .bg(theme::surface_subtle())
            .border_1()
            .border_color(theme::border_glass())
            .flex()
            .items_center()
            .gap(px(2.));
        for (idx, (val, label)) in [
            ("noproxy", "直连"),
            ("socks5", "SOCKS5"),
            ("http", "HTTP"),
            ("https", "HTTPS"),
            ("ssh", "SSH"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = inputs.proxy_type == val;
            let val_owned = val.to_owned();
            proxy_type_picker = proxy_type_picker.child(
                div()
                    .id(("pm-proto", idx))
                    .flex_1()
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(active, |s| {
                        s.bg(rgb(0xFFFFFF))
                            .border_1()
                            .border_color(theme::border_glass())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                    })
                    .when(!active, |s| {
                        s.text_color(theme::ink_secondary())
                            .hover(|h| h.text_color(theme::ink()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(m) = &mut this.profile_modal {
                            m.proxy_type = val_owned.clone();
                        }
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let mut os_picker = div()
            .p(px(3.))
            .rounded(px(8.))
            .bg(theme::surface_subtle())
            .border_1()
            .border_color(theme::border_glass())
            .flex()
            .items_center()
            .gap(px(2.));
        for (idx, val) in ["Windows", "macOS", "Linux"].into_iter().enumerate() {
            let active = inputs.os == val;
            let val_owned = val.to_owned();
            os_picker = os_picker.child(
                div()
                    .id(("pm-os", idx))
                    .flex_1()
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(active, |s| {
                        s.bg(rgb(0xFFFFFF))
                            .border_1()
                            .border_color(theme::border_glass())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                    })
                    .when(!active, |s| {
                        s.text_color(theme::ink_secondary())
                            .hover(|h| h.text_color(theme::ink()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(m) = &mut this.profile_modal {
                            m.os = val_owned.clone();
                        }
                        cx.notify();
                    }))
                    .child(val),
            );
        }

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
            .child(Self::labeled_input("代理协议", proxy_type_picker))
            .when(!is_direct, |el| {
                el.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .child(Self::labeled_input("代理主机", Input::new(&inputs.proxy_host))),
                        )
                        .child(
                            div()
                                .w(px(110.))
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
                                .child(Self::labeled_input(
                                    "代理密码（可选）",
                                    Input::new(&inputs.proxy_pass).mask_toggle(),
                                )),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(230.))
                            .child(Self::labeled_input("模拟系统", os_picker)),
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

    /// Docked 3rd-column AI Agent side panel (aligned with Moltskin: model config, quick import,
    /// multi-window @ target binding, live approval gates, and 3-mode safety toggle).
    pub fn render_ai_agent_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel_w = self.ai_panel_width();
        let has_msgs = !self.agent_messages.is_empty();
        let cfg_ready = self.agent_config.is_ready();
        let active_model_label = self
            .agent_config
            .active()
            .filter(|p| !p.model.is_empty())
            .map(|p| format!("{} · {}", p.label, p.model))
            .unwrap_or_else(|| "未配置模型".into());

        // Body: either Inline Model/API-Key Setup OR Live Chat Stream
        let body = if self.agent_config_open {
            self.render_ai_config_body(cx).into_any_element()
        } else {
            let mut msg_list = div()
                .id("ai-msg-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(10.));

            if !cfg_ready {
                msg_list = msg_list.child(
                    div()
                        .p(px(14.))
                        .rounded(px(10.))
                        .bg(theme::warning_soft())
                        .border_1()
                        .border_color(rgba(0xD9770644))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::warning())
                                .child("尚未接入 AI 模型 API Key"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::ink_secondary())
                                .child("支持 DeepSeek、OpenAI、Claude、第三方中转站或本地 Ollama，支持直接粘贴一键识别导入（密钥本机加密保存）。"),
                        )
                        .child(
                            div()
                                .flex()
                                .pt(px(2.))
                                .child(
                                    div()
                                        .id("ai-go-config")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_agent_config(window, cx);
                                        }))
                                        .child(glossy_primary_btn("ai-go-config-in", "立即配置模型")),
                                ),
                        ),
                );
            }

            if !has_msgs {
                msg_list = msg_list.child(
                    div()
                        .p(px(12.))
                        .rounded(px(10.))
                        .bg(theme::surface_subtle())
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::ink_muted())
                                .child("常用操控示例（可在下方点选目标窗口）"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::ink_secondary())
                                .child("• 打开选中窗口并核对当前出口 IP、地区与时区"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::ink_secondary())
                                .child("• 访问目标站点自动填写表单，停在最终提交前等待审批"),
                        ),
                );
            } else {
                for msg in &self.agent_messages {
                    if msg.role == "tool" {
                        msg_list = msg_list.child(
                            div()
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(7.))
                                .bg(theme::surface_subtle())
                                .text_size(px(11.5))
                                .text_color(theme::ink_muted())
                                .child(format!("⚙ {}", msg.content)),
                        );
                        continue;
                    }
                    let is_user = msg.role == "user";
                    let is_err = msg.is_error == Some(true);
                    msg_list = msg_list.child(
                        div()
                            .p(px(12.))
                            .rounded(px(10.))
                            .bg(if is_user {
                                theme::primary()
                            } else if is_err {
                                theme::danger_soft()
                            } else {
                                theme::surface_subtle()
                            })
                            .border_1()
                            .border_color(if is_user {
                                theme::primary()
                            } else if is_err {
                                rgba(0xDC262638).into()
                            } else {
                                theme::border_glass()
                            })
                            .text_color(if is_user {
                                rgb(0xFFFFFF).into()
                            } else if is_err {
                                theme::danger()
                            } else {
                                theme::ink()
                            })
                            .text_size(px(12.5))
                            .child(msg.content.clone()),
                    );
                }
            }

            // Live Approval Gate Card
            if let Some(gate) = &self.agent_pending_gate {
                msg_list = msg_list.child(
                    div()
                        .p(px(14.))
                        .rounded(px(10.))
                        .bg(theme::primary_soft())
                        .border_1()
                        .border_color(theme::border_primary_soft())
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(theme::ink())
                                        .child(if gate.is_publish {
                                            "确认执行最终发布/提交操作"
                                        } else {
                                            "敏感操作等待人工审批"
                                        }),
                                )
                                .child(status_pill(
                                    "审批拦截",
                                    theme::primary(),
                                    rgb(0xFFFFFF).into(),
                                    None,
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::ink_secondary())
                                .child(format!("工具：{} · {}", gate.tool_name, gate.reason)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .id("ai-gate-reject")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.respond_agent_gate(false, cx);
                                        }))
                                        .child(glass_btn("ai-gate-reject-in", "暂不执行")),
                                )
                                .child(
                                    div()
                                        .id("ai-gate-approve")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.respond_agent_gate(true, cx);
                                        }))
                                        .child(glossy_primary_btn("ai-gate-approve-in", "批准执行")),
                                ),
                        ),
                );
            }

            msg_list.into_any_element()
        };

        // Target window selector chips above composer
        let mut target_chips = div().flex().items_center().flex_wrap().gap(px(5.)).child(
            div()
                .text_size(px(11.))
                .text_color(theme::ink_muted())
                .child("@ 窗口:"),
        );
        for (idx, b) in self.browsers.iter().take(6).enumerate() {
            let bid = b.id.clone();
            let selected = self.agent_selected_window_ids.contains(&b.id);
            target_chips = target_chips.child(
                div()
                    .id(("ai-win-chip", idx))
                    .h(px(22.))
                    .px(px(7.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .when(selected, |s| {
                        s.bg(theme::primary_soft())
                            .border_1()
                            .border_color(theme::border_primary_soft())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                    })
                    .when(!selected, |s| {
                        s.bg(rgb(0xFFFFFF))
                            .border_1()
                            .border_color(theme::border_glass())
                            .text_color(theme::ink_secondary())
                            .hover(|h| h.border_color(theme::border_primary_soft()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_agent_window_target(bid.clone(), cx);
                    }))
                    .child(format!("#{}", b.seq)),
            );
        }

        // 3-mode safety toggle (审批模式 / 草稿锁 / 自动模式)
        let cur_mode = if self.agent_config.draft_only {
            "draft"
        } else if self.agent_config.require_approval {
            "approval"
        } else {
            "auto"
        };
        let mut mode_bar = div().flex().items_center().gap(px(3.));
        for (idx, (key, label, req_app, draft)) in [
            ("approval", "审批模式", true, false),
            ("draft", "草稿锁", true, true),
            ("auto", "自动模式", false, false),
        ]
        .into_iter()
        .enumerate()
        {
            let active = cur_mode == key;
            mode_bar = mode_bar.child(
                div()
                    .id(("ai-mode", idx))
                    .h(px(24.))
                    .px(px(7.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .when(active, |s| {
                        s.bg(theme::primary_soft())
                            .border_1()
                            .border_color(theme::border_primary_soft())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                    })
                    .when(!active, |s| {
                        s.text_color(theme::ink_muted())
                            .hover(|h| h.bg(rgba(0xE2E8F088)).text_color(theme::ink()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_agent_safety_mode(req_app, draft, cx);
                    }))
                    .child(label),
            );
        }

        div()
            .id("ai-docked-panel")
            .w(px(panel_w))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(0xFFFFFF))
            .border_l_1()
            .border_color(theme::border_glass())
            .flex()
            .flex_col()
            // Panel Header
            .child(
                div()
                    .h(px(48.))
                    .px(px(14.))
                    .border_b_1()
                    .border_color(theme::border_glass())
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
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::ink())
                                    .child("AI 中控助手"),
                            )
                            .child(if self.agent_running {
                                status_pill(
                                    "执行中",
                                    theme::warning(),
                                    theme::warning_soft(),
                                    Some("ai-pulse".into()),
                                )
                            } else if cfg_ready {
                                status_pill("就绪", theme::success(), theme::success_soft(), None)
                            } else {
                                status_pill("待配置", theme::warning(), theme::warning_soft(), None)
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(
                                div()
                                    .id("ai-cfg-toggle")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.agent_config_open {
                                            this.agent_config_open = false;
                                            cx.notify();
                                        } else {
                                            this.open_agent_config(window, cx);
                                        }
                                    }))
                                    .child(ghost_btn(
                                        "ai-cfg-toggle-in",
                                        if self.agent_config_open { "对话" } else { "模型" },
                                    )),
                            )
                            .child(
                                div()
                                    .id("ai-toggle-width")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_ai_panel_width(window, cx);
                                    }))
                                    .child(ghost_btn(
                                        "ai-toggle-width-in",
                                        if self.ai_panel_wide { "窄栏" } else { "加宽" },
                                    )),
                            )
                            .when(has_msgs && !self.agent_running && !self.agent_config_open, |el| {
                                el.child(
                                    div()
                                        .id("ai-clear")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.clear_ai_conversation(cx);
                                        }))
                                        .child(ghost_btn("ai-clear-in", "清空")),
                                )
                            })
                            .child(
                                div()
                                    .id("ai-close")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_ai_drawer(window, cx);
                                    }))
                                    .child(ghost_btn("ai-close-in", "收起")),
                            ),
                    ),
            )
            // Body (Chat stream or Model Setup)
            .child(body)
            // Bottom Composer Bar (hidden while editing model settings)
            .when(!self.agent_config_open, |el| {
                el.when_some(self.agent_prompt_input.clone(), |el, prompt_input| {
                    el.child(
                        div()
                            .p(px(12.))
                            .border_t_1()
                            .border_color(theme::border_glass())
                            .bg(theme::bg_sidebar())
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .when(!self.browsers.is_empty(), |c| c.child(target_chips))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().flex_1().child(Input::new(&prompt_input)))
                                    .child(if self.agent_running {
                                        div()
                                            .id("ai-stop")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.stop_agent_run(cx);
                                            }))
                                            .child(danger_btn("ai-stop-in", "停止"))
                                            .into_any_element()
                                    } else {
                                        div()
                                            .id("ai-send")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.send_agent_prompt(window, cx);
                                            }))
                                            .child(glossy_primary_btn("ai-send-in", "发送"))
                                            .into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("ai-model-badge")
                                            .min_w_0()
                                            .truncate()
                                            .cursor_pointer()
                                            .text_size(px(11.5))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(if cfg_ready {
                                                theme::ink_secondary()
                                            } else {
                                                theme::warning()
                                            })
                                            .hover(|h| h.text_color(theme::primary()))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_agent_config(window, cx);
                                            }))
                                            .child(format!("{active_model_label} ▾")),
                                    )
                                    .child(mode_bar),
                            ),
                    )
                })
            })
    }

    fn render_ai_config_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(inputs) = &self.agent_config_inputs else {
            return div().flex_1().into_any_element();
        };

        let mut provider_chips = div().flex().items_center().flex_wrap().gap(px(6.));
        for (idx, p) in self.agent_config.providers.iter().enumerate() {
            let pid = p.id.clone();
            let active = inputs.provider_id == p.id;
            let configured =
                p.has_api_key || p.base_url.contains("127.0.0.1") || p.base_url.contains("localhost");
            provider_chips = provider_chips.child(
                div()
                    .id(("ai-prov", idx))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(active, |s| {
                        s.bg(theme::primary_soft())
                            .border_1()
                            .border_color(theme::border_primary_soft())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                    })
                    .when(!active, |s| {
                        s.bg(theme::surface_subtle())
                            .border_1()
                            .border_color(theme::border_glass())
                            .text_color(theme::ink_secondary())
                            .hover(|h| h.text_color(theme::ink()))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_agent_provider(pid.clone(), window, cx);
                    }))
                    .when(configured, |el| {
                        el.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(theme::success()))
                    })
                    .child(p.label.clone()),
            );
        }

        let mut proto_picker = div()
            .p(px(3.))
            .rounded(px(8.))
            .bg(theme::surface_subtle())
            .border_1()
            .border_color(theme::border_glass())
            .flex()
            .items_center()
            .gap(px(2.));
        for (idx, (val, label)) in [
            ("openai", "OpenAI 兼容"),
            ("responses", "Responses API"),
            ("anthropic", "Anthropic"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = inputs.protocol == val;
            let val_owned = val.to_owned();
            proto_picker = proto_picker.child(
                div()
                    .id(("ai-proto", idx))
                    .flex_1()
                    .h(px(26.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .when(active, |s| {
                        s.bg(rgb(0xFFFFFF))
                            .border_1()
                            .border_color(theme::border_glass())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                    })
                    .when(!active, |s| {
                        s.text_color(theme::ink_secondary())
                            .hover(|h| h.text_color(theme::ink()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(m) = &mut this.agent_config_inputs {
                            m.protocol = val_owned.clone();
                        }
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let mut fetched_chips = div().flex().items_center().flex_wrap().gap(px(5.));
        for (idx, m) in self.agent_fetched_models.iter().enumerate() {
            let m_clone = m.clone();
            fetched_chips = fetched_chips.child(
                div()
                    .id(("ai-fm", idx))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .bg(theme::surface_subtle())
                    .border_1()
                    .border_color(theme::border_glass())
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(theme::ink_secondary())
                    .hover(|h| {
                        h.bg(theme::primary_soft())
                            .border_color(theme::border_primary_soft())
                            .text_color(theme::primary())
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_fetched_agent_model(m_clone.clone(), window, cx);
                    }))
                    .child(m.clone()),
            );
        }

        div()
            .id("ai-config-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(14.))
            // Quick Smart Paste Import Card
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(theme::primary_soft())
                    .border_1()
                    .border_color(theme::border_primary_soft())
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::primary())
                            .child("一键粘贴导入（自动识别服务商 / URL / Key）"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().child(Input::new(&inputs.quick_import)))
                            .child(
                                div()
                                    .id("ai-quick-import")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.quick_import_agent_provider(window, cx);
                                    }))
                                    .child(glossy_primary_btn("ai-quick-import-in", "识别导入")),
                            ),
                    ),
            )
            // Provider Picker
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::ink_secondary())
                            .child("选择模型服务商"),
                    )
                    .child(provider_chips),
            )
            // Protocol Picker
            .child(Self::labeled_input("接口协议", proto_picker))
            // Base URL
            .child(Self::labeled_input("接口地址 (Base URL)", Input::new(&inputs.base_url)))
            // Model + Fetch Models
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::ink_secondary())
                            .child("模型名称"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().child(Input::new(&inputs.model)))
                            .child(
                                div()
                                    .id("ai-fetch-models")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fetch_agent_models(cx);
                                    }))
                                    .child(glass_btn(
                                        "ai-fetch-models-in",
                                        if self.agent_fetching_models {
                                            "拉取中..."
                                        } else {
                                            "拉取模型"
                                        },
                                    )),
                            ),
                    )
                    .when(!self.agent_fetched_models.is_empty(), |el| {
                        el.child(fetched_chips)
                    }),
            )
            // API Key
            .child(Self::labeled_input(
                "API Key（本机加密存储，绝不上传服务端）",
                Input::new(&inputs.api_key).mask_toggle(),
            ))
            // Save / Back actions
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(4.))
                    .child(
                        div()
                            .id("ai-cfg-cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.agent_config_open = false;
                                cx.notify();
                            }))
                            .child(glass_btn("ai-cfg-cancel-in", "返回对话")),
                    )
                    .child(
                        div()
                            .id("ai-cfg-save")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_agent_config(cx);
                            }))
                            .child(glossy_primary_btn("ai-cfg-save-in", "保存并启用")),
                    ),
            )
            .into_any_element()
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
