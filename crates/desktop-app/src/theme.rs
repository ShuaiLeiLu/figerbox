#![allow(dead_code)]
//! Glossy Liquid-Glass design tokens, specular surfaces, and 120 FPS GPUI motion helpers.

use gpui::{
    div, linear_color_stop, linear_gradient, point, pulsating_between, px, rgb, rgba, Animation,
    AnimationExt, BoxShadow, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
};
use std::time::Duration;

// ── Color Palette (Luminous Porcelain & Sapphire Glass) ─────────────────────

pub fn bg_canvas() -> Hsla {
    rgb(0xEEF3FA).into()
}
pub fn bg_sidebar() -> Hsla {
    rgba(0xF8FAFFEA).into()
}
pub fn bg_topbar() -> Hsla {
    rgba(0xFFFFFFDC).into()
}
pub fn surface_glass() -> Hsla {
    rgba(0xFFFFFFEC).into()
}
pub fn surface_glass_hover() -> Hsla {
    rgba(0xFFFFFFFA).into()
}
pub fn surface_subtle() -> Hsla {
    rgba(0xF1F5FBE6).into()
}
pub fn border_glass() -> Hsla {
    rgba(0xCBD5E199).into()
}
pub fn border_specular() -> Hsla {
    rgba(0xFFFFFFDD).into()
}
pub fn border_primary_soft() -> Hsla {
    rgba(0x3B82F644).into()
}

pub fn ink() -> Hsla {
    rgb(0x0F172A).into()
}
pub fn ink_secondary() -> Hsla {
    rgb(0x475569).into()
}
pub fn ink_muted() -> Hsla {
    rgb(0x64748B).into()
}

pub fn primary() -> Hsla {
    rgb(0x2563EB).into()
}
pub fn primary_bright() -> Hsla {
    rgb(0x0EA5E9).into()
}
pub fn primary_deep() -> Hsla {
    rgb(0x1D4ED8).into()
}
pub fn primary_soft() -> Hsla {
    rgba(0xEFF6FFEA).into()
}

pub fn success() -> Hsla {
    rgb(0x059669).into()
}
pub fn success_soft() -> Hsla {
    rgba(0xECFDF5F0).into()
}
pub fn warning() -> Hsla {
    rgb(0xD97706).into()
}
pub fn warning_soft() -> Hsla {
    rgba(0xFFFBEBF0).into()
}
pub fn danger() -> Hsla {
    rgb(0xDC2626).into()
}
pub fn danger_soft() -> Hsla {
    rgba(0xFEF2F2F0).into()
}
pub fn violet() -> Hsla {
    rgb(0x7C3AED).into()
}
pub fn violet_soft() -> Hsla {
    rgba(0xF5F3FFF0).into()
}

// ── Layered Elevation Shadows ───────────────────────────────────────────────

pub fn shadow_card() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x0F172A10).into(),
            offset: point(px(0.), px(6.)),
            blur_radius: px(20.),
            spread_radius: px(-4.),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x0F172A0A).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(3.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: rgba(0xFFFFFFCC).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

pub fn shadow_glow_primary() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x2563EB48).into(),
            offset: point(px(0.), px(6.)),
            blur_radius: px(16.),
            spread_radius: px(-3.),
            inset: false,
        },
        BoxShadow {
            color: rgba(0xFFFFFF55).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

pub fn shadow_modal() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x0F172A33).into(),
            offset: point(px(0.), px(24.)),
            blur_radius: px(56.),
            spread_radius: px(-8.),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x2563EB18).into(),
            offset: point(px(0.), px(4.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
            inset: false,
        },
        BoxShadow {
            color: rgba(0xFFFFFFDD).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        },
    ]
}

// ── Glossy Surfaces & Components ────────────────────────────────────────────

/// Ambient glossy window backdrop gradient (porcelain + sky sapphire tint).
pub fn ambient_canvas() -> Div {
    div().size_full().bg(linear_gradient(
        135.,
        linear_color_stop(rgb(0xEAF2FC), 0.0),
        linear_color_stop(rgb(0xF5F7FC), 1.0),
    ))
}

/// Elevated glossy glass card with subtle vertical sheen and luminous rim.
pub fn glass_card() -> Div {
    div()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0xFFFFFFFA), 0.0),
            linear_color_stop(rgba(0xF8FAFFF2), 1.0),
        ))
        .border_1()
        .border_color(border_glass())
        .rounded(px(14.))
        .shadow(shadow_card())
}

