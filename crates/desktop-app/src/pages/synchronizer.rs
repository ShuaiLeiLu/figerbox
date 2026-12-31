//! Pure-Rust CDP Multi-Window Synchronizer page.

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn,
        page_header, status_pill,
    },
};
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_synchronizer_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.sync_status.active;
        let paused = self.sync_status.paused;

        let mut win_list = div().flex().flex_wrap().gap(px(8.));
        if self.opened_windows.is_empty() {
            win_list = win_list.child(
                div()
                    .py(px(18.))
                    .text_size(px(13.))
                    .text_color(theme::ink_muted())
                    .child("请先在“浏览器窗口”中打开至少 2 个窗口，再启动纯 Rust CDP 同步器"),
            );
        } else {
            for (idx, w) in self.opened_windows.iter().enumerate() {
                let id = w.id.clone();
                let is_master = self.sync_master_id == w.id
                    || (self.sync_master_id.is_empty() && idx == 0);
                win_list = win_list.child(
                    div()
                        .id(("sync-win", idx))
                        .px(px(14.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .border_1()
                        .when(is_master, |s| {
                            s.bg(theme::primary_soft())
                                .border_color(theme::primary())
                                .text_color(theme::primary())
                        })
                        .when(!is_master, |s| {
                            s.bg(theme::surface_subtle())
                                .border_color(theme::border_glass())
                                .text_color(theme::ink())
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sync_master_id = id.clone();
                            cx.notify();
                        }))
                        .child(format!(
                            "窗口 #{} {}",
                            w.seq,
                            if is_master { "· 主控" } else { "· 被控" }
                        )),
                );
            }
        }

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(page_header(
                        "纯 Rust CDP 多窗口同步器",
                        "点击、滚轮、输入、标签页零插件原生同步 · 主控操作实时广播至所有被控窗口",
                    ))
                    .child(if active && !paused {
                        theme::live_pill("同步运行中", theme::success(), theme::success_soft())
                    } else if paused {
                        status_pill("已暂停", theme::warning(), theme::warning_soft(), None)
                    } else {
                        status_pill("未启动", theme::ink_muted(), theme::surface_subtle(), None)
                    }),
            )
            // Control Card
            .child(
                glass_card()
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::ink())
                            .child("选择主控窗口（其余已打开窗口自动作为被控端）"),
                    )
                    .child(win_list)
                    .child(theme::hairline())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .when(!active, |el| {
                                el.child(
                                    div()
                                        .id("sync-start")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.start_cdp_sync(cx);
                                        }))
                                        .child(glossy_primary_btn("sync-start-in", "启动 CDP 同步")),
                                )
                            })
                            .when(active, |el| {
                                el.child(
                                    div()
                                        .id("sync-pause")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_pause_cdp_sync(cx);
                                        }))
                                        .child(glass_btn(
                                            "sync-pause-in",
                                            if paused { "恢复同步" } else { "暂停同步" },
                                        )),
                                )
                                .child(
                                    div()
                                        .id("sync-stop")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.stop_cdp_sync(cx);
                                        }))
                                        .child(danger_btn("sync-stop-in", "停止同步")),
                                )
                            })
                            .child(
                                div()
                                    .id("sync-arrange")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.arrange_windows_flexable(cx);
                                    }))
                                    .child(glass_btn("sync-arrange-in", "自动宫格排列")),
                            )
                            .child(
                                div()
                                    .id("sync-refresh")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_opened_windows(cx);
                                    }))
                                    .child(glass_btn("sync-refresh-in", "刷新运行窗口")),
                            ),
                    ),
            )
            // Tabs & Text Broadcast Card
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(
                        glass_card()
                            .flex_1()
                            .p(px(18.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::ink())
                                    .child("同步标签页控制（纯 CDP）"),
                            )
                            .child(Input::new(&self.sync_url_input).cleanable(true))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("sync-open-url")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_tabs_action("open_urls", cx);
                                            }))
                                            .child(glossy_primary_btn("sync-open-url-in", "统一打开网址")),
                                    )
                                    .child(
                                        div()
                                            .id("sync-from-master")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_tabs_action("sync_from_master", cx);
                                            }))
                                            .child(glass_btn("sync-from-master-in", "跟随主控当前页")),
                                    )
                                    .child(
                                        div()
                                            .id("sync-close-others")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_tabs_action("close_others", cx);
                                            }))
                                            .child(glass_btn("sync-close-others-in", "关闭其它标签")),
                                    )
                                    .child(
                                        div()
                                            .id("sync-close-blank")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_tabs_action("close_blank", cx);
                                            }))
                                            .child(glass_btn("sync-close-blank-in", "关闭空白页")),
                                    ),
                            ),
                    )
                    .child(
                        glass_card()
                            .flex_1()
                            .p(px(18.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::ink())
                                    .child("统一文本输入广播"),
                            )
                            .child(Input::new(&self.sync_text_input).cleanable(true))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id("sync-send-text")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_broadcast_text(false, cx);
                                            }))
                                            .child(glossy_primary_btn("sync-send-text-in", "同步输入到焦点框")),
                                    )
                                    .child(
                                        div()
                                            .id("sync-send-text-clear")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.sync_broadcast_text(true, cx);
                                            }))
                                            .child(glass_btn("sync-send-text-clear-in", "清空后输入")),
                                    ),
                            ),
                    ),
            );

        animated_page_enter("page-synchronizer", content)
    }
}
