//! Named and inline sliders, sharing one accessible track/thumb implementation.
use super::shows_focus;
use crate::{design::*, ui::*};
use gpui::{
    base,
    component::{ThemeStyled as _, slider::SliderState},
    prelude::*,
    *,
};

/// Shared interactive slider bar + thumb built on GPUI Kit's `base::Slider`.
#[allow(clippy::too_many_arguments)]
fn slider_control(
    state: &Entity<SliderState>,
    label: SharedString,
    focus_key: &'static str,
    group: &'static str,
    thumb_size: f32,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let focus = window
        .use_keyed_state((focus_key, state.entity_id()), cx, |_, cx| {
            cx.focus_handle()
        })
        .read(cx)
        .clone();
    let focused = focus.is_focused(window);
    let ring = shows_focus(&focus, window);
    let filled = relative(state.read(cx).percentage().end);
    let live = !disabled;
    let thumb = base::SliderThumb::new(state)
        .disabled(disabled)
        .absolute()
        .top(px((size::SLIDER_BAR - thumb_size) / 2.))
        .left(filled)
        .ml(px(-thumb_size / 2.))
        .size(px(thumb_size))
        .rounded_full()
        .bg(Tone::Text)
        .when(ring, |t| t.focus_ring_style(window, cx));
    let bar = base::SliderIndicator::new(state)
        .relative()
        .w_full()
        .h(px(size::SLIDER_BAR))
        .rounded_full()
        .bg(Tone::Raised)
        .when(live, |el| {
            el.group_hover(group, |s| s.bg(Tone::RaisedHover))
        })
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .w(filled)
                .rounded_full()
                .bg(Tone::Accent)
                .when(live, |el| {
                    el.group_hover(group, |s| s.bg(Tone::AccentHover))
                }),
        )
        .child(thumb);

    base::Slider::new(state)
        .disabled(disabled)
        .accessibility_label(label)
        // A slider disabled while focused keeps its focus until it moves
        // on, so Tab can still leave it in either direction.
        .when(!disabled || focused, |s| {
            s.track_focus(&focus.tab_stop(!disabled))
        })
        .w_full()
        .child(
            base::SliderTrack::new(state)
                .disabled(disabled)
                .w_full()
                .h(px(size::SLIDER))
                .flex()
                .items_center()
                .when(!disabled, |t| t.cursor_pointer())
                .child(bar),
        )
}

/// A slider under its name, with its current value at the end of the name, so the
/// number reads without touching the thumb. The bar fills with the accent up to the
/// thumb.
///
/// Clicking the bar moves the thumb there and focuses the slider, so the arrows step
/// it next; the window leaves them to it while it has focus.
#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    name: SharedString,
    value: SharedString,
    disabled: bool,
}

impl Slider {
    /// The slider over `state`, named `name`, showing `value` as the value read.
    pub fn new(
        state: &Entity<SliderState>,
        name: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            state: state.clone(),
            name: name.into(),
            value: value.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let disabled = self.disabled;
        let live = !disabled;
        let group = "slider";
        let control = slider_control(
            &self.state,
            self.name.clone(),
            "slider-focus",
            group,
            size::THUMB,
            disabled,
            window,
            cx,
        );
        col()
            .group(group)
            .w_full()
            .gap(px(space::S))
            .when(disabled, |el| el.opacity(opacity::DISABLED))
            .child(
                row()
                    .w_full()
                    .gap(px(space::S))
                    .justify_between()
                    .child(text(self.name, Tone::Text).min_w_0().truncate())
                    .child(
                        mono(self.value, font::SMALL, Tone::TextMuted)
                            .flex_none()
                            .when(live, |el| {
                                el.group_hover(group, |s| s.text_color(Tone::Text))
                            }),
                    ),
            )
            .child(control)
    }
}

/// A compact inline slider without a label row above it, for dense toolbars such as
/// the transport bar's horizontal timeline zoom control.
#[derive(IntoElement)]
pub struct CompactSlider {
    state: Entity<SliderState>,
    label: SharedString,
    width: f32,
    disabled: bool,
}

impl CompactSlider {
    pub fn new(state: &Entity<SliderState>, label: impl Into<SharedString>, width: f32) -> Self {
        Self {
            state: state.clone(),
            label: label.into(),
            width,
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for CompactSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let group = "compact-slider";
        let control = slider_control(
            &self.state,
            self.label,
            "compact-slider-focus",
            group,
            size::THUMB - 2.,
            self.disabled,
            window,
            cx,
        );
        div()
            .group(group)
            .w(px(self.width))
            .flex_none()
            .when(self.disabled, |el| el.opacity(opacity::DISABLED))
            .child(control)
    }
}
