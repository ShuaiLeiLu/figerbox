//! Extensions Center page: manage team Chrome extensions, fetch from Chrome Web Store, or pick local unpacked dir.

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn,
        page_header, status_pill,
    },
};
use gpui::{
    div, px, rgba, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_extensions_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut rows = div().flex().flex_col();
        if self.extensions.is_empty() {
            rows = rows.child(
                div()
                    .py(px(40.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(theme::ink_muted())
                    .child("暂无扩展，支持粘贴 Chrome 商店链接或选择本地扩展目录导入"),
            );
        } else {
            for (idx, ext) in self.extensions.iter().enumerate() {
                let id_tog = ext.id.clone();
                let next_en = !ext.enabled;
                let id_del = ext.id.clone();
                rows = rows.child(
                    div()
                        .id(("ext-row", idx))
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
                                .gap(px(2.))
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
                                                .child(format!("{} v{}", ext.name, ext.version)),
                                        )
                                        .child(status_pill(
                                            if ext.enabled { "已启用" } else { "已停用" },
                                            if ext.enabled { theme::success() } else { theme::ink_muted() },
                                            if ext.enabled { theme::success_soft() } else { theme::surface_subtle() },
                                            None,
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::ink_muted())
                                        .child(if ext.description.is_empty() {
                                            format!("ID: {} · 范围: {}", ext.chrome_ext_id, ext.scope)
                                        } else {
                                            ext.description.clone()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .id(("ext-toggle", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_extension(id_tog.clone(), next_en, cx);
                                        }))
                                        .child(glass_btn(
                                            ("ext-toggle-in", idx),
                                            if ext.enabled { "停用" } else { "启用" },
                                        )),
                                )
                                .child(
                                    div()
                                        .id(("ext-del", idx))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_extension(id_del.clone(), cx);
                                        }))
                                        .child(danger_btn(("ext-del-in", idx), "删除")),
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
            .child(page_header(
                format!("扩展中心（{}）", self.extensions.len()),
                "统一分发 Chrome 扩展至团队所有或指定指纹窗口",
            ))
            .child(
                glass_card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().child(Input::new(&self.ext_store_url_input)))
                    .child(
                        div()
                            .id("ext-fetch-store")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.import_store_extension(cx);
                            }))
                            .child(glossy_primary_btn("ext-fetch-in", "从商店拉取")),
                    )
                    .child(
                        div()
                            .id("ext-pick-local")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pick_and_import_local_extension(cx);
                            }))
                            .child(glass_btn("ext-pick-local-in", "导入本地目录")),
                    ),
            )
            .child(glass_card().overflow_hidden().child(rows));

        animated_page_enter("page-extensions", content)
    }
}
