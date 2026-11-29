//! The Floe design system: semantic tokens for colour, type, spacing, size, radius,
//! elevation and motion, plus the GPUI Kit theme built from them.
//!
//! View code reads every colour, size and duration from this module. Raw hex values
//! appear here and nowhere else.
// Some tokens are adopted by the views in later steps of the redesign.
#![allow(dead_code)]
pub use gpui::assets::IconName;
use gpui::{
    component::{Icon, Sizable, Theme, ThemeMode},
    prelude::*,
    *,
};
use std::{sync::Arc, time::Duration};

// ---------------------------------------------------------------------------
// Colour
// ---------------------------------------------------------------------------

/// Semantic colours. Near-black neutrals with a slight cool tint keep recordings
/// the most colourful thing on screen; depth comes from small lightness steps and
/// low-alpha hairlines rather than shadows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Window background and the editor canvas surround.
    App,
    /// Top bars, sidebars and the timeline.
    Surface,
    /// Cards, inspector groups and popovers.
    Elevated,
    /// Inputs, segmented controls and idle buttons.
    Raised,
    /// Hover on raised elements.
    Hover,
    /// Dividers and panel edges.
    BorderSubtle,
    /// Inputs and focused groups.
    BorderStrong,
    /// Main text.
    Text,
    /// Labels and secondary values.
    TextSecondary,
    /// Hints, disabled text and tick labels. Never body text.
    TextTertiary,
    /// The one brand colour: primary action, focus, selection, playhead, active zoom.
    Accent,
    AccentHover,
    AccentPressed,
    /// Accent at low alpha for selections and inactive zoom segments.
    AccentSubtle,
    /// Text and icons drawn on an accent fill.
    OnAccent,
    /// Recording state and Stop only.
    Record,
    /// Record at low alpha, behind the Stop control.
    RecordSubtle,
    Danger,
    Warning,
    Success,
    /// Dims content behind dialogs.
    Scrim,
}

const fn rgba8(hex: u32, alpha: f32) -> (u32, f32) {
    (hex, alpha)
}

impl Tone {
    /// The token as `(0xRRGGBB, alpha)`.
    pub const fn value(self) -> (u32, f32) {
        match self {
            Tone::App => rgba8(0x09090b, 1.),
            Tone::Surface => rgba8(0x0f0f12, 1.),
            Tone::Elevated => rgba8(0x16161a, 1.),
            Tone::Raised => rgba8(0x1d1d22, 1.),
            Tone::Hover => rgba8(0x26262c, 1.),
            Tone::BorderSubtle => rgba8(0xffffff, 0.06),
            Tone::BorderStrong => rgba8(0xffffff, 0.11),
            Tone::Text => rgba8(0xededf0, 1.),
            Tone::TextSecondary => rgba8(0xa0a0ab, 1.),
            Tone::TextTertiary => rgba8(0x76767f, 1.),
            Tone::Accent => rgba8(0x4fd1c5, 1.),
            Tone::AccentHover => rgba8(0x6cdcd1, 1.),
            Tone::AccentPressed => rgba8(0x3bb8ad, 1.),
            Tone::AccentSubtle => rgba8(0x4fd1c5, 0.14),
            Tone::OnAccent => rgba8(0x06201d, 1.),
            Tone::Record => rgba8(0xff453a, 1.),
            Tone::RecordSubtle => rgba8(0xff453a, 0.14),
            Tone::Danger => rgba8(0xf2726a, 1.),
            Tone::Warning => rgba8(0xe5b567, 1.),
            Tone::Success => rgba8(0x6fcf97, 1.),
            Tone::Scrim => rgba8(0x000000, 0.6),
        }
    }

    pub fn hsla(self) -> Hsla {
        let (hex, alpha) = self.value();
        let mut c: Hsla = rgb(hex).into();
        c.a = alpha;
        c
    }

    /// The same colour at a different alpha.
    pub fn alpha(self, alpha: f32) -> Hsla {
        let mut c = self.hsla();
        c.a = alpha;
        c
    }
}

impl From<Tone> for Hsla {
    fn from(t: Tone) -> Self {
        t.hsla()
    }
}

