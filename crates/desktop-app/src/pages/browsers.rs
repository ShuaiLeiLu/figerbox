//! High-performance Browser Windows workbench with GPUI native `uniform_list` virtualization
//! (O(visible rows) rendering at 120 FPS for 10,000+ profiles) and Two-Tier Memory Pool controls
//! (Tier-1 CDP Light Freeze, Tier-2 Hibernation, 1-Click Wake, Pin).

use crate::{
    app::FingerBoxApp,
    theme::{
        self, animated_page_enter, danger_btn, glass_btn, glass_card, glossy_primary_btn,
        live_pill, page_header, status_pill,
    },
};
use gpui::{
    div, prelude::FluentBuilder as _, px, rgb, rgba, uniform_list, Context, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::Input;
use std::collections::HashSet;

impl FingerBoxApp {
    pub fn render_browsers_page(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected_count = self.selected_browser_ids.len();
        let row_count = self.browsers.len();

        let table_body = if row_count == 0 {
            div()
                .py(px(56.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme::ink_secondary())
                        .child("暂无浏览器窗口"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme::ink_muted())
                        .child("点击右上角“新建窗口”或“批量创建”快速初始化独立指纹环境"),
                )
                .into_any_element()
        } else {
            let list_height = ((row_count.min(11)) as f32 * 56.0).max(240.0);
            uniform_list(
                "browsers-virtual-list",
                row_count,
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    let opened_set: HashSet<&str> = this
                        .opened_windows
                        .iter()
                        .map(|w| w.id.as_str())
                        .collect();
                    let hibernated_set: HashSet<&str> = this
                        .memory_pool
                        .hibernated
                        .iter()
                        .map(|h| h.window_id.as_str())
                        .collect();
                    let pinned_set: HashSet<&str> = this
                        .memory_pool
                        .config
                        .pinned_window_ids
                        .iter()
                        .map(String::as_str)
                        .collect();

                    let mut items = Vec::with_capacity(range.len());
                    for idx in range {
                        let Some(p) = this.browsers.get(idx) else {
                            continue;
                        };
                        let id = p.id.clone();
                        let id_open = p.id.clone();
                        let id_front = p.id.clone();
                        let id_freeze = p.id.clone();
                        let id_hib = p.id.clone();
                        let id_pin = p.id.clone();
                        let id_clone = p.id.clone();
                        let id_edit = p.id.clone();
                        let id_del = p.id.clone();

                        let is_opened = opened_set.contains(p.id.as_str()) || p.status == 1;
                        let is_hibernated = !is_opened && hibernated_set.contains(p.id.as_str());
                        let is_pinned = pinned_set.contains(p.id.as_str());
                        let is_opening = this.opening_browser_ids.contains(&p.id);
                        let is_selected = this.selected_browser_ids.contains(&p.id);

                        let proxy_label = if p.proxy_type.is_empty() || p.proxy_type == "noproxy" {
                            "直连".to_owned()
                        } else {
                            format!("{}://{}:{}", p.proxy_type, p.host, p.port)
                        };
                        let os_label = if p.browser_finger_print.os_name.is_empty() {
                            "Windows"
                        } else {
                            p.browser_finger_print.os_name.as_str()
                        };
                        let core_ver = if p.browser_finger_print.core_version.is_empty() {
                            "148"
                        } else {
                            p.browser_finger_print.core_version.as_str()
                        };

                        items.push(
                            div()
                                .id(("browser-row", idx))
                                .h(px(56.))
                                .w_full()
                                .px(px(16.))
                                .border_b_1()
                                .border_color(rgba(0xE2E8F088))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .when(is_selected, |s| s.bg(theme::primary_soft()))
                                .hover(|s| s.bg(rgba(0xEFF6FF99)))
                                // Checkbox
                                .child(
                                    div()
                                        .id(("browser-chk", idx))
                                        .w(px(18.))
                                        .h(px(18.))
                                        .rounded(px(5.))
                                        .border_1()
                                        .border_color(if is_selected {
                                            theme::primary()
                                        } else {
                                            theme::border_glass()
                                        })
                                        .bg(if is_selected {
                                            theme::primary()
                                        } else {
                                            rgb(0xFFFFFF).into()
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .text_color(rgb(0xFFFFFF))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if !this.selected_browser_ids.remove(&id) {
                                                this.selected_browser_ids.insert(id.clone());
                                            }
                                            cx.notify();
                                        }))
                                        .child(if is_selected { "✓" } else { "" }),
                                )
                                // Seq
                                .child(
                                    div()
                                        .w(px(48.))
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme::ink_muted())
                                        .child(format!("#{}", p.seq)),
                                )
                                // Name + Group + Pin badge
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(170.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .text_size(px(13.5))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(theme::ink())
                                                        .child(if p.name.is_empty() {
                                                            format!("窗口 #{}", p.seq)
                                                        } else {
                                                            p.name.clone()
                                                        }),
                                                )
                                                .when(is_pinned, |el| {
                                                    el.child(status_pill(
                                                        "钉选",
                                                        theme::violet(),
                                                        theme::violet_soft(),
                                                        None,
                                                    ))
                                                })
                                                .when(!p.group_name.is_empty(), |el| {
                                                    el.child(
                                                        div()
                                                            .px(px(7.))
                                                            .py(px(1.))
                                                            .rounded_full()
                                                            .bg(theme::surface_subtle())
                                                            .text_size(px(11.))
                                                            .text_color(theme::ink_secondary())
                                                            .child(p.group_name.clone()),
                                                    )
                                                }),
                                        )
                                        .when(!p.remark.is_empty() || !p.url.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(theme::ink_muted())
                                                    .child(if !p.remark.is_empty() {
                                                        p.remark.clone()
                                                    } else {
                                                        p.url.clone()
                                                    }),
                                            )
                                        }),
                                )
                                // Proxy
                                .child(
                                    div()
                                        .w(px(175.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(theme::ink())
                                                .child(proxy_label),
                                        )
                                        .when(!p.last_ip.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(theme::ink_muted())
                                                    .child(format!("{} {}", p.last_ip, p.last_country)),
                                            )
                                        }),
                                )
                                // Fingerprint
                                .child(
                                    div()
                                        .w(px(110.))
                                        .text_size(px(12.))
                                        .text_color(theme::ink_secondary())
                                        .child(format!("{os_label} · C{core_ver}")),
                                )
                                // Status (Zero idle GPU redraws for static states!)
                                .child(
                                    div()
                                        .w(px(90.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(if is_opening {
                                            status_pill(
                                                "启动中",
                                                theme::warning(),
                                                theme::warning_soft(),
                                                Some(("opening-pulse", idx).into()),
                                            )
                                        } else if is_opened {
                                            live_pill(
                                                "运行中",
                                                theme::success(),
                                                theme::success_soft(),
                                            )
                                        } else if is_hibernated {
                                            status_pill(
                                                "已休眠",
                                                theme::violet(),
                                                theme::violet_soft(),
                                                None,
                                            )
                                        } else {
                                            status_pill(
                                                "已关闭",
                                                theme::ink_muted(),
                                                theme::surface_subtle(),
                                                None,
                                            )
                                        }),
                                )
                                // Actions (including Tier-1 Freeze / Tier-2 Hibernate / Wake / Pin)
                                .child(
                                    div()
                                        .w(px(360.))
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(5.))
                                        .child(
                                            div()
                                                .id(("btn-toggle-open", idx))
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
                                                    danger_btn(("btn-close-inner", idx), "关闭").into_any_element()
                                                } else if is_hibernated {
                                                    glossy_primary_btn(("btn-wake-inner", idx), "唤醒").into_any_element()
                                                } else {
                                                    glossy_primary_btn(("btn-open-inner", idx), "打开").into_any_element()
                                                }),
                                        )
                                        .when(is_opened, |el| {
                                            el.child(
                                                div()
                                                    .id(("btn-front", idx))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.bring_browser_to_front(id_front.clone(), cx);
                                                    }))
                                                    .child(glass_btn(("btn-front-in", idx), "置顶")),
                                            )
                                            .child(
                                                div()
                                                    .id(("btn-freeze", idx))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.freeze_browser(id_freeze.clone(), cx);
                                                    }))
                                                    .child(glass_btn(("btn-freeze-in", idx), "省内存")),
                                            )
                                            .child(
                                                div()
                                                    .id(("btn-hib", idx))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.hibernate_browser(id_hib.clone(), cx);
                                                    }))
                                                    .child(glass_btn(("btn-hib-in", idx), "休眠")),
                                            )
                                        })
                                        .when(!is_opened, |el| {
                                            el.child(
                                                div()
                                                    .id(("btn-pin", idx))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.toggle_pin_browser(id_pin.clone(), cx);
                                                    }))
                                                    .child(glass_btn(
                                                        ("btn-pin-in", idx),
                                                        if is_pinned { "解钉" } else { "钉选" },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id(("btn-clone", idx))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.clone_single_browser(id_clone.clone(), window, cx);
                                                    }))
                                                    .child(glass_btn(("btn-clone-in", idx), "克隆")),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(("btn-edit", idx))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.open_edit_profile_modal(&id_edit, window, cx);
                                                }))
                                                .child(glass_btn(("btn-edit-inner", idx), "编辑")),
                                        )
                                        .child(
                                            div()
                                                .id(("btn-recycle", idx))
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.recycle_browsers(vec![id_del.clone()], window, cx);
                                                }))
                                                .child(danger_btn(("btn-recycle-inner", idx), "回收")),
                                        ),
                                ),
                        );
                    }
                    items
                }),
            )
            .h(px(list_height))
            .w_full()
            .into_any_element()
        };

        // Group filter chips (only rendered when user actually has groups; soft-accent active state)
        let has_groups = !self.groups.is_empty();
        let mut group_chips = div().flex().items_center().flex_wrap().gap(px(6.)).child(
            div()
                .id("grp-all")
                .h(px(28.))
                .px(px(11.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .when(self.browser_filter_group.is_empty(), |s| {
                    s.bg(theme::primary_soft())
                        .border_1()
                        .border_color(theme::border_primary_soft())
                        .text_color(theme::primary())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                })
                .when(!self.browser_filter_group.is_empty(), |s| {
                    s.text_color(theme::ink_secondary())
                        .hover(|h| h.bg(theme::surface_subtle()).text_color(theme::ink()))
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.browser_filter_group.clear();
                    this.load_browsers(window, cx);
                }))
                .child("全部分组"),
        );
        for (i, g) in self.groups.iter().enumerate() {
            let gid = g.id.clone();
            let active = self.browser_filter_group == g.id;
            group_chips = group_chips.child(
                div()
                    .id(("grp-chip", i))
                    .h(px(28.))
                    .px(px(11.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .when(active, |s| {
                        s.bg(theme::primary_soft())
                            .border_1()
                            .border_color(theme::border_primary_soft())
                            .text_color(theme::primary())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!active, |s| {
                        s.text_color(theme::ink_secondary())
                            .hover(|h| h.bg(theme::surface_subtle()).text_color(theme::ink()))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.browser_filter_group = gid.clone();
                        this.load_browsers(window, cx);
                    }))
                    .child(format!("{} ({})", g.group_name, g.profile_count)),
            );
        }

        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(page_header(
                        format!("浏览器窗口（{}）", self.browsers_total),
                        format!(
                            "运行中 {} · 已休眠 {}（累计节省 {} MB）",
                            self.opened_windows.len(),
                            self.memory_pool.hibernated_count,
                            self.memory_pool.metrics.estimated_saved_mb
                        ),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("btn-new-win")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_new_profile_modal(window, cx);
                                    }))
                                    .child(glossy_primary_btn("btn-new-win-in", "+ 新建窗口")),
                            )
                            .child(
                                div()
                                    .id("btn-batch-create")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_batch_create_modal(window, cx);
                                    }))
                                    .child(glass_btn("btn-batch-create-in", "批量创建")),
                            )
                            .child(
                                div()
                                    .id("btn-arrange-win")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.arrange_windows_flexable(cx);
                                    }))
                                    .child(glass_btn("btn-arrange-win-in", "一键平铺排列")),
                            )
                            .child(
                                div()
                                    .id("btn-close-all-win")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_all_browsers(window, cx);
                                    }))
                                    .child(danger_btn("btn-close-all-win-in", "全部关闭")),
                            ),
                    ),
            )
            // Unified Table Card with Integrated Compact Toolbar
            .child(
                glass_card()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    // Integrated Search + Group Filter + Batch Actions Toolbar
                    .child(
                        div()
                            .px(px(16.))
                            .py(px(12.))
                            .border_b_1()
                            .border_color(theme::border_glass())
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(10.))
                            .child(
                                div()
                                    .w(px(280.))
                                    .child(Input::new(&self.browser_search_input).cleanable(true)),
                            )
                            .child(
                                div()
                                    .id("btn-browser-search")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.load_browsers(window, cx);
                                    }))
                                    .child(glass_btn("btn-browser-search-in", "搜索")),
                            )
                            .when(has_groups, |el| {
                                el.child(theme::v_divider()).child(group_chips)
                            })
                            .when(selected_count > 0, |el| {
                                el.child(
                                    div()
                                        .ml_auto()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme::primary())
                                                .child(format!("已选 {selected_count} 项")),
                                        )
                                        .child(
                                            div()
                                                .id("btn-batch-open")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let ids: Vec<String> =
                                                        this.selected_browser_ids.iter().cloned().collect();
                                                    this.batch_open_browsers(ids, window, cx);
                                                }))
                                                .child(glossy_primary_btn("btn-batch-open-in", "批量打开")),
                                        )
                                        .child(
                                            div()
                                                .id("btn-batch-clear-cache")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let ids: Vec<String> =
                                                        this.selected_browser_ids.iter().cloned().collect();
                                                    this.clear_browser_caches(ids, cx);
                                                }))
                                                .child(glass_btn("btn-batch-cache-in", "清缓存")),
                                        )
                                        .child(
                                            div()
                                                .id("btn-batch-recycle")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let ids: Vec<String> =
                                                        this.selected_browser_ids.iter().cloned().collect();
                                                    this.recycle_browsers(ids, window, cx);
                                                }))
                                                .child(danger_btn("btn-batch-rec-in", "批量回收")),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .px(px(16.))
                            .py(px(10.))
                            .bg(rgba(0xF1F5F9CC))
                            .border_b_1()
                            .border_color(theme::border_glass())
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::ink_secondary())
                            .child(div().w(px(18.)))
                            .child(div().w(px(48.)).child("序号"))
                            .child(div().flex_1().min_w(px(170.)).child("窗口名称 / 分组"))
                            .child(div().w(px(175.)).child("代理与出口 IP"))
                            .child(div().w(px(110.)).child("指纹内核"))
                            .child(div().w(px(90.)).flex().items_center().justify_center().child("状态"))
                            .child(div().w(px(360.)).flex().justify_end().child("操作")),
                    )
                    .child(table_body),
            );

        animated_page_enter("page-browsers", content)
    }
}
