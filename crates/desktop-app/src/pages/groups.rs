//! Groups management page.

use crate::{
    app::FingerBoxApp,
    models::NavTab,
    theme::{self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn, page_header},
};
use gpui::{
    div, px, rgba, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;

impl FingerBoxApp {
    pub fn render_groups_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut list = div().flex().flex_col();
        for (idx, g) in self.groups.iter().enumerate() {
            let gid_jump = g.id.clone();
            let gid_del = g.id.clone();
            list = list.child(
                div()
                    .id(("grp-row", idx))
                    .px(px(16.))
                    .py(px(12.))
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
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::ink())
                                    .child(format!("{}（{} 个窗口）", g.group_name, g.profile_count)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::ink_muted())
                                    .child(if g.remark.is_empty() {
                                        format!("排序权重 {} · 创建于 {}", g.sort_num, g.created_time)
                                    } else {
                                        g.remark.clone()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id(("grp-jump", idx))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.browser_filter_group = gid_jump.clone();
                                        this.select_tab(NavTab::Browsers, window, cx);
                                    }))
                                    .child(glass_btn(("grp-jump-in", idx), "查看窗口")),
                            )
                            .child(
                                div()
                                    .id(("grp-del", idx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_group(gid_del.clone(), cx);
                                    }))
                                    .child(danger_btn(("grp-del-in", idx), "删除")),
                            ),
                    ),
            );
        }

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(page_header(
                format!("分组管理（{}）", self.groups.len()),
                "按业务线、店铺或团队成员隔离管理浏览器窗口分组",
            ))
            .child(
                glass_card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(220.)).child(Input::new(&self.group_name_input)))
                    .child(div().flex_1().child(Input::new(&self.group_remark_input)))
                    .child(
                        div()
                            .id("grp-add")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.create_group(cx);
                            }))
                            .child(glossy_primary_btn("grp-add-in", "+ 新建分组")),
                    ),
            )
            .child(glass_card().overflow_hidden().child(list));

        animated_page_enter("page-groups", content)
    }
}
