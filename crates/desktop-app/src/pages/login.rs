//! Glossy Login & Registration experience with Saved Accounts quick-switch,
//! custom server address, and 2FA TOTP step.

use crate::{
    app::FingerBoxApp,
    assets::LOGO_SVG_PATH,
    theme::{self, glass_card, glossy_primary_btn, ink, ink_muted, ink_secondary, primary},
};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px, rgb, rgba, svg,
    Animation, AnimationExt, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;
use std::time::Duration;

impl FingerBoxApp {
    pub fn render_login_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_register = self.login_register_mode;
        let need_2fa = self.login_require_2fa;
        let busy = self.login_busy;
        let err = self.login_error.clone();
        let saved = self.auth_store.saved_accounts.clone();

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(
                135.,
                linear_color_stop(rgb(0xDBEAFE), 0.0),
                linear_color_stop(rgb(0xF8FAFC), 1.0),
            ))
            .child(
                glass_card()
                    .w(px(430.))
                    .p(px(32.))
                    .rounded(px(22.))
                    .shadow(theme::shadow_modal())
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .with_animation(
                        "login-card-enter",
                        Animation::new(Duration::from_millis(320))
                            .with_easing(gpui::ease_out_quint()),
                        |el, delta| el.opacity(0.2 + delta * 0.8).mt(px((1.0 - delta) * 18.0)),
                    )
                    // Brand Hero
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .w(px(62.))
                                    .h(px(62.))
                                    .rounded(px(16.))
                                    .shadow(theme::shadow_glow_primary())
                                    .child(svg().path(LOGO_SVG_PATH).w(px(62.)).h(px(62.))),
                            )
                            .child(
                                div()
                                    .text_size(px(22.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(ink())
                                    .child("FingerBox"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(ink_muted())
                                    .child("100% Pure Rust 原生高性能指纹浏览器工作台"),
                            ),
                    )
                    // Mode Tabs (Login / Register)
                    .child(
                        div()
                            .p(px(4.))
                            .rounded(px(12.))
                            .bg(rgba(0xE2E8F088))
                            .flex()
                            .gap(px(4.))
                            .child(
                                div()
                                    .id("tab-login")
                                    .flex_1()
                                    .h(px(32.))
                                    .rounded(px(9.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .when(!is_register, |s| {
                                        s.bg(rgb(0xFFFFFF))
                                            .text_color(primary())
                                            .shadow(theme::shadow_card())
                                    })
                                    .when(is_register, |s| s.text_color(ink_secondary()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.login_register_mode = false;
                                        this.login_error.clear();
                                        cx.notify();
                                    }))
                                    .child("账号登录"),
                            )
                            .child(
                                div()
                                    .id("tab-register")
                                    .flex_1()
                                    .h(px(32.))
                                    .rounded(px(9.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .when(is_register, |s| {
                                        s.bg(rgb(0xFFFFFF))
                                            .text_color(primary())
                                            .shadow(theme::shadow_card())
                                    })
                                    .when(!is_register, |s| s.text_color(ink_secondary()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.login_register_mode = true;
                                        this.login_require_2fa = false;
                                        this.login_error.clear();
                                        cx.notify();
                                    }))
                                    .child("注册新团队"),
                            ),
                    )
                    // Saved accounts quick pills
                    .when(!saved.is_empty() && !is_register, |el| {
                        let mut row = div().flex().flex_wrap().gap(px(6.));
                        for (idx, acc) in saved.iter().enumerate() {
                            let acc_clone = acc.clone();
                            row = row.child(
                                div()
                                    .id(("saved-acc", idx))
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded_full()
                                    .bg(theme::primary_soft())
                                    .border_1()
                                    .border_color(theme::border_primary_soft())
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(primary())
                                    .hover(|s| s.bg(rgba(0xDBEAFEFA)))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.login_with_saved_account(acc_clone.clone(), window, cx);
                                    }))
                                    .child(format!("{} ({})", acc.username, acc.role_name)),
                            );
                        }
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(ink_muted())
                                        .child("已保存账号（点击一键切换）"),
                                )
                                .child(row),
                        )
                    })
                    // Form fields
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(ink_secondary())
                                            .child("服务端地址"),
                                    )
                                    .child(Input::new(&self.login_server_input).cleanable(true)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(ink_secondary())
                                            .child("用户名"),
                                    )
                                    .child(Input::new(&self.login_user_input).cleanable(true)),
                            )
                            .when(is_register, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(ink_secondary())
                                                .child("显示名称"),
                                        )
                                        .child(Input::new(&self.login_name_input).cleanable(true)),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(ink_secondary())
                                            .child("密码"),
                                    )
                                    .child(Input::new(&self.login_pass_input).mask_toggle()),
                            )
                            .when(need_2fa && !is_register, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(theme::warning())
                                                .child("双因素验证码 (2FA TOTP)"),
                                        )
                                        .child(Input::new(&self.login_totp_input)),
                                )
                            }),
                    )
                    // Error banner
                    .when(!err.is_empty(), |el| {
                        el.child(
                            div()
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(10.))
                                .bg(theme::danger_soft())
                                .border_1()
                                .border_color(rgba(0xDC262633))
                                .text_size(px(12.))
                                .text_color(theme::danger())
                                .child(err),
                        )
                    })
                    // Submit Button
                    .child(
                        div()
                            .id("login-submit")
                            .w_full()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_login_or_register(window, cx);
                            }))
                            .child(glossy_primary_btn(
                                "login-submit-inner",
                                if busy {
                                    "正在验证..."
                                } else if is_register {
                                    "创建团队并登录"
                                } else {
                                    "立即登录"
                                },
                            )),
                    ),
            )
    }
}
