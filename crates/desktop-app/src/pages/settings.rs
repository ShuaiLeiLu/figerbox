//! System Settings page: Local API, cache directory & cleanup, MCP Client auto-installer,
//! window behavior, and kernel/update shortcuts.

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn,
        live_pill, page_header, status_pill,
    },
};
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};

impl FingerBoxApp {
    pub fn render_settings_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let ext = &self.ext_settings;
        let cache_dir = if !self.auth_store.chosen_cache_dir.is_empty() {
            self.auth_store.chosen_cache_dir.clone()
        } else if !ext.cache_dir.is_empty() {
            ext.cache_dir.clone()
        } else {
            self.host.data_dir().join("BrowserCache").display().to_string()
        };

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(page_header(
                "系统设置与本机引擎配置",
                "管理本地缓存目录、Local API 鉴权、MCP AI 客户端接入与客户端行为",
            ))
            // Card 0: Two-Tier Smart Memory Pool Governor (Extreme Low-Memory Mode)
            .child(
                glass_card()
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
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::ink())
                                            .child("极致内存治理（两级节能 + 自动 LRU 休眠）"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(theme::ink_muted())
                                            .child(format!(
                                                "当前上限 {} 并发窗口 · 闲置 {} 分钟自动休眠 · 累计休眠 {} 次 · 预估节省 {} MB",
                                                self.memory_pool.config.max_concurrent,
                                                self.memory_pool.config.idle_hibernate_minutes,
                                                self.memory_pool.metrics.total_hibernations,
                                                self.memory_pool.metrics.estimated_saved_mb
                                            )),
                                    ),
                            )
                            .child(if self.memory_pool.config.enabled {
                                live_pill("智能省内存已开启", theme::success(), theme::success_soft())
                            } else {
                                status_pill("已关闭", theme::ink_muted(), theme::surface_subtle(), None)
                            }),
                    )
                    .child(theme::hairline())
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("mem-toggle")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_memory_governor(cx);
                                    }))
                                    .child(glossy_primary_btn(
                                        "mem-toggle-in",
                                        if self.memory_pool.config.enabled {
                                            "关闭自动休眠"
                                        } else {
                                            "开启智能内存池"
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id("mem-preset-eco")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_memory_pool_preset(6, 10, cx);
                                    }))
                                    .child(glass_btn("mem-preset-eco-in", "极致省内存（6窗 / 10分钟）")),
                            )
                            .child(
                                div()
                                    .id("mem-preset-bal")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_memory_pool_preset(12, 20, cx);
                                    }))
                                    .child(glass_btn("mem-preset-bal-in", "均衡模式（12窗 / 20分钟）")),
                            )
                            .child(
                                div()
                                    .id("mem-preset-high")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_memory_pool_preset(24, 30, cx);
                                    }))
                                    .child(glass_btn("mem-preset-high-in", "高并发（24窗 / 30分钟）")),
                            ),
                    )
                    .when(!self.memory_pool.hibernated.is_empty(), |el| {
                        let mut chips = div().flex().flex_wrap().gap(px(8.));
                        for (idx, h) in self.memory_pool.hibernated.iter().enumerate() {
                            let wid = h.window_id.clone();
                            chips = chips.child(
                                div()
                                    .id(("mem-wake", idx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.wake_browser(wid.clone(), cx);
                                    }))
                                    .child(glass_btn(
                                        ("mem-wake-in", idx),
                                        format!("唤醒 #{}（{} 标签）", h.seq, h.saved_tabs.len()),
                                    )),
                            );
                        }
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::ink_secondary())
                                        .child("已休眠窗口（点击一键原地恢复标签页）："),
                                )
                                .child(chips),
                        )
                    }),
            )
            // Card 1: Local Cache & Window Behavior
            .child(
                glass_card()
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::ink())
                            .child("缓存目录与本机存储"),
                    )
                    .child(theme::hairline())
                    .child(
                        div()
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
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(theme::ink())
                                            .child("浏览器环境缓存目录 (BrowserCache)"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(theme::ink_muted())
                                            .child(cache_dir),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("set-pick-cache")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pick_cache_directory(cx);
                                            }))
                                            .child(glass_btn("set-pick-cache-in", "选择目录")),
                                    )
                                    .child(
                                        div()
                                            .id("set-clear-all-cache")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_all_local_cache(cx);
                                            }))
                                            .child(danger_btn("set-clear-cache-in", "清理全部闲置缓存")),
                                    ),
                            ),
                    )
                    .child(theme::hairline())
                    .child(
                        div()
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
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(theme::ink())
                                            .child("客户端启动窗口样式"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(theme::ink_muted())
                                            .child(format!(
                                                "当前: {}",
                                                if self.window_behavior.software_launch.is_empty() {
                                                    "normal"
                                                } else {
                                                    &self.window_behavior.software_launch
                                                }
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("set-launch-normal")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_launch_mode("normal", cx);
                                            }))
                                            .child(glass_btn("set-ln-in", "标准窗口")),
                                    )
                                    .child(
                                        div()
                                            .id("set-launch-max")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_launch_mode("maximized", cx);
                                            }))
                                            .child(glass_btn("set-lm-in", "最大化启动")),
                                    ),
                            ),
                    ),
            )
            // Card 2: Local API & MCP Integration
            .child(
                glass_card()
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
                                    .child("Local API 与 MCP 自动化接口"),
                            )
                            .child(live_pill(
                                self.local_api_status_text.clone(),
                                theme::success(),
                                theme::success_soft(),
                            )),
                    )
                    .child(theme::hairline())
                    .child(
                        div()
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
                                            .text_size(px(13.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(theme::ink())
                                            .child("Local API 访问令牌"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(theme::ink_muted())
                                            .child(if ext.local_api_token.is_empty() {
                                                "未启用独立令牌（本机环回直连）".into()
                                            } else {
                                                ext.local_api_token.clone()
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("set-reset-token")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_local_api_token(cx);
                                            }))
                                            .child(glass_btn("set-reset-token-in", "重置令牌")),
                                    )
                                    .child(
                                        div()
                                            .id("set-install-mcp")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.auto_install_mcp_clients(cx);
                                            }))
                                            .child(glossy_primary_btn("set-install-mcp-in", "一键配置本机 MCP 客户端")),
                                    ),
                            ),
                    ),
            )
            // Card 3: Kernel & Signed Auto-Update
            .child(
                glass_card()
                    .p(px(20.))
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
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::ink())
                                    .child(format!(
                                        "FingerBox v{}（100% Pure Rust GPUI 原生版）",
                                        crate::shell::APP_VERSION
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::ink_muted())
                                    .child("内置 Ed25519 签名校验更新器与纯 Rust Rustls 代理内核"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("set-check-upd")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_modal_open = true;
                                        this.check_app_update(cx);
                                    }))
                                    .child(glossy_primary_btn("set-check-upd-in", "检查签名更新")),
                            )
                            .child(
                                div()
                                    .id("set-open-kernel")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.kernel_modal_open = true;
                                        cx.notify();
                                    }))
                                    .child(glass_btn("set-open-kernel-in", "内核管理")),
                            ),
                    ),
            );

        animated_page_enter("page-settings", content)
    }
}
