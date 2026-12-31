//! Bookmarks / Favorites manager page.

use crate::{
    app::FingerBoxApp,
    theme::{self, animated_page_enter, danger_btn, glass_card, glossy_primary_btn, page_header},
};
use gpui::{
    div, px, rgba, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_bookmarks_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut rows = div().flex().flex_col();
        if self.bookmarks.is_empty() {
            rows = rows.child(
                div()
                    .py(px(40.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(theme::ink_muted())
                    .child("暂无云端书签，添加后将自动同步至所有指纹窗口书签栏"),
            );
        } else {
            for (idx, b) in self.bookmarks.iter().enumerate() {
                rows = rows.child(
                    div()
                        .id(("bm-row", idx))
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
                                        .child(b.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::ink_muted())
                                        .child(format!("{} · 文件夹: {}", b.url, b.folder)),
                                ),
                        )
                        .child(
                            div()
                                .id(("bm-del", idx))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_bookmark(idx, cx);
                                }))
                                .child(danger_btn(("bm-del-in", idx), "移除")),
                        ),
                );
            }
        }

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(page_header(
                format!("团队收藏夹（{}）", self.bookmarks.len()),
                "配置全局常用网址书签，自动下发到各个浏览器窗口",
            ))
            .child(
                glass_card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(200.)).child(Input::new(&self.bookmark_title_input)))
                    .child(div().flex_1().child(Input::new(&self.bookmark_url_input)))
                    .child(
                        div()
                            .id("bm-add")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_bookmark(cx);
                            }))
                            .child(glossy_primary_btn("bm-add-in", "+ 添加书签")),
                    ),
            )
            .child(glass_card().overflow_hidden().child(rows));

        animated_page_enter("page-bookmarks", content)
    }
}
