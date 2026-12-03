//! The playhead under the frame: the time it points at, a scrubber, and the arrow keys.
//! The timeline grows from here; the position itself lives in `Playhead`.
use super::playhead::{Playhead, timecode};
use super::*;
use gpui::component::slider::{Slider, SliderEvent};

impl Studio {
    /// Put the playhead on a take just opened and build its scrubber. A one-frame take
    /// has a playhead but nothing to scrub.
    pub(super) fn place_playhead(
        &mut self,
        info: Option<floe_capture::TakeInfo>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.playhead = info.map(Playhead::open);
        self.scrub = self.playhead.filter(|p| p.last() > 0).map(|p| {
            let state = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(p.last() as f32)
                    .step(1.)
                    .default_value(p.frame() as f32)
            });
            let watch = cx.subscribe_in(&state, w, |s: &mut Self, _, e: &SliderEvent, _, cx| {
                s.scrubbed(e, cx)
            });
            (state, watch)
        });
    }

    /// Dragging reads frames as fast as the decoder allows; the newest position wins.
    fn scrubbed(&mut self, e: &SliderEvent, cx: &mut Context<Self>) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = e;
        let Some(playhead) = self.playhead.as_mut() else {
            return;
        };
        let moved = playhead.go(value.start().max(0.).round() as u64);
        if moved || self.review.is_none() {
            self.show_still(cx);
        }
        cx.notify();
    }

    /// Left and Right: one frame, or one second with Shift.
    pub(super) fn nudge(
        &mut self,
        forward: bool,
        by_second: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording().is_some() {
            return;
        }
        let Some(playhead) = self.playhead.as_mut() else {
            return;
        };
        let frames = if by_second {
            i64::from(playhead.fps())
        } else {
            1
        };
        let moved = playhead.step(if forward { frames } else { -frames });
        let frame = playhead.frame() as f32;
        if let Some((state, _)) = &self.scrub {
            state.update(cx, |state, cx| state.set_value(frame, w, cx));
        }
        if moved || self.review.is_none() {
            self.show_still(cx);
        }
        cx.notify();
    }

    /// The time at the playhead and the scrubber, between the frame and its actions.
    pub(super) fn scrub_bar(&self) -> Option<Div> {
        let playhead = self.playhead?;
        let time = format!(
            "{} / {}",
            timecode(playhead.time()),
            timecode(playhead.duration())
        );
        Some(
            row()
                .w_full()
                .flex_none()
                .gap(px(space::M))
                .child(mono(time, font::SMALL, Tone::TextMuted).flex_none())
                .when_some(self.scrub.as_ref(), |el, (state, _)| {
                    el.child(
                        div().flex_1().min_w_0().child(
                            Slider::new(state)
                                .disabled(self.recording().is_some())
                                .accessibility_label("Playhead"),
                        ),
                    )
                }),
        )
    }
}