impl From<Tone> for Fill {
    fn from(t: Tone) -> Self {
        t.hsla().into()
    }
}

// ---------------------------------------------------------------------------
// Type, spacing, size, radius, elevation, motion
// ---------------------------------------------------------------------------

/// Fixed type scale in pixels. 13 px is the default UI size.
pub mod font {
    pub const XS: f32 = 11.;
    pub const SM: f32 = 12.;
    pub const MD: f32 = 13.;
    pub const LG: f32 = 15.;
    pub const XL: f32 = 18.;
    pub const XXL: f32 = 24.;
}

/// The 4 px spacing grid.
pub mod space {
    pub const S1: f32 = 4.;
    pub const S2: f32 = 8.;
    pub const S3: f32 = 12.;
    pub const S4: f32 = 16.;
    pub const S5: f32 = 20.;
    pub const S6: f32 = 24.;
    pub const S8: f32 = 32.;
}

/// Control heights and fixed chrome sizes.
pub mod size {
    /// Toolbars and dense rows.
    pub const CONTROL_SM: f32 = 28.;
    /// Default control.
    pub const CONTROL: f32 = 32.;
    /// Primary call to action.
    pub const CONTROL_LG: f32 = 40.;
    /// Height of the top bar in both modes.
    pub const TOP_BAR: f32 = 48.;
    /// Inspector width in the editor.
    pub const INSPECTOR: f32 = 300.;
    /// Default icon size and the size used in dense rows.
    pub const ICON: f32 = 16.;
    pub const ICON_SM: f32 = 14.;
}

/// Corner radii: controls, panels and cards, the preview canvas.
pub mod radius {
    pub const CONTROL: f32 = 6.;
    pub const PANEL: f32 = 10.;
    pub const CANVAS: f32 = 14.;
}

/// Motion durations. Hover and state changes are fast; panels and views a little
/// slower. Enter with ease-out, leave with ease-in, never bounce in chrome.
pub mod motion {
    use super::Duration;
    pub const FAST: Duration = Duration::from_millis(140);
    pub const PANEL: Duration = Duration::from_millis(200);
    pub const VIEW: Duration = Duration::from_millis(220);
    /// One breath of the recording mark.
    pub const PULSE: Duration = Duration::from_millis(1600);
    /// Cap for the only looping animation, so recording never repaints at display rate.
    pub const PULSE_FPS: f32 = 20.;

    /// Cubic ease-out for elements entering.
    pub fn ease_out(t: f32) -> f32 {
        1. - (1. - t).powi(3)
    }
    /// Cubic ease-in for elements leaving.
    pub fn ease_in(t: f32) -> f32 {
        t * t * t
    }
}

/// Soft, large-radius shadow for floating layers and the preview frame only.
pub fn float_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: hsla(0., 0., 0., 0.45),
            offset: point(px(0.), px(18.)),
            blur_radius: px(48.),
            spread_radius: px(-8.),
            inset: false,
        },
        BoxShadow {
            color: hsla(0., 0., 0., 0.35),
            offset: point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        },
    ]
}

