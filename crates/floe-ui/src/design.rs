//! Shared type scale and inks, and the graphite and teal theme that GPUI Kit components draw with.
//! The only artwork in the shell is the supplied mark.
use gpui::{
    component::{Theme, ThemeMode},
    prelude::*,
    *,
};
use std::sync::Arc;

// Graphite: neutral, near-black greys with almost no hue, so recordings and the teal
// brand carry the colour. Depth comes from lightness steps, not heavy borders.
pub const WELL: u32 = 0x0e0f10;
pub const SHELL: u32 = 0x161718;
pub const PANEL: u32 = 0x1e1f21;
pub const RAISED: u32 = 0x2a2b2e;
pub const LINE: u32 = 0x2d2e31;
pub const TEXT: u32 = 0xedeeef;
pub const MUTED: u32 = 0xa9abaf;
pub const QUIET: u32 = 0x8b8d92;
pub const BRAND: u32 = 0x0b6f7d;
pub const ACCENT: u32 = 0x7fd4e0;
pub const TINT: u32 = 0x182a2d;
pub const HOT: u32 = 0xffa398;
/// Corner radii: controls, then panels and dialogs.
pub const RADIUS: f32 = 7.;
pub const RADIUS_LG: f32 = 10.;
const BRAND_HOVER: u32 = 0x0e8495;
const BRAND_ACTIVE: u32 = 0x095d69;
const RAISED_HOVER: u32 = 0x343538;
const HOT_HOVER: u32 = 0xffbbb2;
const HOT_ACTIVE: u32 = 0xff8b7d;

/// Dark graphite GPUI Kit theme with the teal Floe accent. Call once after `gpui::init`.
pub fn install_theme(font: &'static str, cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    // A second update: switching mode reloads the stock colours.
    Theme::update(cx, |t| {
        let c = |v: u32| -> Hsla { rgb(v).into() };
        t.font_family = font.into();
        t.radius = px(RADIUS);
        t.radius_lg = px(RADIUS_LG);
        let k = &mut t.colors;
        k.background = c(SHELL);
        k.foreground = c(TEXT);
        k.border = c(LINE);
        k.input = c(LINE);
        k.ring = c(ACCENT);
        k.caret = c(ACCENT);
        k.selection = c(TINT);
        k.link = c(ACCENT);
        k.link_hover = c(TEXT);
        k.link_active = c(ACCENT);
        k.muted = c(PANEL);
        k.muted_foreground = c(QUIET);
        k.accent = c(RAISED);
        k.accent_foreground = c(TEXT);
        k.popover = c(PANEL);
        k.popover_foreground = c(TEXT);
        k.overlay = hsla(0., 0., 0., 0.55);
        k.title_bar = c(SHELL);
        k.title_bar_border = c(LINE);
        k.status_bar = c(PANEL);
        k.status_bar_border = c(LINE);
        k.list = c(PANEL);
        k.list_hover = c(RAISED);
        k.list_active = c(TINT);
        k.list_active_border = c(ACCENT);
        k.list_highlight_foreground = c(ACCENT);
        k.switch = c(LINE);
        k.switch_thumb = c(TEXT);
        k.slider_bar = c(BRAND);
        k.slider_thumb = c(TEXT);
        k.progress_bar = c(ACCENT);
        k.scrollbar = c(SHELL);
        k.scrollbar_thumb = c(LINE);
        k.scrollbar_thumb_hover = c(QUIET);
        for (fill, hover, active, ink) in [
            (
                &mut k.primary,
                &mut k.primary_hover,
                &mut k.primary_active,
                &mut k.primary_foreground,
            ),
            (
                &mut k.button_primary,
                &mut k.button_primary_hover,
                &mut k.button_primary_active,
                &mut k.button_primary_foreground,
            ),
        ] {
            (*fill, *hover, *active, *ink) = (c(BRAND), c(BRAND_HOVER), c(BRAND_ACTIVE), c(TEXT));
        }
        for (fill, hover, active, ink) in [
            (
                &mut k.secondary,
                &mut k.secondary_hover,
                &mut k.secondary_active,
                &mut k.secondary_foreground,
            ),
            (
                &mut k.button,
                &mut k.button_hover,
                &mut k.button_active,
                &mut k.button_foreground,
            ),
            (
                &mut k.button_secondary,
                &mut k.button_secondary_hover,
                &mut k.button_secondary_active,
                &mut k.button_secondary_foreground,
            ),
        ] {
            (*fill, *hover, *active, *ink) = (c(RAISED), c(RAISED_HOVER), c(WELL), c(TEXT));
        }
        for (fill, hover, active, ink) in [
            (
                &mut k.danger,
                &mut k.danger_hover,
                &mut k.danger_active,
                &mut k.danger_foreground,
            ),
            (
                &mut k.button_danger,
                &mut k.button_danger_hover,
                &mut k.button_danger_active,
                &mut k.button_danger_foreground,
            ),
        ] {
            (*fill, *hover, *active, *ink) = (c(HOT), c(HOT_HOVER), c(HOT_ACTIVE), c(WELL));
        }
    });
}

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
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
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
