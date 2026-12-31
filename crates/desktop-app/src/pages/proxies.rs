//! Proxy IP Pool page with GPUI `uniform_list` virtualization.

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, glass_btn, glass_card, glossy_primary_btn, live_pill,
        page_header, row_ghost_btn, row_ghost_danger_btn, status_pill,
    },
};
use gpui::{
    div, prelude::FluentBuilder as _, px, rgb, rgba, uniform_list, Context, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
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
            let h = (count.min(11) as f32 * 64.0).max(64.0);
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
                                .h(px(64.))
                                .w_full()
                                .px(px(20.))
                                .border_b_1()
                                .border_color(rgba(0xE2E8F088))
                                .flex()
                                .items_center()
                                .gap(px(14.))
                                .hover(|s| s.bg(rgba(0xF8FAFCFF)))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .truncate()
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
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .id(("proxy-chk", idx))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.check_proxy(id_chk.clone(), cx);
                                                }))
                                                .child(row_ghost_btn(("proxy-chk-in", idx), "检测")),
                                        )
                                        .child(
                                            div()
                                                .id(("proxy-del", idx))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.delete_proxy(id_del.clone(), cx);
                                                }))
                                                .child(row_ghost_danger_btn(("proxy-del-in", idx), "删除")),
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

        let mut protocol_selector = div()
            .p(px(3.))
            .rounded(px(8.))
            .bg(theme::surface_subtle())
            .border_1()
            .border_color(theme::border_glass())
            .flex()
            .items_center()
            .gap(px(2.))
            .flex_shrink_0();
        for (idx, (val, label)) in [
            ("socks5", "SOCKS5"),
            ("http", "HTTP"),
            ("https", "HTTPS"),
            ("ssh", "SSH"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.proxy_protocol == val;
            let val_owned = val.to_owned();
            protocol_selector = protocol_selector.child(
                div()
                    .id(("proxy-proto", idx))
                    .h(px(26.))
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
                        this.proxy_protocol = val_owned.clone();
                        cx.notify();
                    }))
                    .child(label),
            );
        }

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
                        "支持 HTTP / HTTPS / SOCKS5 / SSH 代理导入、连通性检测与出口地区识别",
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
                    .p(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(protocol_selector)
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
