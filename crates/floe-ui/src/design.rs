//! Floe's design tokens and the GPUI Kit theme built from them.
//!
//! Raw colour values and sizes live in this module and nowhere else. Views use the
//! tokens through the components in `ui.rs`.
use gpui::{
    component::{Theme, ThemeMode},
    *,
};

// ---------------------------------------------------------------------------
// Colour
// ---------------------------------------------------------------------------

/// Semantic colours for the dark studio. Neutrals carry no hue, so a recorded frame
/// is the most colourful thing in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The window behind the panels: the top bar, the stage around the frame and the
    /// timeline. The darkest surface.
    Canvas,
    /// The take list and inspector panels, toasts' ground and dialogs.
    Surface,
    /// Hover fill on rows and quiet buttons; pressed fill on raised buttons.
    Hover,
    /// Secondary buttons, keycaps, slider bars and switches that are off; the pressed
    /// fill of quiet buttons.
    Raised,
    /// Hover fill on raised buttons and the scrollbar thumb.
    RaisedHover,
    /// Menus and tooltips, which float above the window.
    Overlay,
    /// Hairlines between regions.
    Border,
    /// Edges of inputs and select boxes.
    BorderStrong,
    /// Primary text.
    Text,
    /// Secondary text: facts, durations, hints and notes.
    TextMuted,
    /// The one accent: the primary button, keyboard focus, switches that are on and
    /// the icon of the inspector page on screen.
    Accent,
    AccentHover,
    AccentPressed,
    /// Text selection and drop targets.
    AccentSubtle,
    /// The fill of what is chosen in a list: the selected take. The accent, faint, so
    /// the chosen row still reads as a row.
    Selected,
    /// Text on an accent fill.
    OnAccent,
    /// A live recording: its mark and elapsed time, and the mark on Record. Nothing
    /// else is red.
    Record,
    /// Record's fill: a dark red tint, so the button reads as the one that records
    /// while Export stays the one accent fill.
    RecordButton,
    RecordButtonHover,
    RecordButtonPressed,
    /// Stop while recording: solid red, the strongest thing in the window.
    Stop,
    StopHover,
    StopPressed,
    /// Text and the mark on Stop.
    OnStop,
    /// Errors in toasts and Settings.
    Danger,
    /// Warnings in toasts, such as a take below its target rate.
    Warning,
    /// Dims the window behind a dialog.
    Scrim,
    /// The take's clip on the timeline: the one warm colour, so the kept span reads
    /// apart from the zooms laid under it.
    Clip,
    ClipHover,
    /// Text and icons on a clip.
    OnClip,
    /// A zoom block on the timeline: the accent, a step darker so the brighter
    /// accent is left for hover and focus.
    Zoom,
    ZoomHover,
}

impl Tone {
    /// The token as `(0xRRGGBB, alpha)`.
    pub const fn value(self) -> (u32, f32) {
        match self {
            Tone::Canvas => (0x0e0e10, 1.),
            Tone::Surface => (0x17171a, 1.),
            Tone::Hover => (0x1f1f23, 1.),
            Tone::Raised => (0x28282c, 1.),
            Tone::RaisedHover => (0x313136, 1.),
            Tone::Overlay => (0x222226, 1.),
            Tone::Border => (0xffffff, 0.08),
            Tone::BorderStrong => (0xffffff, 0.14),
            Tone::Text => (0xededef, 1.),
            Tone::TextMuted => (0xa3a3ab, 1.),
            Tone::Accent => (0x4fd1c5, 1.),
            Tone::AccentHover => (0x6cdcd1, 1.),
            Tone::AccentPressed => (0x3bb8ad, 1.),
            Tone::AccentSubtle => (0x4fd1c5, 0.18),
            Tone::Selected => (0x4fd1c5, 0.16),
            Tone::OnAccent => (0x06201d, 1.),
            Tone::Record => (0xff453a, 1.),
            Tone::RecordButton => (0x3a1c1b, 1.),
            Tone::RecordButtonHover => (0x452120, 1.),
            Tone::RecordButtonPressed => (0x2e1716, 1.),
            Tone::Stop => (0xd7322a, 1.),
            Tone::StopHover => (0xc92f27, 1.),
            Tone::StopPressed => (0xb82a22, 1.),
            Tone::OnStop => (0xffffff, 1.),
            Tone::Danger => (0xf2726a, 1.),
            Tone::Warning => (0xe5b567, 1.),
            Tone::Scrim => (0x000000, 0.6),
            Tone::Clip => (0xe0a33e, 1.),
            Tone::ClipHover => (0xebb75f, 1.),
            Tone::OnClip => (0x2a1c06, 1.),
            Tone::Zoom => (0x2aa197, 1.),
            Tone::ZoomHover => (0x45c2b6, 1.),
        }
    }

