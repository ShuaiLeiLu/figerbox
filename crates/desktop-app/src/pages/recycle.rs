//! Window Recycle Bin page: recover recycled profiles or permanently delete with local cache cleanup.

use crate::{
    app::FingerBoxApp,
    theme::{self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn, page_header},
};
use gpui::{
    div, px, rgba, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};

impl FingerBoxApp {
    pub fn render_recycle_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut rows = div().flex().flex_col();
        if self.recycled.is_empty() {
            rows = rows.child(
                div()
                    .py(px(44.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(theme::ink_muted())
                    .child("回收站为空"),
            );
        } else {
            for (idx, item) in self.recycled.iter().enumerate() {
                let id_rec = item.id.clone();
                let gid = item.group_id.clone();
                let id_del = item.id.clone();
                rows = rows.child(
                    div()
                        .id(("rec-row", idx))
                        .px(px(16.))
                        .py(px(11.))
                        .border_b_1()
                        .border_color(rgba(0xE2E8F088))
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
                                        .child(format!("#{} · {}", item.seq, item.name)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(theme::ink_muted())
                                        .child(format!(
                                            "原分组: {} · 删除人: {} · 删除时间: {}",
                                            item.group_name, item.deleted_by_name, item.deleted_time
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .id(("rec-restore", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.recover_recycled(vec![id_rec.clone()], gid.clone(), cx);
                                        }))
                                        .child(glossy_primary_btn(("rec-restore-in", idx), "恢复")),
                                )
                                .child(
                                    div()
                                        .id(("rec-purge", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.purge_recycled(vec![id_del.clone()], cx);
                                        }))
                                        .child(danger_btn(("rec-purge-in", idx), "彻底删除")),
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
                        format!("窗口回收站（{}）", self.recycled.len()),
                        "恢复误删窗口，或彻底删除并同步清理本机 BrowserCache 缓存目录",
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("rec-refresh")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.load_recycle(cx);
                                    }))
                                    .child(glass_btn("rec-refresh-in", "刷新")),
                            )
                            .child(
                                div()
                                    .id("rec-empty-all")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.empty_recycle_bin(cx);
                                    }))
                                    .child(danger_btn("rec-empty-in", "清空回收站")),
                            ),
                    ),
            )
            .child(glass_card().overflow_hidden().child(rows));

        animated_page_enter("page-recycle", content)
    }
}
