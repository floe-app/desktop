//! A named slider, such as the frame's padding.
use super::shows_focus;
use crate::{design::*, ui::*};
use gpui::{
    base,
    component::{ThemeStyled as _, slider::SliderState},
    prelude::*,
    *,
};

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
        let focus = window
            .use_keyed_state(("slider-focus", self.state.entity_id()), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone();
        let focused = focus.is_focused(window);
        let ring = shows_focus(&focus, window);
        let filled = relative(self.state.read(cx).percentage().end);
        let live = !disabled;
        let group = "slider";
        let thumb = base::SliderThumb::new(&self.state)
            .disabled(disabled)
            .absolute()
            .top(px((size::SLIDER_BAR - size::THUMB) / 2.))
            .left(filled)
            .ml(px(-size::THUMB / 2.))
            .size(px(size::THUMB))
            .rounded_full()
            .bg(Tone::Text)
            .when(ring, |t| t.focus_ring_style(window, cx));
        let bar = base::SliderIndicator::new(&self.state)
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
                    .child(text(self.name.clone(), Tone::Text).min_w_0().truncate())
                    .child(
                        mono(self.value, font::SMALL, Tone::TextMuted)
                            .flex_none()
                            .when(live, |el| {
                                el.group_hover(group, |s| s.text_color(Tone::Text))
                            }),
                    ),
            )
            .child(
                base::Slider::new(&self.state)
                    .disabled(disabled)
                    .accessibility_label(self.name)
                    // A slider disabled while focused keeps its focus until it moves
                    // on, so Tab can still leave it in either direction.
                    .when(!disabled || focused, |s| {
                        s.track_focus(&focus.tab_stop(!disabled))
                    })
                    .w_full()
                    .child(
                        base::SliderTrack::new(&self.state)
                            .disabled(disabled)
                            .w_full()
                            .h(px(size::SLIDER))
                            .flex()
                            .items_center()
                            .when(!disabled, |t| t.cursor_pointer())
                            .child(bar),
                    ),
            )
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
        let disabled = self.disabled;
        let focus = window
            .use_keyed_state(
                ("compact-slider-focus", self.state.entity_id()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window);
        let ring = shows_focus(&focus, window);
        let filled = relative(self.state.read(cx).percentage().end);
        let live = !disabled;
        let group = "compact-slider";
        let thumb_size = size::THUMB - 2.;
        let thumb = base::SliderThumb::new(&self.state)
            .disabled(disabled)
            .absolute()
            .top(px((size::SLIDER_BAR - thumb_size) / 2.))
            .left(filled)
            .ml(px(-thumb_size / 2.))
            .size(px(thumb_size))
            .rounded_full()
            .bg(Tone::Text)
            .when(ring, |t| t.focus_ring_style(window, cx));
        let bar = base::SliderIndicator::new(&self.state)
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
        div()
            .group(group)
            .w(px(self.width))
            .flex_none()
            .when(disabled, |el| el.opacity(opacity::DISABLED))
            .child(
                base::Slider::new(&self.state)
                    .disabled(disabled)
                    .accessibility_label(self.label)
                    .when(!disabled || focused, |s| {
                        s.track_focus(&focus.tab_stop(!disabled))
                    })
                    .w_full()
                    .child(
                        base::SliderTrack::new(&self.state)
                            .disabled(disabled)
                            .w_full()
                            .h(px(size::SLIDER))
                            .flex()
                            .items_center()
                            .when(!disabled, |t| t.cursor_pointer())
                            .child(bar),
                    ),
            )
    }
}