/// Monospace face for timecodes. All three have tabular figures by design.
pub fn mono_font() -> &'static str {
    if cfg!(windows) {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

// ---------------------------------------------------------------------------
// GPUI Kit theme
// ---------------------------------------------------------------------------

/// Maps every GPUI Kit colour to a Floe token. Call once after `gpui::init`.
pub fn install_theme(font: &'static str, cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    // A second update: switching mode reloads the stock colours.
    Theme::update(cx, |t| {
        use Tone::*;
        let c = |tone: Tone| -> Hsla { tone.hsla() };
        t.font_family = font.into();
        t.font_size = px(font::MD);
        t.mono_font_family = mono_font().into();
        t.mono_font_size = px(font::SM);
        t.radius = px(radius::CONTROL);
        t.radius_lg = px(radius::PANEL);
        t.shadow = false;
        let k = &mut t.colors;
        k.background = c(App);
        k.foreground = c(Text);
        k.border = c(BorderSubtle);
        k.input = c(BorderStrong);
        k.ring = c(Accent);
        k.caret = c(Accent);
        k.selection = c(AccentSubtle);
        k.link = c(Accent);
        k.link_hover = c(AccentHover);
        k.link_active = c(AccentPressed);
        k.muted = c(Raised);
        k.muted_foreground = c(TextSecondary);
        k.accent = c(Hover);
        k.accent_foreground = c(Text);
        k.popover = c(Elevated);
        k.popover_foreground = c(Text);
        k.overlay = c(Scrim);
        k.window_border = c(BorderSubtle);
        k.title_bar = c(Surface);
        k.title_bar_border = c(BorderSubtle);
        k.status_bar = c(Surface);
        k.status_bar_border = c(BorderSubtle);
        k.sidebar = c(Surface);
        k.sidebar_border = c(BorderSubtle);
        k.sidebar_foreground = c(Text);
        k.sidebar_accent = c(Raised);
        k.sidebar_accent_foreground = c(Text);
        k.sidebar_primary = c(Accent);
        k.sidebar_primary_foreground = c(OnAccent);
        k.group_box = c(Elevated);
        k.group_box_foreground = c(Text);
        k.list = c(Elevated);
        k.list_even = c(Elevated);
        k.list_head = c(Surface);
        k.list_hover = c(Hover);
        k.list_active = c(AccentSubtle);
        k.list_active_border = c(Accent);
        k.list_highlight_foreground = c(Accent);
        k.table = c(Elevated);
        k.table_even = c(Elevated);
        k.table_head = c(Surface);
        k.table_head_foreground = c(TextSecondary);
        k.table_hover = c(Hover);
        k.table_active = c(AccentSubtle);
        k.table_active_border = c(Accent);
        k.table_row_border = c(BorderSubtle);
        k.tab = c(Surface);
        k.tab_active = c(Raised);
        k.tab_active_foreground = c(Text);
        k.tab_foreground = c(TextSecondary);
        k.tab_bar = c(Surface);
        k.tab_bar_segmented = c(Raised);
        k.switch = c(Hover);
        k.switch_thumb = c(Text);
        k.slider_bar = c(Accent);
        k.slider_thumb = c(Text);
        k.progress_bar = c(Accent);
        k.skeleton = c(Raised);
        k.scrollbar = c(Surface);
        k.scrollbar_thumb = c(Hover);
        k.scrollbar_thumb_hover = c(TextTertiary);
        k.drag_border = c(Accent);
        k.drop_target = c(AccentSubtle);
        k.description_list_label = c(Surface);
        k.description_list_label_foreground = c(TextSecondary);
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
            (*fill, *hover, *active, *ink) =
                (c(Accent), c(AccentHover), c(AccentPressed), c(OnAccent));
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
            (*fill, *hover, *active, *ink) = (c(Raised), c(Hover), c(Elevated), c(Text));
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
            (*fill, *hover, *active, *ink) = (c(RecordSubtle), c(Hover), c(Raised), c(Text));
        }
        // Info, success and warning buttons are not used; keep them quiet and on-palette.
        for (fill, hover, active, ink) in [
            (
                &mut k.info,
                &mut k.info_hover,
                &mut k.info_active,
                &mut k.info_foreground,
            ),
            (
                &mut k.button_info,
                &mut k.button_info_hover,
                &mut k.button_info_active,
                &mut k.button_info_foreground,
            ),
            (
                &mut k.success,
                &mut k.success_hover,
                &mut k.success_active,
                &mut k.success_foreground,
            ),
            (
                &mut k.button_success,
                &mut k.button_success_hover,
                &mut k.button_success_active,
                &mut k.button_success_foreground,
            ),
            (
                &mut k.warning,
                &mut k.warning_hover,
                &mut k.warning_active,
                &mut k.warning_foreground,
            ),
            (
                &mut k.button_warning,
                &mut k.button_warning_hover,
                &mut k.button_warning_active,
                &mut k.button_warning_foreground,
            ),
        ] {
            (*fill, *hover, *active, *ink) = (c(Raised), c(Hover), c(Elevated), c(Text));
        }
        k.red = c(Danger);
        k.green = c(Success);
        k.yellow = c(Warning);
        k.cyan = c(Accent);
        k.blue = c(Accent);
        k.magenta = c(Accent);
        for chart in [
            &mut k.chart_1,
            &mut k.chart_2,
            &mut k.chart_3,
            &mut k.chart_4,
            &mut k.chart_5,
        ] {
            *chart = c(Accent);
        }
    });
}

