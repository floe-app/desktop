//! The playhead under the frame: the time it points at, a scrubber, and the arrow keys.
//! The timeline grows from here; the position itself lives in `Playhead`.
use super::playhead::{Playhead, timecode};
use super::*;
use gpui::component::{
    slider::{Slider, SliderEvent},
    tooltip::Tooltip,
};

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
    /// Playback pauses for the drag and carries on from where it ends.
    fn scrubbed(&mut self, e: &SliderEvent, cx: &mut Context<Self>) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = e;
        if matches!(e, SliderEvent::Change(_)) && self.playing() {
            self.pause();
            self.resume_after_scrub = true;
        }
        let Some(playhead) = self.playhead.as_mut() else {
            return;
        };
        let moved = playhead.go(value.start().max(0.).round() as u64);
        if matches!(e, SliderEvent::Release(_)) && std::mem::take(&mut self.resume_after_scrub) {
            self.play_from_playhead(cx);
        } else if moved || self.review.is_none() {
            self.show_still(cx);
        }
        cx.notify();
    }

    /// Keep the scrubber on the playhead when something other than a drag moves it:
    /// playback, the arrow keys, or playing again from the start.
    pub(super) fn sync_scrub(&self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(playhead), Some((state, _))) = (self.playhead, &self.scrub) else {
            return;
        };
        let frame = playhead.frame() as f32;
        if (state.read(cx).value().start() - frame).abs() > 0.5 {
            state.update(cx, |state, cx| state.set_value(frame, w, cx));
        }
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
        self.sync_scrub(w, cx);
        if moved || self.review.is_none() {
            self.show_still(cx);
        }
        cx.notify();
    }

    /// The transport row under the frame: the time on the left, Play in the middle and
    /// the take's facts on the right. The sides share the width, so Play stays centred.
    pub(super) fn transport_row(&self, cx: &Context<Self>) -> Option<Div> {
        let playhead = self.playhead?;
        let take = self.selected()?;
        let playing = self.playing();
        let play = shortcut(
            "play-tip",
            if playing {
                "Pause"
            } else {
                "Play from the playhead"
            },
            Some("space"),
            Button::new("play")
                .ghost()
                .icon(if playing {
                    IconName::Pause
                } else {
                    IconName::Play
                })
                .accessibility_label(if playing { "Pause" } else { "Play" })
                .disabled(self.busy() || self.scrub.is_none())
                .on_click(cx.listener(|s, _, _, cx| s.toggle_play(cx))),
        );
        let time = format!(
            "{} / {}",
            timecode(playhead.time()),
            timecode(playhead.duration())
        );
        let mut facts = Vec::new();
        if let Some((w, h)) = take.size {
            facts.push(format!("{w}\u{00d7}{h}"));
        }
        if let Some(info) = take.info {
            facts.push(format!("{} fps", info.fps));
        }
        Some(
            row()
                .w_full()
                .h(px(size::ACTION_BAR))
                .flex_none()
                .gap(px(space::M))
                .child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .child(mono(time, font::SMALL, Tone::TextMuted).flex_none()),
                )
                .child(play)
                .child(
                    row().flex_1().min_w_0().justify_end().child(
                        small(facts.join(" \u{00b7} "), Tone::TextMuted)
                            .min_w_0()
                            .truncate(),
                    ),
                ),
        )
    }

    /// The timeline across the bottom of the window: the scrubber over its lanes, on
    /// one time scale. Its height is fixed so the frame area is known before layout.
    /// `inset` is the wide layout, where the timeline is its own band with a margin
    /// and a rule above; in the stacked column it lines up with the frame instead.
    pub(super) fn timeline_panel(&self, inset: bool, cx: &Context<Self>) -> Option<Div> {
        let playhead = self.playhead?;
        let (state, _) = self.scrub.as_ref()?;
        Some(
            col()
                .w_full()
                .h(px(size::TIMELINE))
                .flex_none()
                .py(px(space::M))
                .gap(px(space::S))
                .when(inset, |el| {
                    el.px(px(space::L)).border_t_1().border_color(Tone::Border)
                })
                .child(
                    row().w_full().h(px(size::SCRUB)).flex_none().child(
                        div().w_full().child(
                            Slider::new(state)
                                .disabled(self.recording().is_some())
                                .accessibility_label("Playhead"),
                        ),
                    ),
                )
                .child(self.zoom_lane(playhead.time(), playhead.duration(), cx)),
        )
    }

    /// Read the open take's zoom segments again, after it opens or its look changes.
    pub(super) fn refresh_zooms(&mut self) {
        self.zooms = self
            .take
            .as_deref()
            .and_then(|dir| floe_capture::zoom_segments(dir, &self.scene()).ok())
            .unwrap_or_default();
    }

    /// Move the playhead to `time` seconds, as a click on the timeline does.
    fn seek_to(&mut self, time: f64, cx: &mut Context<Self>) {
        if let Some(playhead) = self.playhead.as_mut() {
            playhead.seek(time);
            self.show_still(cx);
            cx.notify();
        }
    }

    /// The zoom lane under the scrubber, on the same time scale: a block for each
    /// segment the camera zooms in for, and a line at the playhead. A click on a
    /// block moves the playhead to where the camera starts moving in.
    fn zoom_lane(&self, now: f64, duration: f64, cx: &Context<Self>) -> Div {
        let duration = duration.max(f64::EPSILON);
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        // Reports the lane's laid-out width, which decides which blocks fit a label.
        let this = cx.entity().downgrade();
        let probe = gpui::canvas(
            move |bounds, _, cx| {
                let width: f32 = bounds.size.width.into();
                this.update(cx, |s, cx| {
                    if (s.lane_px - width).abs() > 0.5 {
                        s.lane_px = width;
                        cx.notify();
                    }
                })
                .ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let lane = div()
            .relative()
            .child(probe)
            .w_full()
            .h(px(size::LANE))
            .flex_none()
            .rounded(px(radius::CONTROL))
            .bg(Tone::Hover.hsla());
        if self.zooms.is_empty() {
            let note = if self.scene().zoom.enabled {
                "No clicks to zoom in on"
            } else {
                "Zoom on clicks is off"
            };
            return lane
                .flex()
                .items_center()
                .px(px(space::S))
                .child(small(note, Tone::TextMuted));
        }
        let segments = self.zooms.iter().enumerate().map(|(i, zoom)| {
            let start = zoom.start.clamp(0., duration);
            let end = zoom.end.clamp(start, duration);
            let label = format!("{}\u{00d7}", zoom.scale);
            let tip = format!("{label} zoom, {} to {}", timecode(start), timecode(end));
            // A block too narrow for its label, such as a zoom cut short by the end of
            // the take, shows only its colour; the tooltip still names it.
            let fits = ((end - start) / duration) as f32 * self.lane_px >= size::LANE_LABEL;
            div()
                .id(("zoom", i))
                .absolute()
                .top_0()
                .bottom_0()
                .left(at(start))
                .w(at(end - start))
                .min_w(px(4.))
                .flex()
                .items_center()
                .px(px(space::XS))
                .overflow_hidden()
                .rounded(px(radius::CONTROL))
                .bg(Tone::Accent.hsla().opacity(0.35))
                .hover(|style| style.bg(Tone::Accent.hsla().opacity(0.6)))
                .cursor_pointer()
                .when(fits, |el| el.child(small(label, Tone::Text)))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .on_click(cx.listener(move |s, _, _, cx| s.seek_to(start, cx)))
        });
        lane.children(segments).child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(at(now))
                .w(px(2.))
                .bg(Tone::Text.hsla()),
        )
    }
}
