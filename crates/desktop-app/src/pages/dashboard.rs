//! Glossy Dashboard Overview page with live KPI cards, quick actions, and kernel/API status.

use crate::{
    app::FingerBoxApp,
    models::NavTab,
    theme::{
        self, animated_page_enter, glass_btn, glass_card, glossy_primary_btn, kpi_card, live_pill,
        page_header, status_pill,
    },
};
use gpui::{
    div, px, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

impl FingerBoxApp {
    pub fn render_dashboard_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ov = &self.overview;
        let kernel_ready = self.kernel.as_ref().is_some_and(|k| k.ready);
        let kernel_ver = self
            .kernel
            .as_ref()
            .filter(|k| !k.version.is_empty())
            .map(|k| format!("Chromium {}", k.version))
            .unwrap_or_else(|| "未检测到指纹内核".into());

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(20.))
            // Header row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(page_header(
                        format!(
                            "欢迎回来，{}",
                            self.user
                                .as_ref()
                                .map(|u| if u.name.is_empty() { u.username.as_str() } else { u.name.as_str() })
                                .unwrap_or("成员")
                        ),
                        "纯 Rust GPUI 引擎实时驱动 · 多环境隔离、代理桥接与 CDP 自动化总览",
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("dash-quick-new")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.select_tab(NavTab::Browsers, window, cx);
                                        this.open_new_profile_modal(window, cx);
                                    }))
                                    .child(glossy_primary_btn("dash-quick-new-btn", "+ 新建浏览器窗口")),
                            )
                            .child(
                                div()
                                    .id("dash-refresh")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_all_data(window, cx);
                                    }))
                                    .child(glass_btn("dash-refresh-btn", "刷新数据")),
                            ),
                    ),
            )
            // KPI Row 1
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(14.))
                    .child(kpi_card(
                        "窗口总数",
                        ov.total_profiles.to_string(),
                        format!("当前运行中 {} 个窗口 · 今日打开 {} 次", self.opened_windows.len(), ov.today_opens),
                        theme::primary(),
                    ))
                    .child(kpi_card(
                        "可用代理 IP",
                        format!("{} / {}", ov.active_proxies, ov.total_proxies),
                        "HTTP / HTTPS / SOCKS5 / SSH 代理池",
                        theme::success(),
                    ))
                    .child(kpi_card(
                        "智能内存池",
                        format!("省 {} MB", self.memory_pool.metrics.estimated_saved_mb),
                        format!(
                            "常驻 {} 窗 · 休眠 {} 窗 · {}",
                            self.opened_windows.len(),
                            self.memory_pool.hibernated_count,
                            if self.memory_pool.config.enabled { "自动省内存已开启" } else { "手动模式" }
                        ),
                        theme::violet(),
                    ))
                    .child(kpi_card(
                        "团队成员",
                        format!("{} / {}", ov.enabled_users, ov.total_users),
                        format!("{} 分组 · {} 扩展 · 回收站 {}", ov.total_groups, ov.enabled_extensions, ov.recycled_count),
                        theme::warning(),
                    )),
            )
            // Runtime & Quick Launch Cards
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    // Left: Runtime Health Glass Card
                    .child(
                        glass_card()
                            .flex_1()
                            .p(px(20.))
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
                                            .text_size(px(15.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::ink())
                                            .child("本机引擎运行态"),
                                    )
                                    .child(if kernel_ready {
                                        live_pill("内核就绪", theme::success(), theme::success_soft())
                                    } else {
                                        status_pill("待配置内核", theme::warning(), theme::warning_soft(), None)
                                    }),
                            )
                            .child(theme::hairline())
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(Self::kv_row("指纹内核版本", kernel_ver))
                                    .child(Self::kv_row(
                                        "Local API 端口",
                                        self.local_api_status_text.clone(),
                                    ))
                                    .child(Self::kv_row("服务端地址", self.api.base_url()))
                                    .child(Self::kv_row(
                                        "CDP 同步器",
                                        if self.sync_status.active {
                                            format!(
                                                "运行中（主控 + {} 被控）",
                                                self.sync_status.follower_ids.len()
                                            )
                                        } else {
                                            "待机中".into()
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(10.))
                                    .pt(px(4.))
                                    .child(
                                        div()
                                            .id("dash-open-kernel")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.kernel_modal_open = true;
                                                cx.notify();
                                            }))
                                            .child(glass_btn("dash-open-kernel-btn", "管理指纹内核")),
                                    )
                                    .child(
                                        div()
                                            .id("dash-open-agent")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.toggle_ai_drawer(window, cx);
                                            }))
                                            .child(glass_btn("dash-open-agent-btn", "打开 AI Agent")),
                                    ),
                            ),
                    )
                    // Right: Quick Navigation Shortcuts
                    .child(
                        glass_card()
                            .flex_1()
                            .p(px(20.))
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::ink())
                                    .child("高频工作流入口"),
                            )
                            .child(theme::hairline())
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(10.))
                                    .child(self.quick_tile("浏览器窗口列表", "批量打开、隔离指纹与代理", NavTab::Browsers, cx))
                                    .child(self.quick_tile("CDP 实时同步器", "主控操作零延迟同步至多窗口", NavTab::Synchronizer, cx))
                                    .child(self.quick_tile("RPA 自动化", "定时任务与 Cookie 养号机器人", NavTab::Rpa, cx))
                                    .child(self.quick_tile("代理 IP 池", "批量导入、延迟测速与 GeoIP", NavTab::Proxies, cx)),
                            ),
                    ),
            );

        animated_page_enter("page-dashboard", content)
    }

    fn kv_row(k: &'static str, v: String) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(13.))
            .child(div().text_color(theme::ink_muted()).child(k))
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme::ink())
                    .child(v),
            )
    }

    fn quick_tile(
        &self,
        title: &'static str,
        desc: &'static str,
        tab: NavTab,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("quick-tile-{}", tab.key())))
            .w(px(210.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(theme::surface_subtle())
            .border_1()
            .border_color(theme::border_glass())
            .cursor_pointer()
            .hover(|s| {
                s.bg(theme::primary_soft())
                    .border_color(theme::border_primary_soft())
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_tab(tab, window, cx);
            }))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme::ink_muted())
                    .child(desc),
            )
    }
}