// ---------------------------------------------------------------------------
// Layout and text helpers
// ---------------------------------------------------------------------------

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
/// Text at a size from [`font`] in a [`Tone`].
pub fn text(value: impl Into<SharedString>, sz: f32, tone: Tone, weight: FontWeight) -> Div {
    div()
        .text_size(px(sz))
        .line_height(px((sz * 1.4).round()))
        .text_color(tone)
        .font_weight(weight)
        .child(value.into())
}
/// 13 px secondary text.
pub fn label(value: impl Into<SharedString>) -> Div {
    text(value, font::MD, Tone::TextSecondary, FontWeight::NORMAL)
}
/// 13 px primary text.
pub fn body(value: impl Into<SharedString>) -> Div {
    text(value, font::MD, Tone::Text, FontWeight::NORMAL)
}
/// Medium-weight primary text for headings inside panels.
pub fn heading(value: impl Into<SharedString>, sz: f32) -> Div {
    text(value, sz, Tone::Text, FontWeight::MEDIUM)
}
/// Monospaced figures that do not jitter as they change.
pub fn mono(value: impl Into<SharedString>, sz: f32, tone: Tone) -> Div {
    text(value, sz, tone, FontWeight::NORMAL).font_family(mono_font())
}
/// A one-pixel hairline.
pub fn rule() -> Div {
    div().h(px(1.)).w_full().bg(Tone::BorderSubtle).flex_none()
}
/// A Lucide icon from the GPUI Kit catalog at a size from [`size`].
pub fn icon(name: IconName, sz: f32, tone: Tone) -> Icon {
    Icon::new(name).with_size(px(sz)).text_color(tone)
}
/// A small filled circle, used only for the recording mark.
pub fn dot(tone: Tone, sz: f32) -> Div {
    div().size(px(sz)).rounded_full().bg(tone).flex_none()
}
/// An elevated card with a hairline edge.
pub fn panel() -> Div {
    col()
        .bg(Tone::Elevated)
        .border_1()
        .border_color(Tone::BorderSubtle)
        .rounded(px(radius::PANEL))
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

#[cfg(test)]
mod tests {
    use super::Tone;

    /// WCAG 2.x relative luminance of an sRGB colour, composited over `bg` if translucent.
    fn luminance(hex: u32) -> f64 {
        let channel = |shift: u32| {
            let v = ((hex >> shift) & 0xff) as f64 / 255.;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    fn contrast(fg: Tone, bg: Tone) -> f64 {
        let (a, b) = (luminance(fg.value().0), luminance(bg.value().0));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_tokens_meet_wcag_aa_on_every_surface() {
        for bg in [
            Tone::App,
            Tone::Surface,
            Tone::Elevated,
            Tone::Raised,
            Tone::Hover,
        ] {
            assert!(contrast(Tone::Text, bg) >= 4.5, "text on {bg:?}");
            assert!(
                contrast(Tone::TextSecondary, bg) >= 4.5,
                "secondary on {bg:?}: {:.2}",
                contrast(Tone::TextSecondary, bg)
            );
            // Tertiary is for hints and tick labels: the large-text / icon threshold.
            assert!(contrast(Tone::TextTertiary, bg) >= 3., "tertiary on {bg:?}");
            assert!(contrast(Tone::Accent, bg) >= 3., "accent on {bg:?}");
            assert!(contrast(Tone::Record, bg) >= 3., "record on {bg:?}");
        }
        assert!(contrast(Tone::OnAccent, Tone::Accent) >= 4.5);
        assert!(contrast(Tone::OnAccent, Tone::AccentPressed) >= 4.5);
    }

    #[test]
    fn opaque_tokens_step_up_in_lightness() {
        let steps = [
            Tone::App,
            Tone::Surface,
            Tone::Elevated,
            Tone::Raised,
            Tone::Hover,
        ];
        for pair in steps.windows(2) {
            assert!(luminance(pair[0].value().0) < luminance(pair[1].value().0));
        }
    }
}
