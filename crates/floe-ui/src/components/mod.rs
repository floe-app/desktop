//! Floe's own controls and the pieces of its panels. Each one is drawn here from the
//! tokens in `design.rs`, on a GPUI Kit primitive that owns its behaviour: focus,
//! keys, pointer and accessibility come from Kit, the look from Floe.
//!
//! The controls share three habits:
//! - A press does not take keyboard focus, so Space and the arrows keep driving
//!   playback after a click. The slider is the exception: clicking it focuses it, so
//!   the arrows step it next.
//! - Keyboard focus shows Kit's accent ring, only while the keyboard is in use.
//! - A control that cannot be used is drawn at half strength and keeps its place.
mod button;
mod icon_button;
mod inspector;
mod rail;
mod segmented;
mod slider;
mod swatch;
mod switch;
mod target_pad;
mod toolbar;

pub use button::{Button, Kind};
pub use icon_button::IconButton;
pub use inspector::{divider, section};
pub use rail::{Rail, RailTab};
pub use segmented::{segment, segmented};
pub use slider::{CompactSlider, Slider};
pub use swatch::Swatch;
pub use switch::Switch;
pub use target_pad::TargetPad;
pub use toolbar::Toolbar;

use crate::design::*;
use gpui::{assets::IconName, prelude::*, *};

/// What a control runs when it is pressed.
type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The focus handle of control `id`, kept across frames, unless the caller owns one.
fn focus_handle(
    id: &ElementId,
    owned: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> FocusHandle {
    owned.unwrap_or_else(|| {
        window
            .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone()
    })
}

/// Whether a control shows its focus ring: it has focus and the keyboard put it
/// there, as with CSS's `:focus-visible`.
fn shows_focus(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

/// Keeps keyboard focus where it is when a control is pressed with the pointer. Mouse
/// listeners run before the one that moves focus on a press, so preventing the
/// default here stops it.
pub(super) fn keep_focus(_: &MouseDownEvent, window: &mut Window, _: &mut App) {
    window.prevent_default();
}

/// An icon from GPUI Kit's Lucide set, `side` pixels square, drawn in `tone`.
pub(super) fn glyph(icon: IconName, side: f32, tone: Tone) -> Svg {
    svg()
        .path(icon.path())
        .flex_none()
        .size(px(side))
        .text_color(tone)
}