    pub fn hsla(self) -> Hsla {
        let (hex, alpha) = self.value();
        let mut c: Hsla = rgb(hex).into();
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
// Type, spacing, size and radius
// ---------------------------------------------------------------------------

/// Type sizes in pixels.
pub mod font {
    /// Everything that is not a note.
    pub const BODY: f32 = 13.;
    /// Notes and the take list heading.
    pub const SMALL: f32 = 12.;
    /// Line height as a multiple of the size, rounded to whole pixels.
    pub const LEADING: f32 = 1.4;
}

/// Spacing steps in pixels.
pub mod space {
    pub const XXS: f32 = 2.;
    pub const XS: f32 = 4.;
    pub const S: f32 = 8.;
    pub const M: f32 = 12.;
    pub const L: f32 = 16.;
}

/// How strongly a control is drawn in a passing state, as a share of its normal look.
pub mod opacity {
    /// A control that cannot be used now. WCAG exempts it from contrast minimums.
    pub const DISABLED: f32 = 0.5;
    /// A control whose work is under way, such as Saving…: it cannot be pressed
    /// again, but it is not unavailable, so it stays nearly at full strength.
    pub const BUSY: f32 = 0.8;
}

/// Fixed sizes of chrome and controls in pixels.
pub mod size {
    use super::space;
    pub const TOP_BAR: f32 = 48.;
    /// Height of a button, and the side of an icon button.
    pub const CONTROL: f32 = 32.;
    /// The side of a small icon button, such as a toast's close button.
    pub const CONTROL_SMALL: f32 = 24.;
    /// An icon in a button.
    pub const ICON: f32 = 16.;
    /// An icon in a small icon button.
    pub const ICON_SMALL: f32 = 14.;
    /// Height of a slider's hit area. Its bar is thinner; the area around it is what
    /// the pointer can catch.
    pub const SLIDER: f32 = 20.;
    /// The bar a slider's thumb runs along.
    pub const SLIDER_BAR: f32 = 4.;
    /// A slider's thumb, and a switch's.
    pub const THUMB: f32 = 14.;
    /// A hairline edge, such as the one around a switch's track.
    pub const HAIRLINE: f32 = 1.;
    /// A switch's track: the thumb with 2 px around it, and room for the thumb to
    /// travel its own width between off and on.
    pub const SWITCH_W: f32 = 2. * THUMB + 2. * space::XXS;
    pub const SWITCH_H: f32 = THUMB + 2. * space::XXS;
    /// Width of the take list panel beside the frame.
    pub const SIDEBAR: f32 = 240.;
    /// Export progress in its toast.
    pub const PROGRESS: f32 = 160.;
    /// Widest a toast grows before its message wraps.
    pub const TOAST: f32 = 480.;
    /// Widest the frame area's explanation of a missing requirement grows before it
    /// wraps: about 60 characters of body text, a comfortable line to read.
    pub const NOTICE: f32 = 400.;
    /// Width of the inspector panel, without its rail.
    pub const INSPECTOR: f32 = 272.;
    /// Width of the rail on the left of the inspector: one `CONTROL` square, sitting
    /// directly on the canvas with `space::S` gaps to the frame and inspector.
    pub const RAIL: f32 = CONTROL;
    /// One background swatch in the inspector.
    pub const SWATCH: f32 = 40.;
    /// Height of the 2D target aim pad for manual zooms inside the inspector (~16:9).
    pub const TARGET_PAD_H: f32 = 128.;
    /// Height of a choice in a segmented control, such as an export's format.
    pub const SEGMENT: f32 = 28.;
    /// One take in the list: its thumbnail with 8 px above and below.
    pub const ROW: f32 = THUMB_H + 2. * space::S;
    /// A take's thumbnail in the list, 16:9.
    pub const THUMB_W: f32 = 80.;
    pub const THUMB_H: f32 = 45.;
    /// Height of the transport row under the frame: the time, Play and the take's
    /// facts, with room for tools in each group.
    pub const ACTION_BAR: f32 = 36.;
    /// Width of the inline horizontal timeline zoom slider in the transport bar.
    pub const TIMELINE_ZOOM_SLIDER: f32 = 84.;
    /// Height of the timeline across the bottom of the window: its padding, the
    /// ruler and the lanes. Fixed, so the frame area is known before layout.
    pub const TIMELINE: f32 = space::S + RULER + space::S + CLIP + space::S + LANE + space::M;
    /// Time labels and ticks along the top of the timeline.
    pub const RULER: f32 = 24.;
    /// The take as one clip on the timeline: a name line over a facts line.
    pub const CLIP: f32 = 40.;
    /// Height of a timeline lane under the clip.
    pub const LANE: f32 = 32.;
    /// Room a zoom label such as "1.75×" takes with its padding, with margin to
    /// spare. Labels are measured in the interface font; this stands in only where
    /// that font cannot measure one.
    pub const LANE_LABEL: f32 = 56.;
    /// The narrowest the frame area gets: with both panels open in the smallest
    /// window, a 16:9 take still shows at 416 × 234.
    pub const FRAME_MIN_W: f32 = 416.;
    /// The frame never gets shorter than this: a 16:9 frame at `FRAME_MIN_W`.
    pub const CANVAS_MIN: f32 = FRAME_MIN_W * 9. / 16.;
    /// Height the take list and the inspector get in the smallest window: the
    /// tallest inspector page, Look under its heading, fits without scrolling. The
    /// frame column beside them needs less.
    pub const PANEL_MIN_H: f32 = 420.;
    /// The smallest window: the take list, the narrowest frame area, the rail and
    /// the inspector side by side, with the gaps around them.
    pub const WINDOW_MIN_W: f32 = space::S
        + SIDEBAR
        + space::S
        + FRAME_MIN_W
        + space::S
        + RAIL
        + space::S
        + INSPECTOR
        + space::S;
    /// The smallest window's height: the top bar, the panels and the timeline.
    pub const WINDOW_MIN_H: f32 = TOP_BAR + PANEL_MIN_H + TIMELINE;
    /// Fixed width of Record, so Stop, Cancel and Saving… do not move it.
    pub const RECORD: f32 = 104.;
    /// Fixed width of Export, so Cancel does not move the controls beside it.
    pub const ACTION: f32 = 112.;
    /// The recording mark.
    pub const DOT: f32 = 8.;
    pub const DIALOG: f32 = 480.;
    /// Width of the export dialog: room for the live preview card and format cards.
    pub const EXPORT_DIALOG: f32 = 540.;
    /// Mini-preview thumbnail inside the export dialog (16:9).
    pub const EXPORT_PREVIEW_W: f32 = 136.;
    pub const EXPORT_PREVIEW_H: f32 = 76.;
    /// Fixed width of the export dialog's primary action ("Export MP4" / "Export GIF").
    pub const EXPORT_ACTION: f32 = 128.;
    /// Width of the control column in Settings.
    pub const SETTING_CONTROL: f32 = 176.;
    /// Width of the choices in the export dialog: up to four segments with breathing
    /// room for "1440p" or "60 fps".
    pub const EXPORT_CHOICES: f32 = 276.;
}

/// Corner radii in pixels.
pub mod radius {
    /// Buttons, inputs, rows and keycaps.
    pub const CONTROL: f32 = 6.;
    /// The frame, toasts and dialogs.
    pub const LARGE: f32 = 10.;
    /// The take list and inspector panels.
    pub const PANEL: f32 = 12.;
    /// Thumbnails in the take list.
    pub const THUMB: f32 = 4.;
}

/// Monospace face for the elapsed time and the takes folder path.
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
        t.font_size = px(font::BODY);
        t.mono_font_family = mono_font().into();
        t.mono_font_size = px(font::SMALL);
        t.radius = px(radius::CONTROL);
        t.radius_lg = px(radius::LARGE);
        t.shadow = false;
        let k = &mut t.colors;
        k.background = c(Surface);
        k.foreground = c(Text);
        k.border = c(Border);
        k.input = c(BorderStrong);
        k.ring = c(Accent);
        k.caret = c(Accent);
        k.selection = c(AccentSubtle);
        k.link = c(Accent);
        k.link_hover = c(AccentHover);
        k.link_active = c(AccentPressed);
        k.muted = c(Raised);
        k.muted_foreground = c(TextMuted);
        k.accent = c(Hover);
        k.accent_foreground = c(Text);
        k.popover = c(Overlay);
        k.popover_foreground = c(Text);
        k.overlay = c(Scrim);
        k.window_border = c(Border);
        k.title_bar = c(Surface);
        k.title_bar_border = c(Border);
        k.status_bar = c(Surface);
        k.status_bar_border = c(Border);
        k.sidebar = c(Surface);
        k.sidebar_border = c(Border);
        k.sidebar_foreground = c(Text);
        k.sidebar_accent = c(Raised);
        k.sidebar_accent_foreground = c(Text);
        k.sidebar_primary = c(Accent);
        k.sidebar_primary_foreground = c(OnAccent);
        k.group_box = c(Surface);
        k.group_box_foreground = c(Text);
        k.list = c(Surface);
        k.list_even = c(Surface);
        k.list_head = c(Surface);
        k.list_hover = c(Hover);
        k.list_active = c(Raised);
        k.list_active_border = c(Accent);
        k.list_highlight_foreground = c(Accent);
        k.table = c(Surface);
        k.table_even = c(Surface);
        k.table_head = c(Surface);
        k.table_head_foreground = c(TextMuted);
        k.table_hover = c(Hover);
        k.table_active = c(Raised);
        k.table_active_border = c(Accent);
        k.table_row_border = c(Border);
        k.tab = c(Surface);
        k.tab_active = c(Raised);
        k.tab_active_foreground = c(Text);
        k.tab_foreground = c(TextMuted);
        k.tab_bar = c(Surface);
        k.tab_bar_segmented = c(Raised);
        k.switch = c(RaisedHover);
        k.switch_thumb = c(Text);
        k.slider_bar = c(Accent);
        k.slider_thumb = c(Text);
        k.progress_bar = c(Accent);
        k.skeleton = c(Raised);
        k.scrollbar = c(Surface);
        k.scrollbar_thumb = c(RaisedHover);
        k.scrollbar_thumb_hover = c(TextMuted);
        k.drag_border = c(Accent);
        k.drop_target = c(AccentSubtle);
        k.description_list_label = c(Surface);
        k.description_list_label_foreground = c(TextMuted);
        k.accordion = c(Surface);
        k.table_foot = c(Surface);
        k.table_foot_foreground = c(TextMuted);
        k.chart_grid = c(Border);
        k.chart_bullish = c(Accent);
        k.chart_bearish = c(Danger);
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
        // Floe draws its own buttons (`components::button`); these colour only what
        // GPUI Kit draws itself, such as a dialog's close button. Secondary is neutral,
        // and so are the variants Floe has no use for: info, success, warning and
        // danger. Nothing in Kit turns red, which is kept for recording.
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
            (*fill, *hover, *active, *ink) = (c(Raised), c(RaisedHover), c(Hover), c(Text));
        }
        k.red = c(Danger);
        k.green = c(Accent);
        k.yellow = c(Warning);
        k.cyan = c(Accent);
        k.blue = c(Accent);
        k.magenta = c(Accent);
        // Tinted fills of Kit tags and alerts. Floe has neither, so they stay neutral.
        for light in [
            &mut k.red_light,
            &mut k.yellow_light,
            &mut k.green_light,
            &mut k.cyan_light,
            &mut k.blue_light,
            &mut k.magenta_light,
        ] {
            *light = c(Raised);
        }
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

#[cfg(test)]
mod tests {
    use super::Tone::{self, *};

