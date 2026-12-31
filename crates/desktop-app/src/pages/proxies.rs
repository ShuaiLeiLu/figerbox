//! Proxy IP Pool page with GPUI `uniform_list` virtualization.

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn,
        live_pill, page_header, status_pill,
    },
};
use gpui::{
    div, px, rgba, uniform_list, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_proxies_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = self.proxies.len();
        let body = if count == 0 {
            div()
                .py(px(40.))
                .flex()
                .justify_center()
                .text_size(px(13.))
                .text_color(theme::ink_muted())
                .child("暂无代理 IP，支持在上方单条添加或按 host:port:user:pass 批量导入")
                .into_any_element()
        } else {
            let h = ((count.min(11)) as f32 * 56.0).max(220.0);
            uniform_list(
                "proxies-virtual-list",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    let mut items = Vec::with_capacity(range.len());
                    for idx in range {
                        let Some(p) = this.proxies.get(idx) else { continue };
                        let id_chk = p.id.clone();
                        let id_del = p.id.clone();
                        items.push(
                            div()
                                .id(("proxy-row", idx))
                                .h(px(56.))
                                .w_full()
                                .px(px(16.))
                                .border_b_1()
                                .border_color(rgba(0xE2E8F088))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme::ink())
                                                .child(format!(
                                                    "{}://{}:{} {}",
                                                    p.proxy_type,
                                                    p.host,
                                                    p.port,
                                                    if p.name.is_empty() {
                                                        String::new()
                                                    } else {
                                                        format!("· {}", p.name)
                                                    }
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(theme::ink_muted())
                                                .child(format!(
                                                    "出口 IP: {} · {} {} · 延迟 {}ms · 绑定 {} 窗口",
                                                    if p.last_ip.is_empty() { "-" } else { &p.last_ip },
                                                    p.country_name,
                                                    p.city,
                                                    p.latency_ms.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                                                    p.bound_count
                                                )),
                                        ),
                                )
                                .child(match p.status {
                                    1 => live_pill("可用", theme::success(), theme::success_soft()),
                                    2 => status_pill("失败", theme::danger(), theme::danger_soft(), None),
                                    _ => status_pill("未检测", theme::ink_muted(), theme::surface_subtle(), None),
                                })
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .id(("proxy-chk", idx))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.check_proxy(id_chk.clone(), cx);
                                                }))
                                                .child(glass_btn(("proxy-chk-in", idx), "检测")),
                                        )
                                        .child(
                                            div()
                                                .id(("proxy-del", idx))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.delete_proxy(id_del.clone(), cx);
                                                }))
                                                .child(danger_btn(("proxy-del-in", idx), "删除")),
                                        ),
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(page_header(
                        format!("代理 IP 池（{count}）"),
                        "共享全局 Tokio I/O 池 · 支持 HTTP / HTTPS / SOCKS5 / SSH 与纯 Rust Rustls 桥接",
                    ))
                    .child(
                        div()
                            .id("proxy-refresh")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_proxies(cx);
                            }))
                            .child(glass_btn("proxy-refresh-in", "刷新")),
                    ),
            )
            .child(
                glass_card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(110.)).child(Input::new(&self.proxy_type_input)))
                    .child(div().flex_1().child(Input::new(&self.proxy_line_input)))
                    .child(
                        div()
                            .id("proxy-add-btn")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_proxies_from_input(cx);
                            }))
                            .child(glossy_primary_btn("proxy-add-in", "+ 导入代理")),
                    ),
            )
            .child(glass_card().overflow_hidden().child(body));

        animated_page_enter("page-proxies", content)
    }
}
