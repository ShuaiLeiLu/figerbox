//! Clean Dashboard Overview page with clickable KPI cards, Recent Browsers quick-launch,
//! full-bleed 2x2 Quick Shortcuts, and concise workspace status (zero internal URL/port leaks).

use crate::{
    app::FingerBoxApp,
    models::NavTab,
    theme::{
        self, animated_page_enter, ghost_btn, glass_btn, glass_card, glossy_primary_btn, kpi_card,
        live_pill, page_header, row_danger_btn, row_primary_btn, status_pill,
    },
};
use gpui::{
    div, px, rgba, svg, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use std::collections::HashSet;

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
            .unwrap_or_else(|| "未安装指纹内核".into());

        let opened_set: HashSet<&str> = self
            .opened_windows
            .iter()
            .map(|w| w.id.as_str())
            .collect();
        let hibernated_set: HashSet<&str> = self
            .memory_pool
            .hibernated
            .iter()
            .map(|h| h.window_id.as_str())
            .collect();

        // Recent browsers list (up to 6 items, 1-click launch right from Dashboard)
        let mut recent_list = div().flex().flex_col();
        if self.browsers.is_empty() {
            recent_list = recent_list.child(
                div()
                    .py(px(40.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::ink_secondary())
                            .child("暂无浏览器窗口"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::ink_muted())
                            .child("点击右上角“+ 新建窗口”快速创建首个独立指纹环境"),
                    ),
            );
        } else {
            for (idx, p) in self.browsers.iter().take(6).enumerate() {
                let id_open = p.id.clone();
                let is_opened = opened_set.contains(p.id.as_str()) || p.status == 1;
                let is_hibernated = !is_opened && hibernated_set.contains(p.id.as_str());
                let is_opening = this_is_opening(&self.opening_browser_ids, &p.id);

                let proxy_sub = if p.proxy_type.is_empty() || p.proxy_type == "noproxy" {
                    "直连".to_owned()
                } else {
                    let proto = p.proxy_type.to_ascii_uppercase();
                    if !p.last_country.is_empty() {
                        format!("{proto} · {}:{} · {}", p.host, p.port, p.last_country)
                    } else {
                        format!("{proto} · {}:{}", p.host, p.port)
                    }
                };
                let display_name = if p.name.is_empty() {
                    format!("窗口 #{}", p.seq)
                } else {
                    p.name.clone()
                };

                recent_list = recent_list.child(
                    div()
                        .id(("dash-recent-row", idx))
                        .px(px(16.))
                        .py(px(11.))
                        .border_b_1()
                        .border_color(rgba(0xE2E8F088))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .hover(|s| s.bg(rgba(0xF8FAFCFF)))
                        .child(
                            div()
                                .w(px(36.))
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(theme::ink_muted())
                                .child(format!("#{}", p.seq)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::ink())
                                        .child(display_name),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(theme::ink_muted())
                                        .child(proxy_sub),
                                ),
                        )
                        .child(if is_opening {
                            status_pill(
                                "启动中",
                                theme::warning(),
                                theme::warning_soft(),
                                Some(("dash-open-pulse", idx).into()),
                            )
                        } else if is_opened {
                            live_pill("运行中", theme::success(), theme::success_soft())
                        } else if is_hibernated {
                            status_pill("已休眠", theme::violet(), theme::violet_soft(), None)
                        } else {
                            status_pill("已关闭", theme::ink_muted(), theme::surface_subtle(), None)
                        })
                        .child(
                            div()
                                .id(("dash-row-act", idx))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if is_opened {
                                        this.close_browser(id_open.clone(), window, cx);
                                    } else if is_hibernated {
                                        this.wake_browser(id_open.clone(), cx);
                                    } else {
                                        this.open_browser(id_open.clone(), window, cx);
                                    }
                                }))
                                .child(if is_opened {
                                    row_danger_btn(("dash-row-close", idx), "关闭").into_any_element()
                                } else if is_hibernated {
                                    row_primary_btn(("dash-row-wake", idx), "唤醒").into_any_element()
                                } else {
                                    row_primary_btn(("dash-row-open", idx), "打开").into_any_element()
                                }),
                        ),
                );
            }
        }

        let runtime_summary = if self.memory_pool.config.enabled
            && self.memory_pool.metrics.estimated_saved_mb > 0
        {
            format!(
                "运行 {} 窗 · 休眠 {} 窗（省 {} MB）",
                self.opened_windows.len(),
                self.memory_pool.hibernated_count,
                self.memory_pool.metrics.estimated_saved_mb
            )
        } else {
            format!(
                "运行 {} 窗 · 休眠 {} 窗",
                self.opened_windows.len(),
                self.memory_pool.hibernated_count
            )
        };

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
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
                                .map(|u| {
                                    if u.name.is_empty() {
                                        u.username.as_str()
                                    } else {
                                        u.name.as_str()
                                    }
                                })
                                .unwrap_or("成员")
                        ),
                        "多环境窗口、代理节点与团队工作台总览",
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("dash-quick-new")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.select_tab(NavTab::Browsers, window, cx);
                                        this.open_new_profile_modal(window, cx);
                                    }))
                                    .child(glossy_primary_btn("dash-quick-new-btn", "+ 新建窗口")),
                            )
                            .child(
                                div()
                                    .id("dash-refresh")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_all_data(window, cx);
                                    }))
                                    .child(glass_btn("dash-refresh-btn", "刷新")),
                            ),
                    ),
            )
            // Clickable KPI Cards Row
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(14.))
                    .child(self.clickable_kpi(
                        "dash-kpi-browsers",
                        "浏览器窗口",
                        ov.total_profiles.to_string(),
                        format!(
                            "运行中 {} 窗 · 今日打开 {} 次",
                            self.opened_windows.len(),
                            ov.today_opens
                        ),
                        theme::primary(),
                        NavTab::Browsers,
                        cx,
                    ))
                    .child(self.clickable_kpi(
                        "dash-kpi-proxies",
                        "可用代理 IP",
                        format!("{} / {}", ov.active_proxies, ov.total_proxies),
                        "代理池可用节点数".into(),
                        theme::success(),
                        NavTab::Proxies,
                        cx,
                    ))
                    .child(self.clickable_kpi(
                        "dash-kpi-ext",
                        "已启用扩展",
                        ov.enabled_extensions.to_string(),
                        format!("团队共享插件 · 共 {} 个分组", ov.total_groups),
                        theme::violet(),
                        NavTab::Extensions,
                        cx,
                    ))
                    .child(self.clickable_kpi(
                        "dash-kpi-team",
                        "团队成员",
                        format!("{} / {}", ov.enabled_users, ov.total_users),
                        format!("窗口回收站 {} 项可恢复", ov.recycled_count),
                        theme::warning(),
                        NavTab::Employees,
                        cx,
                    )),
            )
            // Main 2-Column Area: Left Recent Windows + Right Quick Actions & Local Environment
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(16.))
                    // Left: Recent Windows (1-click launch)
                    .child(
                        glass_card()
                            .flex_1()
                            .min_w(px(420.))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px(px(18.))
                                    .py(px(13.))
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
                                                    .text_size(px(14.5))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme::ink())
                                                    .child("最近窗口"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(theme::ink_muted())
                                                    .child(format!("共 {} 个", self.browsers_total)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("dash-view-all-browsers")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.select_tab(NavTab::Browsers, window, cx);
                                            }))
                                            .child(ghost_btn("dash-view-all-in", "全部窗口 ›")),
                                    ),
                            )
                            .child(recent_list),
                    )
                    // Right Rail: Quick Shortcuts + Concise Local Environment
                    .child(
                        div()
                            .w(px(380.))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            // Full-bleed 2x2 Quick Entry Card
                            .child(
                                glass_card()
                                    .p(px(18.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .text_size(px(14.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::ink())
                                            .child("快捷入口"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(10.))
                                            .child(self.quick_tile(
                                                "全部窗口",
                                                "环境隔离与批量启停",
                                                "icons/app-window.svg",
                                                NavTab::Browsers,
                                                cx,
                                            ))
                                            .child(self.quick_tile(
                                                "多窗同步器",
                                                "主控键鼠实时广播",
                                                "icons/layers.svg",
                                                NavTab::Synchronizer,
                                                cx,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(10.))
                                            .child(self.quick_tile(
                                                "RPA 自动化",
                                                "定时任务与养号流程",
                                                "icons/bot.svg",
                                                NavTab::Rpa,
                                                cx,
                                            ))
                                            .child(self.quick_tile(
                                                "代理 IP 池",
                                                "导入测速与地区识别",
                                                "icons/globe.svg",
                                                NavTab::Proxies,
                                                cx,
                                            )),
                                    ),
                            )
                            // Concise Local Environment Card (no server URL / internal port clutter)
                            .child(
                                glass_card()
                                    .p(px(18.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(14.5))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(theme::ink())
                                                    .child("本机环境"),
                                            )
                                            .child(if kernel_ready {
                                                live_pill(
                                                    "内核就绪",
                                                    theme::success(),
                                                    theme::success_soft(),
                                                )
                                            } else {
                                                status_pill(
                                                    "待配置内核",
                                                    theme::warning(),
                                                    theme::warning_soft(),
                                                    None,
                                                )
                                            }),
                                    )
                                    .child(theme::hairline())
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(9.))
                                            .child(Self::kv_row("指纹内核", kernel_ver))
                                            .child(Self::kv_row("窗口运行", runtime_summary))
                                            .child(Self::kv_row(
                                                "多窗同步",
                                                if self.sync_status.active {
                                                    format!(
                                                        "同步中（+{} 被控）",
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
                                            .items_center()
                                            .gap(px(8.))
                                            .pt(px(2.))
                                            .child(
                                                div()
                                                    .id("dash-open-kernel")
                                                    .flex_1()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.kernel_modal_open = true;
                                                        cx.notify();
                                                    }))
                                                    .child(glass_btn(
                                                        "dash-open-kernel-btn",
                                                        "管理内核",
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id("dash-open-agent")
                                                    .flex_1()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.toggle_ai_drawer(window, cx);
                                                    }))
                                                    .child(glass_btn(
                                                        "dash-open-agent-btn",
                                                        "打开 AI 助手",
                                                    )),
                                            ),
                                    ),
                            ),
                    ),
            );

        animated_page_enter("page-dashboard", content)
    }

    #[allow(clippy::too_many_arguments)]
    fn clickable_kpi(
        &self,
        id: &'static str,
        title: &'static str,
        value: String,
        subtitle: String,
        accent: gpui::Hsla,
        tab: NavTab,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .min_w(px(180.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_tab(tab, window, cx);
            }))
            .child(kpi_card(title, value, subtitle, accent).hover(|s| {
                s.border_color(theme::border_primary_soft())
            }))
    }

    fn kv_row(k: &'static str, v: String) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .text_size(px(12.5))
            .child(div().text_color(theme::ink_muted()).child(k))
            .child(
                div()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme::ink())
                    .child(v),
            )
    }

    fn quick_tile(
        &self,
        title: &'static str,
        desc: &'static str,
        icon_path: &'static str,
        tab: NavTab,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("quick-tile-{}", tab.key())))
            .flex_1()
            .min_w_0()
            .p(px(12.))
            .rounded(px(10.))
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
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        svg()
                            .path(icon_path)
                            .size(px(15.))
                            .flex_shrink_0()
                            .text_color(theme::primary()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::ink())
                            .child(title),
                    ),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(theme::ink_muted())
                    .child(desc),
            )
    }
}

fn this_is_opening(opening_ids: &HashSet<String>, id: &str) -> bool {
    opening_ids.contains(id)
}
