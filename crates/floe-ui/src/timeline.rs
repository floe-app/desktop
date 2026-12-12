//! The playhead and the timeline: the transport row under the frame, and across the
//! bottom of the window a ruler, the clip and the zooms on one time scale, with the
//! playhead running through all of them. The position itself lives in `Playhead`.
use super::playhead::{Playhead, timecode};
use super::*;
use gpui::component::tooltip::Tooltip;

/// Spacing between labelled ticks on the ruler, in seconds; the first that leaves
/// enough room for a label is used.
const TICK_STEPS: [f64; 11] = [0.5, 1., 2., 5., 10., 15., 30., 60., 120., 300., 600.];
/// Narrowest gap between two labelled ticks, in pixels.
const TICK_GAP: f32 = 72.;
/// Unlabelled ticks between two labelled ones, plus one.
const TICK_DIVISIONS: usize = 5;

/// Which end of the kept span a drag on the clip moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrimEdge {
    Start,
    End,
}

/// Width of the grips on the clip's ends.
const GRIP: f32 = 8.;

/// The ruler's labelled step for a take `duration` seconds long drawn `width` pixels
/// wide.
fn tick_step(duration: f64, width: f32) -> f64 {
    let per_second = f64::from(width) / duration.max(0.001);
    TICK_STEPS
        .into_iter()
        .find(|step| step * per_second >= f64::from(TICK_GAP))
        .unwrap_or(TICK_STEPS[TICK_STEPS.len() - 1])
}