/// Vibrant glossy primary pill button with specular top highlight & hover sheen.
pub fn glossy_primary_btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> impl IntoElement {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(34.))
        .px(px(16.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .cursor_pointer()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(0x38BDF8), 0.0),
            linear_color_stop(rgb(0x2563EB), 1.0),
        ))
        .border_1()
        .border_color(rgba(0xBAE6FD88))
        .shadow(shadow_glow_primary())
        .text_color(rgb(0xFFFFFF))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .hover(|s| {
            s.bg(linear_gradient(
                180.,
                linear_color_stop(rgb(0x60C8FA), 0.0),
                linear_color_stop(rgb(0x1D4ED8), 1.0),
            ))
        })
        .active(|s| s.opacity(0.88))
        .child(label)
}

/// Pearl glass secondary button with subtle border and specular hover lift.
pub fn glass_btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> impl IntoElement {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(34.))
        .px(px(14.))
        .rounded(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .cursor_pointer()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0xFFFFFFFA), 0.0),
            linear_color_stop(rgba(0xF1F5F9F0), 1.0),
        ))
        .border_1()
        .border_color(border_glass())
        .text_color(ink())
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .hover(|s| {
            s.bg(surface_glass_hover())
                .border_color(rgba(0x3B82F677))
                .text_color(primary())
        })
        .active(|s| s.opacity(0.85))
        .child(label)
}

/// Compact glossy danger button.
pub fn danger_btn(id: impl Into<ElementId>, label: impl Into<SharedString>) -> impl IntoElement {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(32.))
        .px(px(13.))
        .rounded(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .cursor_pointer()
        .bg(danger_soft())
        .border_1()
        .border_color(rgba(0xDC262640))
        .text_color(danger())
        .text_size(px(12.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .hover(|s| s.bg(rgba(0xFEE2E2FF)).border_color(rgba(0xDC262677)))
        .active(|s| s.opacity(0.86))
        .child(label)
}

/// Status badge pill.
/// - Pass `pulse_id: Some(...)` ONLY for genuinely transient loading/busy work
///   (e.g. launching a window, downloading, active AI turn) so idle screens consume 0% GPU/CPU.
/// - Use `live_pill` for static online/running indicators with a crisp luminous halo dot.
pub fn status_pill(
    label: impl Into<SharedString>,
    fg: Hsla,
    bg: Hsla,
    pulse_id: Option<ElementId>,
) -> Div {
    let mut pill = div()
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(fg.opacity(0.24))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(fg);

    if let Some(pid) = pulse_id {
        let dot = div()
            .w(px(7.))
            .h(px(7.))
            .rounded_full()
            .bg(fg)
            .with_animation(
                pid,
                Animation::new(Duration::from_millis(1200))
                    .repeat()
                    .with_easing(pulsating_between(0.32, 1.0)),
                |el, delta| el.opacity(delta),
            );
        pill = pill.child(dot);
    }

    pill.child(label.into())
}

/// Zero-redraw static glossy status badge with a luminous double-ring dot (0% idle GPU).
pub fn live_pill(label: impl Into<SharedString>, fg: Hsla, bg: Hsla) -> Div {
    div()
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(fg.opacity(0.24))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(
            div()
                .w(px(9.))
                .h(px(9.))
                .rounded_full()
                .bg(fg.opacity(0.22))
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(5.)).h(px(5.)).rounded_full().bg(fg)),
        )
        .child(label.into())
}

/// Smooth GPU-accelerated page enter animation (ease-out quintic fade + subtle rise).
pub fn animated_page_enter(id: impl Into<ElementId>, content: Div) -> impl IntoElement {
    content.with_animation(
        id,
        Animation::new(Duration::from_millis(240)).with_easing(gpui::ease_out_quint()),
        |el, delta| {
            let offset_y = (1.0 - delta) * 10.0;
            el.opacity(0.25 + delta * 0.75).mt(px(offset_y))
        },
    )
}

/// Smooth glossy KPI stat card with top accent shine bar.
pub fn kpi_card(
    title: impl Into<SharedString>,
    value: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    accent: Hsla,
) -> Div {
    glass_card()
        .flex_1()
        .min_w(px(180.))
        .p(px(18.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .overflow_hidden()
        .child(
            // Subtle glossy accent bar at top
            div()
                .w(px(36.))
                .h(px(4.))
                .rounded_full()
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(accent, 0.0),
                    linear_color_stop(accent.opacity(0.35), 1.0),
                )),
        )
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(ink_secondary())
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(28.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(ink())
                .child(value.into()),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(ink_muted())
                .child(subtitle.into()),
        )
}

/// Section header with title + description + right-side actions slot.
pub fn page_header(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(20.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(ink())
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(ink_muted())
                .child(subtitle.into()),
        )
}

/// Subtle glass divider line.
pub fn hairline() -> Div {
    div().w_full().h(px(1.)).bg(rgba(0xCBD5E166))
}
