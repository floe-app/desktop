//! Shared type scale, inks and controls. The only artwork in the shell is the supplied mark.
use gpui::{prelude::*, *};
use std::sync::Arc;

pub const SHELL: u32 = 0x141519;
pub const PANEL: u32 = 0x1b1d22;
pub const RAISED: u32 = 0x292c34;
pub const WELL: u32 = 0x0f1014;
pub const LINE: u32 = 0x363942;
pub const TEXT: u32 = 0xf0f1f6;
pub const MUTED: u32 = 0xb6bac6;
pub const QUIET: u32 = 0x9298a8;
pub const BRAND: u32 = 0x0b6f7d;
pub const ACCENT: u32 = 0x7fd4e0;
pub const TINT: u32 = 0x162b30;
pub const HOT: u32 = 0xffa398;

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn text(value: impl Into<SharedString>, sz: f32, color: u32, weight: FontWeight) -> Div {
    div()
        .text_size(px(sz))
        .line_height(px((sz * 1.35).ceil()))
        .text_color(rgb(color))
        .font_weight(weight)
        .child(value.into())
}
pub fn body(value: impl Into<SharedString>) -> Div {
    text(value, 13., MUTED, FontWeight::NORMAL)
}
pub fn title(value: impl Into<SharedString>) -> Div {
    text(value, 25., TEXT, FontWeight::SEMIBOLD)
}
pub fn mono(value: impl Into<SharedString>, sz: f32, color: u32) -> Div {
    text(value, sz, color, FontWeight::NORMAL).font_family(if cfg!(windows) {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    })
}
pub fn rule() -> Div {
    div().h(px(1.)).w_full().bg(rgb(LINE)).flex_none()
}
pub fn dot(color: u32, sz: f32) -> Div {
    div().size(px(sz)).rounded_full().bg(rgb(color)).flex_none()
}
pub fn panel() -> Div {
    col()
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(8.))
        .overflow_hidden()
}
pub fn interactive(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(rgb(TEXT)))
}
pub fn button(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    let name = name.into();
    interactive(id, name.clone())
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(12.))
        .rounded(px(5.))
        .bg(rgb(RAISED))
        .border_color(rgb(LINE))
        .hover(|s| s.bg(rgb(0x343844)))
        .active(|s| s.bg(rgb(WELL)))
        .child(text(name, 13., TEXT, FontWeight::MEDIUM))
}
pub fn inactive(name: impl Into<SharedString>) -> Div {
    row()
        .justify_center()
        .h(px(32.))
        .px(px(12.))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(LINE))
        .child(text(name, 13., QUIET, FontWeight::MEDIUM))
}
/// RenderImage expects BGRA bytes in an RgbaImage container.
pub fn from_rgba(mut pixels: Vec<u8>, w: u32, h: u32) -> Arc<RenderImage> {
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    Arc::new(RenderImage::new([image::Frame::new(
        image::RgbaImage::from_raw(w, h, pixels).expect("complete image"),
    )]))
}
pub fn mark() -> Arc<RenderImage> {
    let image = image::load_from_memory_with_format(
        include_bytes!("../assets/floe-mark.png"),
        image::ImageFormat::Png,
    )
    .expect("bundled Floe mark")
    .thumbnail(96, 96)
    .into_rgba8();
    let (w, h) = image.dimensions();
    from_rgba(image.into_raw(), w, h)
}
#[derive(Clone, Copy)]
pub enum Icon {
    Monitor,
    Folder,
    Frame,
    Check,
    Export,
}
/// Utility glyphs share a 24-unit grid, independent of installed symbol fonts.
pub fn icon(which: Icon, sz: f32, tint: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let mut path = PathBuilder::stroke(px(sz * 1.5 / 24.));
            let mut line = |points: &[(f32, f32)]| {
                for (i, &(x, y)) in points.iter().enumerate() {
                    let p = b.origin + point(b.size.width * (x / 24.), b.size.height * (y / 24.));
                    if i == 0 {
                        path.move_to(p)
                    } else {
                        path.line_to(p)
                    }
                }
            };
            match which {
                Icon::Monitor => {
                    line(&[(2., 4.), (22., 4.), (22., 16.), (2., 16.), (2., 4.)]);
                    line(&[(12., 16.), (12., 20.)]);
                    line(&[(7., 20.), (17., 20.)]);
                }
                Icon::Folder => line(&[
                    (2., 19.),
                    (2., 5.),
                    (9., 5.),
                    (11., 8.),
                    (22., 8.),
                    (22., 19.),
                    (2., 19.),
                ]),
                Icon::Frame => {
                    for (x, y, dx, dy) in [
                        (3., 5., 1., 1.),
                        (21., 5., -1., 1.),
                        (3., 19., 1., -1.),
                        (21., 19., -1., -1.),
                    ] {
                        line(&[(x + 5. * dx, y), (x, y), (x, y + 4. * dy)])
                    }
                    line(&[(9., 12.), (15., 12.)]);
                    line(&[(12., 9.), (12., 15.)]);
                }
                Icon::Check => line(&[(4., 12.), (10., 17.), (21., 6.)]),
                Icon::Export => {
                    line(&[(4., 13.), (4., 20.), (20., 20.), (20., 13.)]);
                    line(&[(12., 15.), (12., 3.)]);
                    line(&[(7., 8.), (12., 3.), (17., 8.)]);
                }
            }
            if let Ok(p) = path.build() {
                w.paint_path(p, rgb(tint))
            }
        },
    )
    .size(px(sz))
    .flex_none()
}
