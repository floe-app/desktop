//! Native visual primitives. Only the scene samples use the backdrop rasterizer.
use floe_core::Scene;
use gpui::{prelude::*, *};
use std::sync::Arc;

pub const SHELL: u32 = 0x101419;
pub const BAR: u32 = 0x151a20;
pub const PANEL: u32 = 0x1a2027;
pub const RAISED: u32 = 0x242c35;
pub const WELL: u32 = 0x0d1116;
pub const LINE: u32 = 0x323b45;
pub const TEXT: u32 = 0xedf1f4;
pub const MUTED: u32 = 0xa5b1bd;
pub const QUIET: u32 = 0x84929f;
pub const ACCENT: u32 = 0xa9e2d7;
pub const TINT: u32 = 0x253c3c;
pub const HOT: u32 = 0xffb39e;
pub const ON_ACCENT: u32 = 0x112826;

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
pub fn label(value: impl Into<SharedString>) -> Div {
    text(value, 14., TEXT, FontWeight::SEMIBOLD)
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
        .rounded(px(10.))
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
        .px(px(11.))
        .rounded(px(6.))
        .bg(rgb(RAISED))
        .border_color(rgb(LINE))
        .hover(|s| s.bg(rgb(0x303a44)))
        .active(|s| s.bg(rgb(WELL)))
        .child(text(name, 12., TEXT, FontWeight::MEDIUM))
}
/// Intentionally not focusable and has no listener. The nearby description explains why.
pub fn inactive(name: impl Into<SharedString>) -> Div {
    row()
        .justify_center()
        .h(px(32.))
        .px(px(11.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(BAR))
        .child(text(name, 12., QUIET, FontWeight::MEDIUM))
}

pub fn image(scene: &Scene, w: u32, h: u32) -> Arc<RenderImage> {
    from_rgba(floe_capture::backdrop(scene, w, h), w, h)
}
/// RenderImage uses BGRA bytes even though its frame container is named RgbaImage.
pub fn from_rgba(mut pixels: Vec<u8>, w: u32, h: u32) -> Arc<RenderImage> {
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    let frame =
        image::Frame::new(image::RgbaImage::from_raw(w, h, pixels).expect("complete BGRA image"));
    Arc::new(RenderImage::new([frame]))
}

#[derive(Clone, Copy)]
pub enum Icon {
    Logo,
    Monitor,
    Folder,
    Layers,
    Frame,
    Check,
    Export,
}

/// Small vector marks share a 24-unit grid; no symbol-font dependency.
pub fn icon(which: Icon, sz: f32, tint: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let point_at = |x: f32, y: f32| {
                b.origin + point(b.size.width * (x / 24.), b.size.height * (y / 24.))
            };
            let mut draw = |points: &[(f32, f32)], fill: bool| {
                let mut path = if fill {
                    PathBuilder::fill()
                } else {
                    PathBuilder::stroke(px(sz * 1.55 / 24.))
                };
                for (i, &(x, y)) in points.iter().enumerate() {
                    let p = point_at(x, y);
                    if i == 0 {
                        path.move_to(p)
                    } else {
                        path.line_to(p)
                    }
                }
                if fill {
                    path.close()
                }
                if let Ok(path) = path.build() {
                    w.paint_path(path, rgb(tint));
                }
            };
            match which {
                Icon::Logo => {
                    draw(&[(1., 9.), (13., 2.), (23., 6.), (11., 13.)], true);
                    draw(
                        &[
                            (1., 12.),
                            (11., 16.),
                            (22., 9.5),
                            (22., 13.),
                            (11., 19.5),
                            (1., 15.5),
                        ],
                        true,
                    );
                    draw(&[(1., 18.), (11., 22.), (19., 17.3), (11., 23.8)], true);
                }
                Icon::Monitor => {
                    draw(
                        &[(3., 4.), (21., 4.), (21., 16.), (3., 16.), (3., 4.)],
                        false,
                    );
                    draw(&[(12., 16.), (12., 20.)], false);
                    draw(&[(7., 20.), (17., 20.)], false);
                }
                Icon::Folder => draw(
                    &[
                        (2., 19.),
                        (2., 5.),
                        (9., 5.),
                        (11., 8.),
                        (22., 8.),
                        (22., 19.),
                        (2., 19.),
                    ],
                    false,
                ),
                Icon::Layers => {
                    draw(
                        &[(2., 9.), (12., 3.), (22., 9.), (12., 15.), (2., 9.)],
                        false,
                    );
                    draw(&[(2., 14.), (12., 20.), (22., 14.)], false);
                }
                Icon::Frame => {
                    for (x, y, dx, dy) in [
                        (3., 5., 1., 1.),
                        (21., 5., -1., 1.),
                        (3., 19., 1., -1.),
                        (21., 19., -1., -1.),
                    ] {
                        draw(&[(x + 5. * dx, y), (x, y), (x, y + 4. * dy)], false);
                    }
                }
                Icon::Check => draw(&[(4., 12.), (9.5, 17.), (21., 6.)], false),
                Icon::Export => {
                    draw(&[(4., 13.), (4., 20.), (20., 20.), (20., 13.)], false);
                    draw(&[(12., 15.), (12., 3.)], false);
                    draw(&[(7., 8.), (12., 3.), (17., 8.)], false);
                }
            }
        },
    )
    .size(px(sz))
    .flex_none()
}
