//! RPA Automation & Cookie Robot page.

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn,
        page_header, status_pill,
    },
};
use gpui::{
    div, prelude::FluentBuilder as _, px, rgba, Context, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_rpa_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut list = div().flex().flex_col();
        if self.rpa_tasks.is_empty() {
            list = list.child(
                div()
                    .py(px(44.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(theme::ink_muted())
                    .child("暂无 RPA 自动化任务，可在上方快速创建"),
            );
        } else {
            for (idx, t) in self.rpa_tasks.iter().enumerate() {
                let task_clone = t.clone();
                let id_stop = t.id.clone();
                let id_logs = t.id.clone();
                let id_del = t.id.clone();
                let running = t.status == "running";

                list = list.child(
                    div()
                        .id(("rpa-row", idx))
                        .px(px(16.))
                        .py(px(12.))
                        .border_b_1()
                        .border_color(rgba(0xE2E8F088))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme::ink())
                                                .child(t.name.clone()),
                                        )
                                        .child(status_pill(
                                            if t.task_type == "cookie_robot" {
                                                "Cookie 机器人"
                                            } else {
                                                "RPA 流程"
                                            },
                                            theme::violet(),
                                            theme::violet_soft(),
                                            None,
                                        ))
                                        .child(status_pill(
                                            if running { "运行中" } else { "空闲" },
                                            if running { theme::success() } else { theme::ink_muted() },
                                            if running { theme::success_soft() } else { theme::surface_subtle() },
                                            if running { Some(("rpa-run", idx).into()) } else { None },
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::ink_muted())
                                        .child(format!(
                                            "绑定 {} 个窗口 · {} 步骤 · 频率 {} {} · 上次运行 {}",
                                            t.browser_ids.len(),
                                            t.steps.len(),
                                            t.frequency,
                                            t.cron_expr,
                                            if t.last_run_time.is_empty() { "-" } else { &t.last_run_time }
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .id(("rpa-exec", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if running {
                                                this.stop_rpa_task(id_stop.clone(), cx);
                                            } else {
                                                this.run_rpa_task(task_clone.clone(), cx);
                                            }
                                        }))
                                        .child(if running {
                                            danger_btn(("rpa-stop-in", idx), "停止").into_any_element()
                                        } else {
                                            glossy_primary_btn(("rpa-run-in", idx), "立即执行").into_any_element()
                                        }),
                                )
                                .child(
                                    div()
                                        .id(("rpa-logs", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.load_rpa_logs(id_logs.clone(), cx);
                                        }))
                                        .child(glass_btn(("rpa-logs-in", idx), "日志")),
                                )
                                .child(
                                    div()
                                        .id(("rpa-del", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_rpa_task(id_del.clone(), cx);
                                        }))
                                        .child(danger_btn(("rpa-del-in", idx), "删除")),
                                ),
                        ),
                );
            }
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
                        "RPA 自动化与 Cookie 机器人",
                        "由纯 Rust Cron 调度器 + 原生 CDP 引擎执行，支持多窗口并发与定时养号",
                    ))
                    .child(
                        div()
                            .id("rpa-refresh")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_rpa_tasks(cx);
                            }))
                            .child(glass_btn("rpa-refresh-in", "刷新任务")),
                    ),
            )
            // Quick Create Card
            .child(
                glass_card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(200.)).child(Input::new(&self.rpa_name_input)))
                    .child(div().flex_1().child(Input::new(&self.rpa_url_input)))
                    .child(div().w(px(160.)).child(Input::new(&self.rpa_cron_input)))
                    .child(
                        div()
                            .id("rpa-create")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.quick_create_rpa_task(cx);
                            }))
                            .child(glossy_primary_btn("rpa-create-in", "+ 创建任务")),
                    ),
            )
            // Tasks Card
            .child(glass_card().overflow_hidden().child(list))
            // Selected task logs
            .when(!self.rpa_logs.is_empty(), |el| {
                let mut log_rows = div().flex().flex_col().gap(px(6.));
                for item in self.rpa_logs.iter().take(25) {
                    log_rows = log_rows.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::ink_secondary())
                            .child(format!(
                                "[{}] 窗口#{} [{}] {}",
                                item.created_time, item.browser_seq, item.status, item.content
                            )),
                    );
                }
                el.child(
                    glass_card()
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::ink())
                                .child("最近执行日志"),
                        )
                        .child(log_rows),
                )
            });

        animated_page_enter("page-rpa", content)
    }
}