/// "0.5s" below a second's step, "12s" within the first minute, then "1:30".
fn tick_label(time: f64, step: f64) -> String {
    if step < 1. {
        return format!("{time:.1}s");
    }
    let seconds = time.round() as u64;
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

impl Studio {
    /// Put the playhead on a take just opened.
    pub(super) fn place_playhead(
        &mut self,
        info: Option<floe_capture::TakeInfo>,
        _w: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.playhead = info.map(Playhead::open);
    }

    /// Left and Right: one frame, or one second with Shift.
    pub(super) fn nudge(
        &mut self,
        forward: bool,
        by_second: bool,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording().is_some() || self.opening {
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
        let moved = self.clamp_to_kept() || moved;
        if moved || self.review.is_none() {
            self.show_still(cx);
        }
        cx.notify();
    }

    /// Move the playhead to `time` seconds, as Home or a click on a zoom does.
    pub(super) fn seek_to(&mut self, time: f64, cx: &mut Context<Self>) {
        if self.recording().is_some() || self.opening {
            return;
        }
        if let Some(playhead) = self.playhead.as_mut() {
            playhead.seek(time);
            self.clamp_to_kept();
            self.show_still(cx);
            cx.notify();
        }
    }

    /// The span of the open take that plays and exports, in seconds.
    pub(super) fn kept(&self) -> Option<(f64, f64)> {
        self.playhead.map(|p| self.scene().kept(p.duration()))
    }

    /// Keep the playhead inside the kept span; `true` when it had to move.
    pub(super) fn clamp_to_kept(&mut self) -> bool {
        let Some((from, to)) = self.kept() else {
            return false;
        };
        let Some(playhead) = self.playhead.as_mut() else {
            return false;
        };
        let last = (to - 1. / f64::from(playhead.fps())).max(from);
        let t = playhead.time();
        if t < from - 1e-6 {
            playhead.seek(from)
        } else if t > last + 1e-6 {
            playhead.seek(last)
        } else {
            false
        }
    }

    /// Set the kept span to `start..end` seconds; a span that covers the whole take
    /// clears the trim. The playhead moves inside it.
    fn set_trim(&mut self, start: f64, end: f64) {
        let Some(playhead) = self.playhead else {
            return;
        };
        let duration = playhead.duration();
        let frame = 1. / f64::from(playhead.fps());
        self.scene.trim = if start <= frame && end >= duration - frame {
            None
        } else {
            Some(floe_core::Trim { start, end })
        };
        // Clamp through the scene's own rules, so what is shown is what exports.
        if self.scene.trim.is_some() {
            let (start, end) = self.scene.kept(duration);
            self.scene.trim = Some(floe_core::Trim { start, end });
        }
    }

    /// Save the trim with the rest of the look, as one step that can be undone.
    fn save_trim(&mut self, cx: &mut Context<Self>) {
        self.commit_scene(cx);
        cx.notify();
    }

    /// I and O: start or end the kept span at the playhead.
    pub(super) fn trim_at_playhead(&mut self, edge: TrimEdge, cx: &mut Context<Self>) {
        if self.busy() || self.opening {
            return;
        }
        let (Some(playhead), Some((from, to))) = (self.playhead, self.kept()) else {
            return;
        };
        let t = playhead.time();
        match edge {
            TrimEdge::Start => self.set_trim(t, to),
            TrimEdge::End => self.set_trim(from, t),
        }
        self.clamp_to_kept();
        self.save_trim(cx);
    }

    /// Keep the whole take again.
    fn reset_trim(&mut self, cx: &mut Context<Self>) {
        self.scene.trim = None;
        self.save_trim(cx);
    }

    /// Move the dragged end of the kept span to the window position `x`, and show
    /// the frame at the cut.
    fn trim_to(&mut self, edge: TrimEdge, x: Pixels, cx: &mut Context<Self>) {
        let (Some(track), Some(playhead), Some((from, to))) =
            (self.track, self.playhead, self.kept())
        else {
            return;
        };
        let width: f32 = track.size.width.into();
        if width <= 0. {
            return;
        }
        let offset: f32 = (x - track.origin.x).into();
        let t = f64::from((offset / width).clamp(0., 1.)) * playhead.duration();
        match edge {
            TrimEdge::Start => self.set_trim(t, to),
            TrimEdge::End => self.set_trim(from, t),
        }
        if let (Some((from, to)), Some(playhead)) = (self.kept(), self.playhead.as_mut()) {
            let at = match edge {
                TrimEdge::Start => from,
                TrimEdge::End => (to - 1. / f64::from(playhead.fps())).max(from),
            };
            playhead.seek(at);
        }
        self.show_still(cx);
        cx.notify();
    }

    /// End: the last frame.
    pub(super) fn seek_to_end(&mut self, cx: &mut Context<Self>) {
        if let Some(duration) = self.playhead.map(Playhead::duration) {
            self.seek_to(duration, cx);
        }
    }

    /// Move the playhead to the window position `x` over the timeline. While the
    /// mouse is held this runs on every move; the still reader keeps only the newest
    /// position.
    fn scrub_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let (Some(track), Some(playhead)) = (self.track, self.playhead.as_mut()) else {
            return;
        };
        let width: f32 = track.size.width.into();
        if width <= 0. {
            return;
        }
        let offset: f32 = (x - track.origin.x).into();
        let fraction = (offset / width).clamp(0., 1.);
        let moved = playhead.go((fraction * playhead.last() as f32).round() as u64);
        self.clamp_to_kept();
        if moved || self.review.is_none() {
            self.show_still(cx);
        }
        cx.notify();
    }

    /// A press on the timeline: playback pauses for the drag and carries on from
    /// where it ends.
    fn start_scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.recording().is_some() || self.opening || self.playhead.is_none() {
            return;
        }
        if self.playing() {
            self.pause();
            self.resume_after_scrub = true;
        }
        self.scrubbing = true;
        self.scrub_to(x, cx);
    }

    fn end_scrub(&mut self, cx: &mut Context<Self>) {
        if self.trimming.take().is_some() {
            self.save_trim(cx);
            return;
        }
        if !std::mem::take(&mut self.scrubbing) {
            return;
        }
        if std::mem::take(&mut self.resume_after_scrub) {
            self.play_from_playhead(cx);
        }
        cx.notify();
    }

    /// The transport row under the frame: the time on the left, Go to start, Play and
    /// Go to end in the middle, the take's facts on the right. The sides share the
    /// width, so the controls stay centred.
    pub(super) fn transport_row(&self, cx: &Context<Self>) -> Option<Div> {
        let playhead = self.playhead?;
        let take = self.selected()?;
        let playing = self.playing();
        let still = self.busy() || self.opening || playhead.last() == 0;
        let to_start = shortcut(
            "start-tip",
            "Go to the start",
            Some("home"),
            Button::new("to-start")
                .ghost()
                .icon(IconName::SkipBack)
                .accessibility_label("Go to the start")
                .disabled(still)
                .on_click(cx.listener(|s, _, _, cx| s.seek_to(0., cx))),
        );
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
                .disabled(still)
                .on_click(cx.listener(|s, _, _, cx| s.toggle_play(cx))),
        );
        let to_end = shortcut(
            "end-tip",
            "Go to the end",
            Some("end"),
            Button::new("to-end")
                .ghost()
                .icon(IconName::SkipForward)
                .accessibility_label("Go to the end")
                .disabled(still)
                .on_click(cx.listener(|s, _, _, cx| s.seek_to_end(cx))),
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
                .child(
                    row()
                        .flex_none()
                        .gap(px(space::XS))
                        .child(to_start)
                        .child(play)
                        .child(to_end),
                )
                .child(
                    row().flex_1().min_w_0().justify_end().child(
                        small(facts.join(" \u{00b7} "), Tone::TextMuted)
                            .min_w_0()
                            .truncate(),
                    ),
                ),
        )
    }

    /// The timeline across the bottom of the window: the ruler, the clip and the
    /// zooms on one time scale, and the playhead through all three. Press anywhere on
    /// it (outside a zoom) and drag to move the playhead. Its height is fixed so the
    /// frame area is known before layout.
    ///
    /// `inset` is the wide layout, where the timeline is its own band with a margin
    /// and a rule above; in the stacked column it lines up with the frame instead.
    pub(super) fn timeline_panel(&self, inset: bool, cx: &Context<Self>) -> Option<Div> {
        let playhead = self.playhead?;
        let duration = playhead.duration().max(f64::EPSILON);
        let at = move |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        // Reports the track's laid-out bounds: the drag maps window positions through
        // them, and the zoom blocks decide from the width which fit a label.
        let this = cx.entity().downgrade();
        let probe = gpui::canvas(
            move |bounds, _, cx| {
                this.update(cx, |s, cx| {
                    let width: f32 = bounds.size.width.into();
                    if s.track != Some(bounds) {
                        s.track = Some(bounds);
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
        let playhead_line = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(at(playhead.time()))
            .ml(px(-1.))
            .w(px(2.))
            .bg(Tone::Accent)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(-4.))
                    .w(px(10.))
                    .h(px(10.))
                    .rounded(px(radius::THUMB))
                    .bg(Tone::Accent),
            );
        let track = col()
            .id("timeline")
            .role(Role::Slider)
            .aria_label(format!("Playhead, {}", timecode(playhead.time())))
            .relative()
            .w_full()
            .gap(px(space::S))
            .child(probe)
            .child(self.ruler(duration))
            .child(self.clip_lane(duration, cx))
            .child(self.zoom_lane(duration, cx))
            .children(self.trimmed_shades(duration))
            .child(playhead_line)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| s.start_scrub(e.position.x, cx)),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(edge) = s.trimming {
                    s.trim_to(edge, e.position.x, cx);
                } else if s.scrubbing {
                    s.scrub_to(e.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.end_scrub(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.end_scrub(cx)),
            );
        Some(
            col()
                .w_full()
                .h(px(size::TIMELINE))
                .flex_none()
                .pt(px(space::M))
                .pb(px(space::L))
                .when(inset, |el| el.px(px(space::L)))
                .child(track),
        )
    }

    /// Time labels every step that leaves room for one, with unlabelled ticks between.
    fn ruler(&self, duration: f64) -> Div {
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        let step = tick_step(duration, self.lane_px.max(1.));
        let minor = step / TICK_DIVISIONS as f64;
        let count = (duration / minor).floor() as usize;
        let mut ruler = div().relative().w_full().h(px(size::RULER)).flex_none();
        for k in 0..=count {
            let t = k as f64 * minor;
            let major = k % TICK_DIVISIONS == 0;
            ruler = ruler.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(at(t))
                    .w(px(1.))
                    .h(px(if major { 6. } else { 3. }))
                    .bg(if major {
                        Tone::BorderStrong
                    } else {
                        Tone::Border
                    }),
            );
            if major {
                ruler = ruler.child(
                    mono(tick_label(t, step), font::SMALL, Tone::TextMuted)
                        .absolute()
                        .top_0()
                        .left(at(t))
                        .ml(px(space::XS)),
                );
            }
        }
        ruler
    }

    /// The kept span of the take as one clip, with a grip on each end: drag a grip to
    /// trim, I and O trim at the playhead. The source is never cut; the trim is saved
    /// with the look, and Reset keeps the whole take again.
    fn clip_lane(&self, duration: f64, cx: &Context<Self>) -> Div {
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        let (from, to) = self.kept().unwrap_or((0., duration));
        let trimmed = self.scene.trim.is_some();
        let grip = |edge: TrimEdge| {
            div()
                .id(match edge {
                    TrimEdge::Start => "trim-start",
                    TrimEdge::End => "trim-end",
                })
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(GRIP))
                // The clip's rounded, clipped corners shape the grips.
                .map(|el| match edge {
                    TrimEdge::Start => el.left_0(),
                    TrimEdge::End => el.right_0(),
                })
                .bg(Tone::OnClip.hsla().opacity(0.28))
                .hover(|style| style.bg(Tone::OnClip.hsla().opacity(0.55)))
                .cursor(CursorStyle::ResizeLeftRight)
                // Pointer-only handles; I and O do the same from the keyboard.
                .role(Role::Button)
                .aria_label(match edge {
                    TrimEdge::Start => "Trim the start",
                    TrimEdge::End => "Trim the end",
                })
                .aria_keyshortcuts(match edge {
                    TrimEdge::Start => "I",
                    TrimEdge::End => "O",
                })
                .tooltip(move |w, cx| {
                    Tooltip::new(match edge {
                        TrimEdge::Start => "Drag to trim the start (I)",
                        TrimEdge::End => "Drag to trim the end (O)",
                    })
                    .build(w, cx)
                })
                // The grip answers the press itself, so the timeline under it does
                // not start a scrub.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if s.busy() || s.opening {
                            return;
                        }
                        if s.playing() {
                            s.pause();
                        }
                        s.trimming = Some(edge);
                    }),
                )
        };
        let clip = row()
            .absolute()
            .top_0()
            .bottom_0()
            .left(at(from))
            .w(at(to - from))
            .min_w(px(2. * GRIP + 4.))
            .justify_center()
            .gap(px(space::S))
            .overflow_hidden()
            .rounded(px(radius::CONTROL))
            .bg(Tone::Clip)
            .hover(|style| style.bg(Tone::ClipHover))
            .child(small("Clip", Tone::OnClip))
            .child(mono(
                library::clock((to - from).round() as u64),
                font::SMALL,
                Tone::OnClip,
            ))
            .when(trimmed, |el| {
                // Drawn in the clip's own ink: a stock button's light label would not
                // read on the warm fill.
                el.child(
                    div()
                        .id("trim-reset")
                        .role(Role::Button)
                        .aria_label("Keep the whole take")
                        .px(px(space::XS))
                        .rounded(px(radius::CONTROL))
                        .cursor_pointer()
                        .hover(|style| style.bg(Tone::OnClip.hsla().opacity(0.14)))
                        .child(small("Reset", Tone::OnClip))
                        .tooltip(|w, cx| Tooltip::new("Keep the whole take").build(w, cx))
                        // Answered on press, like the grips, so the timeline under it
                        // does not start a scrub.
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if !s.busy() && !s.opening {
                                    s.reset_trim(cx);
                                }
                            }),
                        ),
                )
            })
            .child(grip(TrimEdge::Start))
            .child(grip(TrimEdge::End));
        div()
            .relative()
            .w_full()
            .h(px(size::CLIP))
            .flex_none()
            .child(clip)
    }

    /// The trimmed-off ends of the take, shaded across the ruler and every lane.
    fn trimmed_shades(&self, duration: f64) -> Vec<Div> {
        let Some((from, to)) = self.kept().filter(|_| self.scene.trim.is_some()) else {
            return Vec::new();
        };
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        let shade = || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .bg(Tone::Surface.hsla().opacity(0.7))
        };
        vec![shade().left_0().w(at(from)), shade().left(at(to)).right_0()]
    }

    /// Plan the open take's zoom segments again, after it opens or its look changes.
    /// They come from the pointer track read when the take opened, as export plans them.
    pub(super) fn refresh_zooms(&mut self) {
        self.zooms = self
            .pointer
            .as_ref()
            .map(|(pointer, duration)| {
                floe_core::auto_zoom_segments(pointer, &self.scene.zoom, *duration, 1)
            })
            .unwrap_or_default();
    }

    /// The zoom lane: a block for each segment the camera zooms in for. Pressing a
    /// block moves the playhead to where the camera starts moving in.
    fn zoom_lane(&self, duration: f64, cx: &Context<Self>) -> Div {
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        let lane = div()
            .relative()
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
                .bg(Tone::Zoom)
                .hover(|style| style.bg(Tone::ZoomHover))
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(tip.clone())
                .when(fits, |el| el.child(small(label, Tone::OnAccent)))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                // The block answers the press itself, so the timeline under it does
                // not start a drag.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        s.seek_to(start, cx);
                    }),
                )
        });
        lane.children(segments)
    }
}

#[cfg(test)]
mod tests {
    use super::{tick_label, tick_step};

    #[test]
    fn ruler_labels_leave_room_for_each_other() {
        // 30 s over 1200 px: 40 px a second, so 2 s steps (80 px) are the first wide enough.
        assert_eq!(tick_step(30., 1200.), 2.);
        // A short take on a wide window ticks every half second.
        assert_eq!(tick_step(3., 1200.), 0.5);
        // An hour on a narrow window falls back to ten minutes.
        assert_eq!(tick_step(3600., 300.), 600.);
    }

    #[test]
    fn ruler_labels_read_as_seconds_then_minutes() {
        assert_eq!(tick_label(1.5, 0.5), "1.5s");
        assert_eq!(tick_label(12., 2.), "12s");
        assert_eq!(tick_label(90., 30.), "1:30");
        assert_eq!(tick_label(600., 300.), "10:00");
    }
}
