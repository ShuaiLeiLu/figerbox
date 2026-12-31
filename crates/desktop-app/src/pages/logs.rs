//! Operation & Login Audit Logs page with GPUI `uniform_list` virtualization.

use crate::{
    app::FingerBoxApp,
    theme::{self, animated_page_enter, glass_btn, glass_card, page_header, status_pill},
};
use gpui::{
    div, prelude::FluentBuilder as _, px, rgb, rgba, uniform_list, Context, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_logs_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_login = self.log_kind == "login";
        let count = self.logs.len();

        let body = if count == 0 {
            div()
                .py(px(40.))
                .flex()
                .justify_center()
                .text_size(px(13.))
                .text_color(theme::ink_muted())
                .child("暂无匹配的审计日志")
                .into_any_element()
        } else {
            let h = ((count.min(13)) as f32 * 44.0).max(220.0);
            uniform_list(
                "logs-virtual-list",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _window, _cx| {
                    let mut items = Vec::with_capacity(range.len());
                    for idx in range {
                        let Some(log) = this.logs.get(idx) else { continue };
                        items.push(
                            div()
                                .id(("log-row", idx))
                                .h(px(44.))
                                .w_full()
                                .px(px(16.))
                                .border_b_1()
                                .border_color(rgba(0xE2E8F088))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .w(px(145.))
                                        .text_size(px(11.5))
                                        .text_color(theme::ink_muted())
                                        .child(log.created_time.clone()),
                                )
                                .child(status_pill(
                                    if log.category.is_empty() {
                                        log.action.clone()
                                    } else {
                                        log.category.clone()
                                    },
                                    theme::primary(),
                                    theme::primary_soft(),
                                    None,
                                ))
                                .child(
                                    div()
                                        .w(px(100.))
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(theme::ink())
                                        .child(log.username.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .text_size(px(12.5))
                                        .text_color(theme::ink_secondary())
                                        .child(log.content.clone()),
                                )
                                .child(
                                    div()
                                        .w(px(110.))
                                        .text_size(px(11.5))
                                        .text_color(theme::ink_muted())
                                        .child(log.ip_addr.clone()),
                                ),
                        );
                    }
                    items
                }),
            )
            .h(px(h))
            .w_full()
            .into_any_element()
        };

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(page_header(
                format!("操作与登录审计日志（{count}）"),
                "全量记录团队成员窗口启停、代理变更、权限调整与登录安全事件",
            ))
            .child(
                glass_card()
                    .p(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("log-tab-action")
                            .px(px(14.))
                            .py(px(6.))
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .when(!is_login, |s| s.bg(theme::primary()).text_color(rgb(0xFFFFFF)))
                            .when(is_login, |s| s.bg(theme::surface_subtle()).text_color(theme::ink_secondary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.log_kind = "action".into();
                                this.load_logs(cx);
                            }))
                            .child("操作日志"),
                    )
                    .child(
                        div()
                            .id("log-tab-login")
                            .px(px(14.))
                            .py(px(6.))
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .when(is_login, |s| s.bg(theme::primary()).text_color(rgb(0xFFFFFF)))
                            .when(!is_login, |s| s.bg(theme::surface_subtle()).text_color(theme::ink_secondary()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.log_kind = "login".into();
                                this.load_logs(cx);
                            }))
                            .child("登录审计"),
                    )
                    .child(div().w(px(260.)).child(Input::new(&self.log_search_input).cleanable(true)))
                    .child(
                        div()
                            .id("log-search-go")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_logs(cx);
                            }))
                            .child(glass_btn("log-search-in", "查询")),
                    ),
            )
            .child(glass_card().overflow_hidden().child(body));

        animated_page_enter("page-logs", content)
    }
}
