//! Floe's visual vocabulary: flat ink controls, one glacial accent and dither only on art.
use floe_core::Scene;
use gpui::{prelude::*, *};
use std::sync::Arc;
pub const INK: u32 = 0x10191c;
pub const PANEL: u32 = 0x192529;
pub const LINE: u32 = 0x344447;
pub const PAPER: u32 = 0xf0f3eb;
pub const MUTED: u32 = 0xaabcd0;
pub const ICE: u32 = 0xbcead8;
pub const HOT: u32 = 0xffb49d;
pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn typo(value: impl Into<SharedString>, sz: f32, color: u32, weight: FontWeight) -> Div {
    div()
        .text_size(px(sz))
        .text_color(rgb(color))
        .font_weight(weight)
        .child(value.into())
}
pub fn cap(value: impl Into<SharedString>) -> Div {
    typo(value, 11., MUTED, FontWeight::SEMIBOLD)
}
pub fn rule() -> Div {
    div().h(px(1.)).w_full().bg(rgb(LINE)).flex_none()
}
pub fn button(id: impl Into<ElementId>, label: &str, fill: u32, fg: u32) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .role(Role::Button)
        .aria_label(label.to_owned())
        .flex()
        .items_center()
        .justify_center()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(fill))
        .text_color(rgb(fg))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(move |s| s.border_color(rgb(ICE)))
        .focus_visible(|s| s.border_color(rgb(PAPER)))
        .child(label.to_owned())
}
pub fn image(scene: &Scene, w: u32, h: u32) -> Arc<RenderImage> {
    from_rgba(floe_capture::backdrop(scene, w, h), w, h)
}
/// RenderImage uses BGRA bytes even though the frame container is named RgbaImage.
pub fn from_rgba(mut pixels: Vec<u8>, w: u32, h: u32) -> Arc<RenderImage> {
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    let frame =
        image::Frame::new(image::RgbaImage::from_raw(w, h, pixels).expect("complete BGRA image"));
    Arc::new(RenderImage::new([frame]))
}
pub fn mark() -> Div {
    let mut g = col().gap(px(2.));
    for line in [0b00111, 0b01111, 0b11110, 0b11100, 0b11000] {
        let mut r = row().gap(px(2.));
        for i in (0..5).rev() {
            let on = (line >> i) & 1 != 0;
            r = r.child(div().size(px(4.)).bg(rgb(if on { ICE } else { INK })));
        }
        g = g.child(r);
    }
    g
}

/// No mouse listener or tab stop for a command that cannot run.
pub fn inactive(label: &str) -> Div {
    div()
        .flex()
        .justify_center()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(LINE))
        .text_color(rgb(MUTED))
        .text_sm()
        .child(label.to_owned())
}