    /// Opaque surfaces, darkest first.
    const SURFACES: [Tone; 5] = [Canvas, Surface, Hover, Raised, RaisedHover];
    /// Everything text or a non-text mark can sit on.
    const GROUNDS: [Tone; 6] = [Canvas, Surface, Hover, Raised, RaisedHover, Overlay];

    fn channels(hex: u32) -> [f64; 3] {
        [16, 8, 0].map(|shift| ((hex >> shift) & 0xff) as f64 / 255.)
    }
    fn blend(fg: [f64; 3], alpha: f64, ground: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|i| fg[i] * alpha + ground[i] * (1. - alpha))
    }
    /// sRGB channels of `tone` composited over an opaque `ground`.
    fn over(tone: Tone, ground: [f64; 3]) -> [f64; 3] {
        let (hex, alpha) = tone.value();
        blend(channels(hex), f64::from(alpha), ground)
    }
    fn opaque(tone: Tone) -> [f64; 3] {
        assert_eq!(
            tone.value().1,
            1.,
            "{tone:?} is a ground and must be opaque"
        );
        channels(tone.value().0)
    }
    /// WCAG 2.x relative luminance.
    fn luminance(c: [f64; 3]) -> f64 {
        let linear = |v: f64| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
    }
    fn ratio(fg: [f64; 3], bg: [f64; 3]) -> f64 {
        let (a, b) = (luminance(fg), luminance(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    fn assert_ratio(fg: Tone, bg: [f64; 3], min: f64, what: &str) {
        let r = ratio(over(fg, bg), bg);
        assert!(r >= min, "{fg:?} {what}: {r:.2} < {min}");
    }

    /// Both text levels on every surface, including Kit tooltips (Overlay), keycaps
    /// (Raised), hovered and pressed buttons, dialogs (Surface) and the selected take.
    /// Disabled controls are exempt, as in WCAG 1.4.3; Kit draws their labels at half
    /// strength on purpose.
    #[test]
    fn text_is_readable_on_every_surface() {
        for bg in GROUNDS {
            for fg in [Text, TextMuted] {
                assert_ratio(fg, opaque(bg), 4.5, &format!("on {bg:?}"));
            }
            // Kit lays its selection tint under text.
            let selection = over(AccentSubtle, opaque(bg));
            assert_ratio(Text, selection, 4.5, &format!("on a selection over {bg:?}"));
            // Kit fills a hovered quiet button with Hover at half strength.
            let ghost = blend(opaque(Hover), 0.5, opaque(bg));
            assert_ratio(
                Text,
                ghost,
                4.5,
                &format!("on a hovered button over {bg:?}"),
            );
        }
    }

    /// The selected take is filled with Selected on a panel's Surface; the selected
    /// rail tab draws its accent icon directly on Canvas (and Hover while pointed at).
    #[test]
    fn what_is_selected_stays_readable() {
        let selected = over(Selected, opaque(Surface));
        for fg in [Text, TextMuted] {
            assert_ratio(fg, selected, 4.5, "on Selected over Surface");
        }
        assert_ratio(Accent, selected, 3., "accent icon on Selected over Surface");
        assert_ratio(Accent, opaque(Canvas), 3., "page icon on Canvas");
        assert_ratio(AccentHover, opaque(Hover), 3., "hovered page icon on Hover");
    }

    /// A switch shows its state by its thumb, on its track in both states, and an on
    /// track and a slider's fill stand out from the panel and the bar they sit on.
    #[test]
    fn switches_and_sliders_show_their_state() {
        assert_ratio(OnAccent, opaque(Accent), 3., "thumb of a switch that is on");
        assert_ratio(
            TextMuted,
            opaque(Raised),
            3.,
            "thumb of a switch that is off",
        );
        for bg in [Surface, Raised] {
            assert_ratio(Accent, opaque(bg), 3., &format!("accent mark on {bg:?}"));
        }
        assert_ratio(Text, opaque(Surface), 3., "slider thumb on Surface");
    }

    /// The elapsed time and the Settings error sit on Surface; Kit dialogs use the
    /// window background. Warnings and errors also appear in toasts, on Overlay.
    #[test]
    fn state_colours_are_readable_where_they_are_drawn() {
        for fg in [Record, Danger, Warning] {
            assert_ratio(fg, opaque(Surface), 4.5, "on Surface");
        }
        for fg in [Danger, Warning] {
            assert_ratio(fg, opaque(Overlay), 4.5, "on Overlay");
        }
    }

    /// Labels on the primary button in every state.
    #[test]
    fn labels_on_accent_fills_are_readable() {
        for bg in [Accent, AccentHover, AccentPressed] {
            assert_ratio(OnAccent, opaque(bg), 4.5, &format!("on {bg:?}"));
        }
    }

    /// Non-text marks need 3:1 against what they sit on. Kit rings a focused control
    /// with a half-strength accent band outside it, on the window surface (dialogs
    /// included); a focused take row draws a solid accent edge on its own fill.
    #[test]
    fn focus_and_the_recording_mark_stand_out() {
        let ring = blend(opaque(Accent), 0.5, opaque(Surface));
        let r = ratio(ring, opaque(Surface));
        assert!(r >= 3., "focus ring on Surface: {r:.2} < 3");
        for bg in [Surface, Hover, Raised] {
            assert_ratio(Accent, opaque(bg), 3., &format!("row edge on {bg:?}"));
        }
        assert_ratio(Record, opaque(Surface), 3., "mark on Surface");
    }

    /// Labels inside the timeline's blocks, in both states, and the blocks against
    /// the window's ground they sit on.
    #[test]
    fn timeline_blocks_and_their_labels_are_readable() {
        for (ink, fills) in [(OnClip, [Clip, ClipHover]), (OnAccent, [Zoom, ZoomHover])] {
            for bg in fills {
                assert_ratio(ink, opaque(bg), 4.5, &format!("on {bg:?}"));
                assert_ratio(bg, opaque(Canvas), 3., "on Canvas");
            }
        }
    }

    /// The red dot sits on Record's tinted fill, idle and hovered.
    #[test]
    fn the_record_dot_stands_out_on_its_button() {
        for bg in [RecordButton, RecordButtonHover, RecordButtonPressed] {
            assert_ratio(Record, opaque(bg), 3., &format!("dot on {bg:?}"));
        }
    }

    /// Labels on Record and on Stop in every state, and Stop against the top bar.
    #[test]
    fn labels_on_record_and_stop_are_readable() {
        for bg in [RecordButton, RecordButtonHover, RecordButtonPressed] {
            assert_ratio(Text, opaque(bg), 4.5, &format!("on {bg:?}"));
        }
        for bg in [Stop, StopHover, StopPressed] {
            assert_ratio(OnStop, opaque(bg), 4.5, &format!("on {bg:?}"));
            assert_ratio(bg, opaque(Canvas), 3., "on Canvas");
        }
    }

    #[test]
    fn surfaces_step_up_in_lightness() {
        for pair in SURFACES.windows(2) {
            assert!(luminance(opaque(pair[0])) < luminance(opaque(pair[1])));
        }
    }
}
