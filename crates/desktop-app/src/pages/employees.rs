//! Team Employees & Roles (RBAC) management page.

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
    pub fn render_employees_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut user_rows = div().flex().flex_col();
        for (idx, u) in self.team_users.iter().enumerate() {
            let uid_tog = u.id.clone();
            let next_st = if u.status == 1 { 0 } else { 1 };
            let uid_del = u.id.clone();
            let is_owner = u.user_type == 1;
            user_rows = user_rows.child(
                div()
                    .id(("emp-row", idx))
                    .px(px(16.))
                    .py(px(11.))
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
                                            .text_size(px(13.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme::ink())
                                            .child(format!(
                                                "{} ({})",
                                                if u.name.is_empty() { &u.username } else { &u.name },
                                                u.username
                                            )),
                                    )
                                    .child(status_pill(
                                        u.role_badge(),
                                        theme::primary(),
                                        theme::primary_soft(),
                                        None,
                                    ))
                                    .child(status_pill(
                                        if u.status == 1 { "正常" } else { "已停用" },
                                        if u.status == 1 { theme::success() } else { theme::danger() },
                                        if u.status == 1 { theme::success_soft() } else { theme::danger_soft() },
                                        None,
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme::ink_muted())
                                    .child(format!(
                                        "角色: {} · 窗口数: {} · 最近登录: {}",
                                        if u.role_name.is_empty() { "-" } else { &u.role_name },
                                        u.profile_count,
                                        if u.last_login_time.is_empty() { "从未" } else { &u.last_login_time }
                                    )),
                            ),
                    )
                    .child(if is_owner {
                        div()
                            .text_size(px(12.))
                            .text_color(theme::ink_muted())
                            .child("团队主账号")
                    } else {
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(("emp-tog", idx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_employee_status(uid_tog.clone(), next_st, cx);
                                    }))
                                    .child(glass_btn(
                                        ("emp-tog-in", idx),
                                        if u.status == 1 { "停用" } else { "启用" },
                                    )),
                            )
                            .child(
                                div()
                                    .id(("emp-del", idx))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_employee(uid_del.clone(), cx);
                                    }))
                                    .child(danger_btn(("emp-del-in", idx), "移除")),
                            )
                    }),
            );
        }

        let mut role_chips = div().flex().flex_wrap().gap(px(8.));
        for r in &self.roles {
            role_chips = role_chips.child(
                div()
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .bg(theme::surface_subtle())
                    .border_1()
                    .border_color(theme::border_glass())
                    .text_size(px(12.))
                    .text_color(theme::ink_secondary())
                    .child(format!(
                        "{} · {} 项权限 · {} 人",
                        r.role_name,
                        r.permissions.len(),
                        r.user_count
                    )),
            );
        }

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(page_header(
                format!("员工与权限管理（{} 人）", self.team_users.len()),
                "主账号 / 管理员 / 经理 / 成员四级身份体系与 RBAC 角色授权",
            ))
            .child(
                glass_card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(160.)).child(Input::new(&self.emp_user_input)))
                    .child(div().w(px(160.)).child(Input::new(&self.emp_name_input)))
                    .child(div().w(px(180.)).child(Input::new(&self.emp_pass_input).mask_toggle()))
                    .child(
                        div()
                            .id("emp-add")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.create_employee(cx);
                            }))
                            .child(glossy_primary_btn("emp-add-in", "+ 添加成员")),
                    ),
            )
            .child(
                glass_card()
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::ink_secondary())
                            .child("团队角色概览"),
                    )
                    .child(role_chips),
            )
            .child(glass_card().overflow_hidden().child(user_rows));

        animated_page_enter("page-employees", content)
    }
}
