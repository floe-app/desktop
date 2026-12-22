//! The playhead and the timeline: the transport row under the frame, and across the
//! bottom of the window a ruler, the clip and the zooms on one time scale, with the
//! playhead running through all of them. The position itself lives in `Playhead`.
use super::components::{CompactSlider, Toolbar};
use super::playhead::{Playhead, timecode};
use super::*;
use gpui::component::{ActiveTheme as _, slider::SliderEvent, tooltip::Tooltip};

/// Horizontal timeline magnification bounds (`1×` fits the whole take).
pub(super) const TIMELINE_ZOOM_MIN: f32 = 1.0;
pub(super) const TIMELINE_ZOOM_MAX: f32 = 8.0;

/// Spacing between labelled ticks on the ruler, in seconds; the first that leaves
/// enough room for a label is used.
const TICK_STEPS: [f64; 11] = [0.5, 1., 2., 5., 10., 15., 30., 60., 120., 300., 600.];
/// Narrowest gap between two labelled ticks, in pixels.
const TICK_GAP: f32 = 72.;
/// Unlabelled ticks between two labelled ones, plus one.
const TICK_DIVISIONS: usize = 5;
/// Least clear space between two ruler labels, so neighbours never read as one.
const LABEL_GAP: f32 = space::S;

/// Which side of its tick a ruler label is drawn on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabelSide {
    /// Starting just right of the tick: every label that has room.
    After,
    /// Ending just left of the tick: a label near the take's end, where the ruler
    /// has no room after it.
    Before,
}

/// Which end of the kept span a drag on the clip moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrimEdge {
    Start,
    End,
}

/// Width of the grips on the clip's ends.
const GRIP: f32 = 8.;
/// Width of the left and right resize grips on a zoom block.
const ZOOM_GRIP: f32 = 6.;

/// Narrowest a zoom block is drawn, so a zoom of a few frames can still be seen and
/// pressed.
const ZOOM_MIN: f32 = 4.;
/// Clear space between two zoom blocks that grew to show their labels, so they never
/// read as one.
const ZOOM_GAP: f32 = space::XXS;

/// Where a zoom block is drawn on the lane, in pixels from the lane's left edge, and
/// whether its label shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ZoomBlock {
    left: f32,
    width: f32,
    labelled: bool,
}

/// Lay out the zoom blocks on a lane `lane` pixels wide.
///
/// `spans` are the zooms' own extents in pixels, sorted and apart, as
/// `auto_zoom_segments` plans them; `needs` is the width each block's label takes
/// with the block's padding. A block is drawn over its own span. One too narrow for
/// its label, such as a single click on a long take, grows to fit it: rightwards
/// from its start, where pressing it seeks to, and leftwards only when the lane's end
/// or the next block leaves no room. It never grows past the middle of the gap to a
/// neighbour, so blocks keep their order and stay apart whichever grows. A block
/// that has no room for its label even so keeps its own width and shows only its
/// colour; its tooltip still names it.
fn zoom_blocks(spans: &[(f32, f32)], needs: &[f32], lane: f32) -> Vec<ZoomBlock> {
    spans
        .iter()
        .zip(needs)
        .enumerate()
        .map(|(i, (&(start, end), &need))| {
            let width = (end - start).max(ZOOM_MIN);
            if width >= need {
                return ZoomBlock {
                    left: start,
                    width,
                    labelled: true,
                };
            }
            // The free space this block may take: up to halfway to each neighbour, or
            // to the lane's ends, and never less than its own span.
            let floor = match i.checked_sub(1).map(|prev| spans[prev].1) {
                Some(prev_end) => (prev_end + start) / 2. + ZOOM_GAP / 2.,
                None => 0.,
            }
            .min(start);
            let ceiling = match spans.get(i + 1) {
                Some(&(next_start, _)) => (end + next_start) / 2. - ZOOM_GAP / 2.,
                None => lane,
            }
            .max(end);
            if ceiling - floor < need {
                return ZoomBlock {
                    left: start,
                    width,
                    labelled: false,
                };
            }
            ZoomBlock {
                left: start.min(ceiling - need).max(floor),
                width: need,
                labelled: true,
            }
        })
        .collect()
}

/// Width of `label` in `family` at the small size, to decide before layout whether it
/// fits where it is to go. Glyph advances are summed and rounded up; kerning is left
/// out, as it moves a label of a few characters by a fraction of a pixel that the
/// padding around it absorbs. `None` where the font has no glyph for a character.
fn label_width(label: &str, family: impl Into<SharedString>, cx: &App) -> Option<f32> {
    let text = cx.text_system();
    let font_id = text.resolve_font(&gpui::font(family.into()));
    let font_size = px(font::SMALL);
    label
        .chars()
        .try_fold(0., |width, ch| {
            text.advance(font_id, font_size, ch)
                .map(|advance| width + f32::from(advance.width))
                .ok()
        })
        .map(f32::ceil)
}

/// Place the ruler's labels on a ruler `lane` pixels wide.
///
/// `ticks` are the labelled ticks from left to right, each as its position in pixels
/// and its label's width. A label starts just after its tick. One too close to the
/// ruler's end for that, such as "7.5s" on a take 7.6 s long, ends just before its
/// tick instead, so it is never squeezed into the sliver left and broken one
/// character a line. Where that would run into the label before it, or past the
/// ruler's start, the label is left out; its tick still marks the time.
fn ruler_labels(ticks: &[(f32, f32)], lane: f32) -> Vec<Option<LabelSide>> {
    // Right edge of the last label placed.
    let mut taken = f32::NEG_INFINITY;
    ticks
        .iter()
        .map(|&(x, width)| {
            let after = x + space::XS;
            let before = x - space::XS - width;
            let (side, start) = if after + width <= lane && after >= taken + LABEL_GAP {
                (LabelSide::After, after)
            } else if before >= 0. && before >= taken + LABEL_GAP {
                (LabelSide::Before, before)
            } else {
                return None;
            };
            taken = start + width;
            Some(side)
        })
        .collect()
}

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

/// Active drag panning the zoomed timeline horizontally.
#[derive(Clone, Copy, Debug)]
pub(super) enum TimelinePan {
    /// Dragging the horizontal scrollbar thumb (`grab_offset` inside the thumb).
    Scrollbar { grab_offset: f32 },
    /// Dragging with the middle mouse button directly on the timeline.
    MiddleDrag { start_x: f32, start_scroll: f32 },
}

/// Minimum visible width of the horizontal scrollbar thumb so it stays easy to grab
/// even at maximum `8×` timeline zoom.
const SCROLLBAR_MIN_THUMB: f32 = 32.;
/// Height of the sleek horizontal scrollbar shown under the zoom lane when zoomed in.
const SCROLLBAR_H: f32 = 6.;

/// Maximum horizontal scroll offset in logical pixels for `viewport_px` at `zoom`.
fn max_scroll_x(viewport_px: f32, zoom: f32) -> f32 {
    if viewport_px <= 0.0 || zoom <= TIMELINE_ZOOM_MIN + 1e-4 {
        0.0
    } else {
        (viewport_px * (zoom - 1.0)).max(0.0)
    }
}

/// Computes the non-negative horizontal scroll distance (in logical pixels) that
/// keeps the playhead fraction `playhead_frac` centred inside `viewport_px` at
/// horizontal magnification `zoom`, clamped cleanly to `[0, max_scroll]`.
fn centered_scroll_x(viewport_px: f32, zoom: f32, playhead_frac: f32) -> f32 {
    let max_scroll = max_scroll_x(viewport_px, zoom);
    if max_scroll <= 0.0 {
        return 0.0;
    }
    let content = viewport_px * zoom;
    (playhead_frac.clamp(0.0, 1.0) * content - viewport_px / 2.0).clamp(0.0, max_scroll)
}

/// Computes the new scroll offset after changing zoom from `old_zoom` to `new_zoom`
/// while keeping the timestamp under `cursor_in_vp` stationary on screen.
fn cursor_anchored_scroll_x(
    old_scroll: f32,
    viewport_px: f32,
    old_zoom: f32,
    new_zoom: f32,
    cursor_in_vp: f32,
) -> f32 {
    let max_scroll = max_scroll_x(viewport_px, new_zoom);
    if max_scroll <= 0.0 || old_zoom <= 0.0 {
        return 0.0;
    }
    let cursor = cursor_in_vp.clamp(0.0, viewport_px);
    let frac = ((old_scroll + cursor) / (viewport_px * old_zoom)).clamp(0.0, 1.0);
    (frac * viewport_px * new_zoom - cursor).clamp(0.0, max_scroll)
}

/// Advances or rewinds `scroll_x` only when the playhead approaches or leaves the
/// visible viewport window, keeping a comfortable margin from both edges.
///
/// While something on the timeline is `held` it stays where it is: moving it would put
/// another time under a pointer that has not moved, and the drag would follow.
fn follow_playhead_scroll_x(
    scroll_x: f32,
    viewport_px: f32,
    zoom: f32,
    playhead_frac: f32,
    held: bool,
) -> f32 {
    let max_scroll = max_scroll_x(viewport_px, zoom);
    if max_scroll <= 0.0 {
        return 0.0;
    }
    if held {
        return scroll_x.clamp(0.0, max_scroll);
    }
    let px_pos = playhead_frac.clamp(0.0, 1.0) * viewport_px * zoom;
    let margin = (viewport_px * 0.12).min(48.0);
    let scroll = scroll_x.clamp(0.0, max_scroll);
    if px_pos < scroll + margin {
        (px_pos - margin).clamp(0.0, max_scroll)
    } else if px_pos > scroll + viewport_px - margin {
        (px_pos - viewport_px + margin).clamp(0.0, max_scroll)
    } else {
        scroll
    }
}

/// Horizontal scrollbar thumb `(left_px, width_px)` inside `viewport_px`.
fn scrollbar_thumb(scroll_x: f32, viewport_px: f32, zoom: f32) -> (f32, f32) {
    let max_scroll = max_scroll_x(viewport_px, zoom);
    if viewport_px <= 0.0 || max_scroll <= 0.0 {
        return (0.0, viewport_px.max(0.0));
    }
    let width = (viewport_px / zoom).clamp(SCROLLBAR_MIN_THUMB.min(viewport_px), viewport_px);
    let travel = (viewport_px - width).max(0.0);
    let ratio = (scroll_x / max_scroll).clamp(0.0, 1.0);
    (ratio * travel, width)
}

/// Inverse of [`scrollbar_thumb`]: converts a dragged thumb left edge back to scroll X.
fn scroll_from_thumb_left(thumb_left: f32, thumb_width: f32, viewport_px: f32, zoom: f32) -> f32 {
    let max_scroll = max_scroll_x(viewport_px, zoom);
    let travel = (viewport_px - thumb_width).max(0.0);
    if max_scroll <= 0.0 || travel <= 0.0 {
        return 0.0;
    }
    (thumb_left.clamp(0.0, travel) / travel) * max_scroll
}

impl Studio {
    fn timeline_viewport_px(&self) -> f32 {
        self.timeline_viewport
            .map_or(0.0, |b| f32::from(b.size.width))
    }

    fn playhead_frac(&self) -> f32 {
        self.playhead
            .map_or(0.0, |p| p.time() / p.duration().max(f64::EPSILON)) as f32
    }

    /// Applies horizontal timeline zoom (`1.0..=8.0`), anchoring scroll around the
    /// playhead so zooming in via the slider focuses right on the current frame.
    pub(super) fn set_timeline_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(TIMELINE_ZOOM_MIN, TIMELINE_ZOOM_MAX);
        if (zoom - self.timeline_zoom).abs() < 1e-4 {
            return;
        }
        self.timeline_zoom = zoom;
        let vp = self.timeline_viewport_px();
        self.timeline_scroll_x = centered_scroll_x(vp, zoom, self.playhead_frac());
        cx.notify();
    }

    /// Zooms the timeline anchored to the exact timestamp under window X coordinate
    /// `cursor_x` (used for `Ctrl+Scroll`).
    fn zoom_timeline_at_cursor(
        &mut self,
        next_zoom: f32,
        cursor_x: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = next_zoom.clamp(TIMELINE_ZOOM_MIN, TIMELINE_ZOOM_MAX);
        if (next - self.timeline_zoom).abs() < 1e-4 {
            return;
        }
        let vp = self.timeline_viewport_px();
        let cursor_in_vp = self
            .timeline_viewport
            .map_or(vp / 2.0, |b| f32::from(cursor_x - b.origin.x));
        self.timeline_scroll_x = cursor_anchored_scroll_x(
            self.timeline_scroll_x,
            vp,
            self.timeline_zoom,
            next,
            cursor_in_vp,
        );
        self.timeline_zoom = next;
        self.timeline_zoom_slider
            .update(cx, |slider, cx| slider.set_value(next, w, cx));
        cx.notify();
    }

    /// Scrolls the zoomed timeline horizontally by `delta_px` (positive moves right,
    /// later in time).
    fn scroll_timeline_by(&mut self, delta_px: f32, cx: &mut Context<Self>) {
        let max_scroll = max_scroll_x(self.timeline_viewport_px(), self.timeline_zoom);
        if max_scroll <= 0.0 {
            return;
        }
        let next = (self.timeline_scroll_x + delta_px).clamp(0.0, max_scroll);
        if (next - self.timeline_scroll_x).abs() > 0.25 {
            self.timeline_scroll_x = next;
            cx.notify();
        }
    }

    /// Ensures the playhead stays comfortably inside the visible viewport when zoomed,
    /// unless a zoom, a cut or an end of the clip is being dragged.
    pub(super) fn keep_playhead_visible(&mut self) {
        let vp = self.timeline_viewport_px();
        self.timeline_scroll_x = follow_playhead_scroll_x(
            self.timeline_scroll_x,
            vp,
            self.timeline_zoom,
            self.playhead_frac(),
            self.zoom_drag.is_some() || self.cut_drag.is_some() || self.trimming.is_some(),
        );
    }

    /// Resets horizontal timeline zoom back to `1×` (fit whole take) and syncs the
    /// transport bar slider.
    pub(super) fn reset_timeline_zoom(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.timeline_zoom = TIMELINE_ZOOM_MIN;
        self.timeline_scroll_x = 0.0;
        self.timeline_pan = None;
        self.timeline_zoom_slider
            .update(cx, |s, cx| s.set_value(TIMELINE_ZOOM_MIN, w, cx));
        cx.notify();
    }

    /// Handles changes from the transport bar's horizontal timeline zoom slider.
    pub(super) fn turn_timeline_zoom(&mut self, e: &SliderEvent, cx: &mut Context<Self>) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = e;
        self.set_timeline_zoom(value.start(), cx);
    }

    fn begin_scrollbar_drag(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.busy() || self.opening {
            return;
        }
        let Some(bounds) = self.timeline_viewport else {
            return;
        };
        self.zoom_hover_t = None;
        self.clip_hover_t = None;
        let vp: f32 = bounds.size.width.into();
        let rel_x: f32 = (x - bounds.origin.x).into();
        let (thumb_left, thumb_w) = scrollbar_thumb(self.timeline_scroll_x, vp, self.timeline_zoom);
        let grab_offset = if rel_x >= thumb_left && rel_x <= thumb_left + thumb_w {
            rel_x - thumb_left
        } else {
            // Clicked on the track outside the thumb: jump the thumb centre there.
            let target_left = rel_x - thumb_w / 2.0;
            self.timeline_scroll_x =
                scroll_from_thumb_left(target_left, thumb_w, vp, self.timeline_zoom);
            thumb_w / 2.0
        };
        self.timeline_pan = Some(TimelinePan::Scrollbar { grab_offset });
        cx.notify();
    }

    fn begin_middle_pan(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.busy()
            || self.opening
            || max_scroll_x(self.timeline_viewport_px(), self.timeline_zoom) <= 0.0
        {
            return;
        }
        self.zoom_hover_t = None;
        self.clip_hover_t = None;
        self.timeline_pan = Some(TimelinePan::MiddleDrag {
            start_x: f32::from(x),
            start_scroll: self.timeline_scroll_x,
        });
        cx.notify();
    }

    fn drag_timeline_pan(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(pan) = self.timeline_pan else {
            return;
        };
        let vp = self.timeline_viewport_px();
        let max_scroll = max_scroll_x(vp, self.timeline_zoom);
        let next = match pan {
            TimelinePan::Scrollbar { grab_offset } => {
                let Some(bounds) = self.timeline_viewport else {
                    return;
                };
                let (_, thumb_w) = scrollbar_thumb(self.timeline_scroll_x, vp, self.timeline_zoom);
                let rel_x: f32 = (x - bounds.origin.x).into();
                scroll_from_thumb_left(rel_x - grab_offset, thumb_w, vp, self.timeline_zoom)
            }
            TimelinePan::MiddleDrag {
                start_x,
                start_scroll,
            } => (start_scroll - (f32::from(x) - start_x)).clamp(0.0, max_scroll),
        };
        if (next - self.timeline_scroll_x).abs() > 0.25 {
            self.timeline_scroll_x = next;
            cx.notify();
        }
    }

    fn finish_timeline_pan(&mut self, cx: &mut Context<Self>) {
        if self.timeline_pan.take().is_some() {
            cx.notify();
        }
    }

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
        let moved = self.clamp_to_kept_dir(forward) || moved;
        self.keep_playhead_visible();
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
            self.keep_playhead_visible();
            self.show_still(cx);
            cx.notify();
        }
    }

    /// The outer span of the open take that plays and exports, in seconds.
    pub(super) fn kept(&self) -> Option<(f64, f64)> {
        self.playhead.map(|p| self.scene().kept(p.duration()))
    }

    /// Keep the playhead inside one of the kept clip segments, snapping forward across
    /// cut gaps by default. Returns `true` when it had to move.
    pub(super) fn clamp_to_kept(&mut self) -> bool {
        self.clamp_to_kept_dir(true)
    }

    /// Keep the playhead inside one of the kept clip segments, choosing which side of
    /// an interior cut gap to land on via `prefer_forward`.
    pub(super) fn clamp_to_kept_dir(&mut self, prefer_forward: bool) -> bool {
        let segments = self.kept_segments();
        self.playhead
            .as_mut()
            .is_some_and(|p| p.settle(&segments, prefer_forward))
    }

    /// Set the kept span to `start..end` seconds; a span that covers the whole take
    /// clears the trim. Rejects candidate trims that would leave less than
    /// `Scene::MIN_KEPT` after interior cuts so cut-out regions never resurface.
    fn set_trim(&mut self, start: f64, end: f64) {
        let Some(playhead) = self.playhead else {
            return;
        };
        let duration = playhead.duration();
        let frame = 1. / f64::from(playhead.fps());
        let next_trim = if start <= frame && end >= duration - frame {
            None
        } else {
            let probe = Scene {
                trim: Some(floe_core::Trim { start, end }),
                ..Scene::default()
            };
            let (s, e) = probe.kept(duration);
            Some(floe_core::Trim { start: s, end: e })
        };
        if !self.scene.cuts.is_empty() {
            let candidate_kept = match next_trim {
                Some(t) => (t.start, t.end),
                None => (0., duration),
            };
            let span = (candidate_kept.1 - candidate_kept.0).max(0.);
            let removed: f64 = self
                .scene
                .cuts
                .iter()
                .map(|c| {
                    let s = c.start.clamp(candidate_kept.0, candidate_kept.1);
                    let e = c.end.clamp(s, candidate_kept.1);
                    (e - s).max(0.)
                })
                .sum();
            let min_kept = Scene::MIN_KEPT.min(span);
            if span - removed + 1e-6 < min_kept {
                return;
            }
        }
        self.scene.trim = next_trim;
    }

    /// Save the trim with the rest of the look, pruning cuts that fell completely
    /// outside the committed trim so stale cuts never linger on disk.
    fn save_trim(&mut self, cx: &mut Context<Self>) {
        if let Some(kept) = self.kept()
            && !self.scene.cuts.is_empty()
        {
            self.scene.cuts = floe_core::normalize_cuts(self.scene.cuts.clone(), kept);
        }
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
        if self.kept() == Some((from, to)) {
            return;
        }
        // The kept span ends before the frame of its end, so the playhead leaves it.
        let moved = self.clamp_to_kept();
        if edge == TrimEdge::End {
            // Playback has its own copy of the look and would run on past the new end.
            self.pause(cx);
        }
        if moved {
            self.show_still(cx);
        }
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
        let segments = self.kept_segments();
        if let Some(playhead) = self.playhead.as_mut() {
            playhead.go_to_edge(edge, &segments);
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
    /// where it ends. Pressing outside a zoom block clears any zoom selection.
    fn start_scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.recording().is_some() || self.opening || self.playhead.is_none() {
            return;
        }
        self.selected_zoom = None;
        if self.playing() {
            self.pause(cx);
            self.resume_after_scrub = true;
        }
        self.scrubbing = true;
        self.scrub_to(x, cx);
    }

    fn end_scrub(&mut self, cx: &mut Context<Self>) {
        if self.cut_drag.is_some() {
            self.finish_cut_drag(cx);
            return;
        }
        if self.zoom_drag.is_some() {
            self.finish_zoom_drag(cx);
            return;
        }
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

    /// The transport row under the frame: time and facts on the left, playback
    /// transport centred, and Reset (when edited), the unboxed Scissors cut tool
    /// and horizontal timeline zoom slider on the right.
    pub(super) fn transport_row(&self, cx: &Context<Self>) -> Option<Toolbar> {
        let playhead = self.playhead?;
        let take = self.selected()?;
        let bar = Toolbar::new("transport", "Playback");
        // While recording, the row keeps its place but not the take open before:
        // its time and facts would read as the recording's.
        if self.recording().is_some() {
            return Some(bar);
        }
        let playing = self.playing();
        let still = self.busy() || self.opening || playhead.last() == 0;
        let to_start = IconButton::new("to-start", IconName::SkipBack, "Go to the start")
            .keys("home")
            .disabled(still)
            .on_click(cx.listener(|s, _, _, cx| s.seek_to(0., cx)));
        let (icon, tip) = if playing {
            (IconName::Pause, "Pause")
        } else {
            (IconName::Play, "Play from the playhead")
        };
        let play = IconButton::new("play", icon, tip)
            .keys("space")
            .disabled(still)
            .on_click(cx.listener(|s, _, _, cx| s.toggle_play(cx)));
        let to_end = IconButton::new("to-end", IconName::SkipForward, "Go to the end")
            .keys("end")
            .disabled(still)
            .on_click(cx.listener(|s, _, _, cx| s.seek_to_end(cx)));

        // Unboxed Scissors toggle matching the vertical inspector rail tabs: no box
        // or resting border; accent icon colour signals Cut mode is active.
        let cut_active = self.cut_mode;
        let cut_tip = if cut_active {
            if self.cut_pending_start.is_some() {
                "Click end point to cut fragment, or press Escape"
            } else {
                "Drag across the clip (or click start & end) to cut"
            }
        } else {
            "Cut a fragment from the track"
        };
        let cut_key = if cut_active { "escape" } else { "c" };
        let (cut_tone, cut_hover_tone) = if cut_active {
            (Tone::Accent, Tone::AccentHover)
        } else {
            (Tone::TextMuted, Tone::Text)
        };
        let cut_tool = div()
            .id("cut-tool")
            .group("cut-tool")
            .role(Role::Button)
            .aria_toggled(cut_active.into())
            .aria_label("Cut fragment")
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(size::CONTROL))
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(transparent_black())
            .when(still, |el| el.opacity(opacity::DISABLED))
            .when(!still, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(Tone::Hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _: &MouseDownEvent, w, cx| {
                            w.prevent_default();
                            s.toggle_cut_mode(cx);
                        }),
                    )
            })
            .child(
                svg()
                    .path(IconName::Scissors.path())
                    .flex_none()
                    .size(px(size::ICON))
                    .text_color(cut_tone)
                    .when(!still, |el| {
                        el.group_hover("cut-tool", move |s| s.text_color(cut_hover_tone))
                    }),
            )
            .tooltip(ui::tooltip(cut_tip, Some(cut_key)));

        let zoomed = self.timeline_zoom > TIMELINE_ZOOM_MIN + 0.01;
        let zoom_tip = if zoomed {
            format!(
                "Timeline zoom {:.1}\u{00d7} \u{00b7} Click to fit",
                self.timeline_zoom
            )
        } else {
            "Zoom timeline (1\u{00d7} \u{2013} 8\u{00d7})".to_owned()
        };
        let zoom_icon = div()
            .id("timeline-zoom-reset")
            .group("tz-icon")
            .role(Role::Button)
            .aria_label(zoom_tip.clone())
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(size::CONTROL_SMALL))
            .rounded(px(radius::CONTROL))
            .when(!still && zoomed, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(Tone::Hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _: &MouseDownEvent, w, cx| {
                            w.prevent_default();
                            s.reset_timeline_zoom(w, cx);
                        }),
                    )
            })
            .child(
                svg()
                    .path(IconName::MoveHorizontal.path())
                    .flex_none()
                    .size(px(size::ICON_SMALL))
                    .text_color(if zoomed {
                        Tone::Accent
                    } else {
                        Tone::TextMuted
                    }),
            )
            .tooltip(move |w, cx| Tooltip::new(zoom_tip.clone()).build(w, cx));

        let zoom_slider = CompactSlider::new(
            &self.timeline_zoom_slider,
            "Timeline zoom",
            size::TIMELINE_ZOOM_SLIDER,
        )
        .disabled(still);

        let kept_len = self.kept_duration();
        let time = if self.has_clip_edits() {
            format!(
                "{} / {} \u{00b7} {}",
                timecode(playhead.time()),
                timecode(playhead.duration()),
                library::duration(kept_len)
            )
        } else {
            format!(
                "{} / {}",
                timecode(playhead.time()),
                timecode(playhead.duration())
            )
        };
        let mut facts = Vec::new();
        if let Some((w, h)) = take.size {
            facts.push(format!("{w}\u{00d7}{h}"));
        }
        if let Some(info) = take.info {
            facts.push(format!("{} fps", info.fps));
        }
        let facts = small(facts.join(" \u{00b7} "), Tone::TextMuted)
            .min_w_0()
            .truncate();

        let reset_edits = (self.has_clip_edits() && !still).then(|| {
            div()
                .id("reset-clip-edits")
                .group("reset-edits")
                .role(Role::Button)
                .aria_label("Reset trim and cuts")
                .flex()
                .items_center()
                .gap(px(space::XS))
                .px(px(space::S))
                .h(px(size::CONTROL_SMALL))
                .rounded(px(radius::CONTROL))
                .cursor_pointer()
                .hover(|s| s.bg(Tone::Hover))
                .child(
                    svg()
                        .path(IconName::RotateCcw.path())
                        .flex_none()
                        .size(px(size::ICON_SMALL))
                        .text_color(Tone::TextMuted)
                        .group_hover("reset-edits", |s| s.text_color(Tone::Text)),
                )
                .child(
                    small("Reset", Tone::TextMuted)
                        .group_hover("reset-edits", |s| s.text_color(Tone::Text)),
                )
                .tooltip(ui::tooltip("Restore trimmed ends and cut fragments", None))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _: &MouseDownEvent, w, cx| {
                        w.prevent_default();
                        s.reset_clip_edits(cx);
                    }),
                )
        });

        let tools_divider = div()
            .w(px(size::HAIRLINE))
            .h(px(size::ICON_SMALL))
            .bg(Tone::BorderStrong);

        Some(
            bar.leading(
                row()
                    .min_w_0()
                    .gap(px(space::M))
                    .child(mono(time, font::SMALL, Tone::TextMuted).flex_none())
                    .child(facts),
            )
            .center(to_start)
            .center(play)
            .center(to_end)
            .trailing(
                row()
                    .flex_none()
                    .gap(px(space::S))
                    .children(reset_edits)
                    .child(cut_tool)
                    .child(tools_divider)
                    .child(row().gap(px(space::XS)).child(zoom_icon).child(zoom_slider)),
            ),
        )
    }

    /// The timeline across the bottom of the window: the ruler, the clip and the
    /// zooms on one time scale, and the playhead through all three. Scales horizontally
    /// with `timeline_zoom` inside a clipped viewport with wheel/trackpad scrolling,
    /// cursor-anchored Ctrl+Scroll zooming, middle-click drag panning, playhead
    /// auto-follow and a sleek draggable horizontal scrollbar when zoomed past 1×.
    pub(super) fn timeline_panel(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let playhead = self.playhead?;
        let band = col()
            .id("timeline-band")
            .w_full()
            .h(px(size::TIMELINE))
            .flex_none()
            .border_t_1()
            .border_color(Tone::Border)
            .pt(px(space::S))
            .pb(px(space::XXS))
            .px(px(space::L));
        // While recording, the band keeps its height and its lanes, empty, where the
        // new take lands when it is saved; nothing of the take open before stays.
        if self.recording().is_some() {
            let lane = |height: f32| {
                div()
                    .w_full()
                    .h(px(height))
                    .flex_none()
                    .rounded(px(radius::CONTROL))
                    .bg(Tone::Surface)
                    .border_1()
                    .border_color(Tone::Border)
            };
            return Some(
                band.child(
                    col()
                        .w_full()
                        .gap(px(space::S))
                        .child(div().w_full().h(px(size::RULER)).flex_none())
                        .child(lane(size::CLIP))
                        .child(lane(size::LANE)),
                ),
            );
        }
        let duration = playhead.duration().max(f64::EPSILON);
        let at = move |t: f64| relative((t / duration).clamp(0., 1.) as f32);

        let vp_entity = cx.entity().downgrade();
        let viewport_probe = gpui::canvas(
            move |bounds, _, cx| {
                vp_entity
                    .update(cx, |s, cx| {
                        if s.timeline_viewport != Some(bounds) {
                            let vp: f32 = bounds.size.width.into();
                            s.timeline_viewport = Some(bounds);
                            let max_s = max_scroll_x(vp, s.timeline_zoom);
                            s.timeline_scroll_x = s.timeline_scroll_x.clamp(0.0, max_s);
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

        // Reports the scaled track's laid-out bounds (including scroll offset), so
        // every drag, hover and label measurement stays pixel-exact when zoomed in.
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
                    .left(px(-3.))
                    .w(px(8.))
                    .h(px(10.))
                    .rounded(px(4.))
                    .bg(Tone::Accent),
            );
        let vp_px = self.timeline_viewport_px();
        let is_zoomed = self.timeline_zoom > TIMELINE_ZOOM_MIN + 0.001 && vp_px > 0.;
        let scroll_x = self
            .timeline_scroll_x
            .clamp(0.0, max_scroll_x(vp_px, self.timeline_zoom));
        let zoomed_width = is_zoomed.then(|| (vp_px * self.timeline_zoom).round());
        let panning = matches!(self.timeline_pan, Some(TimelinePan::MiddleDrag { .. }));

        let track = col()
            .id("timeline")
            .role(Role::Slider)
            .aria_label(format!("Playhead, {}", timecode(playhead.time())))
            .relative()
            .map(|el| match zoomed_width {
                Some(w) => el.w(px(w)).ml(px(-scroll_x)).flex_none(),
                None => el.w_full(),
            })
            .when(panning, |el| el.cursor(CursorStyle::ClosedHand))
            .gap(px(space::S))
            .child(probe)
            .child(self.ruler(duration, cx))
            .child(self.clip_lane(duration, cx))
            .child(self.zoom_lane(duration, cx))
            .children(self.trimmed_shades(duration))
            .child(playhead_line)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| s.start_scrub(e.position.x, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    s.begin_middle_pan(e.position.x, cx);
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.timeline_pan.is_some() {
                    s.drag_timeline_pan(e.position.x, cx);
                } else if s.cut_drag.is_some() {
                    s.drag_cut_to(e.position.x, cx);
                } else if s.zoom_drag.is_some() {
                    s.drag_zoom_to(e.position.x, cx);
                } else if let Some(edge) = s.trimming {
                    s.trim_to(edge, e.position.x, cx);
                } else if s.scrubbing {
                    s.scrub_to(e.position.x, cx);
                } else if s.cut_mode {
                    s.hover_clip_at(e.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.end_scrub(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.end_scrub(cx)),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.finish_timeline_pan(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Middle,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.finish_timeline_pan(cx)),
            );

        let viewport = div()
            .id("timeline-scroll")
            .relative()
            .w_full()
            .overflow_hidden()
            .on_scroll(cx.listener(|s, e: &ScrollEvent, w, cx| {
                let delta = e.delta.pixel_delta(px(36.));
                let dx: f32 = delta.x.into();
                let dy: f32 = delta.y.into();
                if e.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    let step = if dy > 0. { 0.5 } else { -0.5 };
                    s.zoom_timeline_at_cursor(s.timeline_zoom + step, e.position.x, w, cx);
                } else if s.timeline_zoom > TIMELINE_ZOOM_MIN + 0.001 {
                    // Translate both horizontal trackpad swipes and standard vertical
                    // mouse wheels into smooth horizontal timeline panning.
                    cx.stop_propagation();
                    let primary = if dx.abs() > dy.abs() { dx } else { dy };
                    s.scroll_timeline_by(-primary, cx);
                }
            }))
            .child(viewport_probe)
            .child(track);

        let scrollbar_dragging = matches!(self.timeline_pan, Some(TimelinePan::Scrollbar { .. }));
        let scrollbar = if is_zoomed {
            let (thumb_left, thumb_w) = scrollbar_thumb(scroll_x, vp_px, self.timeline_zoom);
            div()
                .id("timeline-scrollbar")
                .group("timeline-sb")
                .relative()
                .w_full()
                .h(px(SCROLLBAR_H))
                .mt(px(space::XS))
                .flex_none()
                .rounded_full()
                .bg(Tone::Surface)
                .cursor_pointer()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(thumb_left))
                        .w(px(thumb_w))
                        .rounded_full()
                        .bg(if scrollbar_dragging {
                            Tone::Accent
                        } else {
                            Tone::Raised
                        })
                        .when(!scrollbar_dragging, |el| {
                            el.group_hover("timeline-sb", |s| s.bg(Tone::RaisedHover))
                        }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        s.begin_scrollbar_drag(e.position.x, cx);
                    }),
                )
        } else {
            // Reserve the 6 px slot at 1× so zooming in never shifts layout height.
            div()
                .id("timeline-scrollbar-slot")
                .w_full()
                .h(px(SCROLLBAR_H))
                .mt(px(space::XS))
                .flex_none()
        };

        let band = band
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.timeline_pan.is_some() {
                    s.drag_timeline_pan(e.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.finish_timeline_pan(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _: &MouseUpEvent, _, cx| s.finish_timeline_pan(cx)),
            )
            .child(viewport)
            .child(scrollbar);

        Some(band)
    }

    /// Time labels every step that leaves room for one, with unlabelled ticks between.
    /// A label near the take's end sits before its tick; see `ruler_labels`.
    fn ruler(&self, duration: f64, cx: &Context<Self>) -> Div {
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
                    .h(px(if major { 7. } else { 3. }))
                    .bg(if major {
                        Tone::BorderStrong
                    } else {
                        Tone::Border
                    }),
            );
        }
        // Labels are placed in pixels, so they wait for the probe to measure the
        // ruler: one frame after the timeline first appears.
        if self.lane_px <= 0. {
            return ruler;
        }
        let labels: Vec<(f64, String)> = (0..=count / TICK_DIVISIONS)
            .map(|k| {
                let t = (k * TICK_DIVISIONS) as f64 * minor;
                (t, tick_label(t, step))
            })
            .collect();
        let ticks: Vec<(f32, f32)> = labels
            .iter()
            .map(|(t, label)| {
                // A monospace glyph is narrower than its size, so where the font lacks
                // one the label is taken as one size per character, never too narrow.
                let width = label_width(label, mono_font(), cx)
                    .unwrap_or(label.chars().count() as f32 * font::SMALL);
                ((t / duration).clamp(0., 1.) as f32 * self.lane_px, width)
            })
            .collect();
        let sides = ruler_labels(&ticks, self.lane_px);
        for ((t, label), side) in labels.into_iter().zip(sides) {
            let Some(side) = side else { continue };
            // The label never wraps: a label that does not fit is moved or left out
            // above, not broken one character a line.
            let label = mono(label, font::SMALL, Tone::TextMuted)
                .absolute()
                .top_0()
                .whitespace_nowrap();
            ruler = ruler.child(match side {
                LabelSide::After => label.left(at(t)).ml(px(space::XS)),
                LabelSide::Before => label
                    .right(relative(1. - (t / duration).clamp(0., 1.) as f32))
                    .mr(px(space::XS)),
            });
        }
        // Dim interior cut-out spans on the ruler too so removed ranges align cleanly.
        for cut in self.scene().resolved_cuts(duration) {
            ruler = ruler.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(at(cut.start))
                    .w(at(cut.duration()))
                    .bg(Tone::Canvas.hsla().opacity(0.62)),
            );
        }
        ruler
    }

    /// Sculpted multi-segment clip lane: shows each kept clip piece with tactile inner
    /// edge grips (outer trim handles + interior cut edge handles), interactive cut
    /// gaps that can be restored in one click, and the live Scissors cut-selection
    /// preview when Cut mode is armed.
    fn clip_lane(&self, duration: f64, cx: &Context<Self>) -> Stateful<Div> {
        let locked = self.busy() || self.opening;
        let cut_mode = self.cut_mode && !locked;
        let lane_px = self.lane_px;
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);
        let (outer_from, outer_to) = self.kept().unwrap_or((0., duration));
        let segments = self.kept_segments();
        let cuts = self.scene().resolved_cuts(duration);

        let pill_grip = |id: ElementId,
                         on_left: bool,
                         label: String,
                         tip: &'static str,
                         keys: Option<&'static str>,
                         on_press: Box<
            dyn Fn(&mut Self, &MouseDownEvent, &mut Window, &mut Context<Self>),
        >| {
            div()
                .id(id)
                .group("clip-grip")
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(GRIP + 2.))
                .flex()
                .items_center()
                .justify_center()
                .map(|el| if on_left { el.left_0() } else { el.right_0() })
                .cursor(CursorStyle::ResizeLeftRight)
                .role(Role::Button)
                .aria_label(label)
                .when_some(keys, |el, k| el.aria_keyshortcuts(k))
                .tooltip(ui::tooltip(tip, keys))
                .child(
                    div()
                        .w(px(2.))
                        .h(px(14.))
                        .rounded_full()
                        .bg(Tone::OnClip.hsla().opacity(0.35))
                        .group_hover("clip-grip", |s| s.bg(Tone::OnClip.hsla().opacity(0.85))),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e, w, cx| {
                        cx.stop_propagation();
                        on_press(s, e, w, cx);
                    }),
                )
        };

        let clip_blocks = segments
            .iter()
            .enumerate()
            .map(|(i, &(seg_start, seg_end))| {
                let seg_len = (seg_end - seg_start).max(0.0);
                let seg_px = if lane_px > 0. {
                    (seg_len / duration) as f32 * lane_px
                } else {
                    200.
                };
                let clock = library::duration(seg_len);
                let left_cut = cuts.iter().position(|c| (c.end - seg_start).abs() <= 1e-4);
                let right_cut = cuts.iter().position(|c| (c.start - seg_end).abs() <= 1e-4);
                let is_outer_start = left_cut.is_none() && (seg_start - outer_from).abs() <= 1e-4;
                let is_outer_end = right_cut.is_none() && (seg_end - outer_to).abs() <= 1e-4;
                let can_grip = !locked && !cut_mode && seg_px >= 2. * GRIP + 10.;

                let left_handle = can_grip.then(|| {
                    if let Some(cut_idx) = left_cut {
                        pill_grip(
                            ("cut-end-grip", cut_idx).into(),
                            true,
                            "Adjust cut end".to_owned(),
                            "Drag to adjust where the cut ends",
                            None,
                            Box::new(move |s, _, _, cx| {
                                s.begin_cut_resize(cut_idx, floe_core::CutEdge::End, cx);
                            }),
                        )
                    } else {
                        let id = if is_outer_start {
                            "trim-start".into()
                        } else {
                            ("clip-start-grip", i).into()
                        };
                        pill_grip(
                            id,
                            true,
                            "Trim the start".to_owned(),
                            "Drag to trim the start",
                            Some("i"),
                            Box::new(|s, _, _, cx| {
                                if !s.busy() && !s.opening {
                                    if s.playing() {
                                        s.pause(cx);
                                    }
                                    s.trimming = Some(TrimEdge::Start);
                                }
                            }),
                        )
                    }
                });

                let right_handle = can_grip.then(|| {
                    if let Some(cut_idx) = right_cut {
                        pill_grip(
                            ("cut-start-grip", cut_idx).into(),
                            false,
                            "Adjust cut start".to_owned(),
                            "Drag to adjust where the cut starts",
                            None,
                            Box::new(move |s, _, _, cx| {
                                s.begin_cut_resize(cut_idx, floe_core::CutEdge::Start, cx);
                            }),
                        )
                    } else {
                        let id = if is_outer_end {
                            "trim-end".into()
                        } else {
                            ("clip-end-grip", i).into()
                        };
                        pill_grip(
                            id,
                            false,
                            "Trim the end".to_owned(),
                            "Drag to trim the end",
                            Some("o"),
                            Box::new(|s, _, _, cx| {
                                if !s.busy() && !s.opening {
                                    if s.playing() {
                                        s.pause(cx);
                                    }
                                    s.trimming = Some(TrimEdge::End);
                                }
                            }),
                        )
                    }
                });

                let clip_tip = format!(
                    "Clip \u{00b7} {} \u{2013} {} ({:.1}s)",
                    timecode(seg_start),
                    timecode(seg_end),
                    seg_len
                );

                row()
                    .id(("clip-seg", i))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(at(seg_start))
                    .w(at(seg_len))
                    .min_w(px(6.))
                    .justify_center()
                    .gap(px(space::XS))
                    .px(px(space::M))
                    .overflow_hidden()
                    .rounded(px(radius::CONTROL))
                    .bg(Tone::Clip)
                    .border_1()
                    .border_color(Tone::OnClip.hsla().opacity(0.22))
                    .when(!cut_mode, |el| el.hover(|s| s.bg(Tone::ClipHover)))
                    .when(seg_px >= 104., |el| {
                        el.child(
                            svg()
                                .path(IconName::Film.path())
                                .flex_none()
                                .size(px(size::ICON_SMALL))
                                .text_color(Tone::OnClip.hsla().opacity(0.75)),
                        )
                        .child(small("Clip", Tone::OnClip).font_weight(FontWeight::MEDIUM))
                        .child(mono(
                            clock.clone(),
                            font::SMALL,
                            Tone::OnClip,
                        ))
                    })
                    .when((46. ..104.).contains(&seg_px), |el| {
                        el.child(mono(clock, font::SMALL, Tone::OnClip))
                    })
                    .tooltip(move |w, cx| Tooltip::new(clip_tip.clone()).build(w, cx))
                    .children(left_handle)
                    .children(right_handle)
            });

        // Interactive dark cut gaps between split clips with a quiet restore `×` button.
        let cut_gaps = cuts.iter().enumerate().map(|(idx, cut)| {
            let gap_len = cut.duration();
            let gap_px = if lane_px > 0. {
                (gap_len / duration) as f32 * lane_px
            } else {
                0.
            };
            let restore_tip = format!("Restore cut fragment ({gap_len:.1}s)");
            div()
                .id(("cut-gap", idx))
                .group("cut-gap")
                .role(Role::Button)
                .aria_label(restore_tip.clone())
                .absolute()
                .top(px(space::XXS))
                .bottom(px(space::XXS))
                .left(at(cut.start))
                .w(at(gap_len))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::THUMB))
                .bg(Tone::Canvas.hsla().opacity(0.85))
                .border_1()
                .border_color(Tone::BorderStrong)
                .when(!locked && !cut_mode, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(Tone::Hover).border_color(Tone::TextMuted))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                s.restore_cut_at(idx, cx);
                            }),
                        )
                })
                .when(gap_px >= 20., |el| {
                    el.child(
                        svg()
                            .path(IconName::X.path())
                            .flex_none()
                            .size(px(size::ICON_SMALL))
                            .text_color(Tone::TextMuted)
                            .group_hover("cut-gap", |s| s.text_color(Tone::Text)),
                    )
                })
                .tooltip(move |w, cx| Tooltip::new(restore_tip.clone()).build(w, cx))
        });

        // Live Scissors preview: shaded red fragment selection + Cut-In / hover hairlines.
        let cut_preview = self.active_cut_preview().map(|(lo, hi)| {
            let span = (hi - lo).max(0.0);
            let span_px = if lane_px > 0. {
                (span / duration) as f32 * lane_px
            } else {
                0.
            };
            let badge = format!("Cut {span:.1}s");
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(at(lo))
                .w(at(span))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::THUMB))
                .bg(Tone::Danger.hsla().opacity(0.28))
                .border_l_2()
                .border_r_2()
                .border_color(Tone::Danger)
                .when(span_px >= 56., |el| {
                    el.child(
                        div()
                            .px(px(space::S))
                            .py(px(space::XXS))
                            .rounded(px(radius::THUMB))
                            .bg(Tone::Overlay)
                            .border_1()
                            .border_color(Tone::Danger)
                            .child(mono(badge, font::SMALL, Tone::Text)),
                    )
                })
        });

        let pending_marker = self
            .cut_pending_start
            .filter(|_| cut_mode && cut_preview.is_none())
            .map(|t| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(at(t))
                    .ml(px(-1.))
                    .w(px(2.))
                    .bg(Tone::Danger)
            });

        let hover_guide = self
            .clip_hover_t
            .filter(|_| cut_mode && self.cut_drag.is_none())
            .map(|t| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(at(t))
                    .ml(px(-1.))
                    .w(px(2.))
                    .bg(Tone::Danger.hsla().opacity(0.85))
            });

        div()
            .id("clip-lane")
            .relative()
            .w_full()
            .h(px(size::CLIP))
            .flex_none()
            .rounded(px(radius::CONTROL))
            .bg(Tone::Surface)
            .border_1()
            .border_color(if cut_mode {
                Tone::Danger.hsla().opacity(0.45)
            } else {
                Tone::Border.hsla()
            })
            .when(cut_mode, |el| {
                el.cursor(CursorStyle::Crosshair)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            s.begin_cut_select(e.position.x, cx);
                        }),
                    )
                    .on_hover(cx.listener(|s, hovered: &bool, _, cx| {
                        if !*hovered && s.clip_hover_t.take().is_some() {
                            cx.notify();
                        }
                    }))
            })
            .children(clip_blocks)
            .children(cut_gaps)
            .children(cut_preview)
            .children(pending_marker)
            .children(hover_guide)
    }

    /// The trimmed-off outer ends of the take, shaded across the ruler and every lane.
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
                .bg(Tone::Canvas.hsla().opacity(0.72))
        };
        vec![shade().left_0().w(at(from)), shade().left(at(to)).right_0()]
    }

    /// Plan the open take's zoom segments again, after it opens or its look changes.
    /// They come from the pointer track read when the take opened, as export plans them.
    pub(super) fn refresh_zooms(&mut self) {
        self.zooms = match &self.pointer {
            Some((pointer, duration)) => self.scene.resolve_zooms(pointer, *duration),
            None => self
                .playhead
                .map(|p| {
                    self.scene
                        .resolve_zooms(&floe_core::CursorTrack::default(), p.duration())
                })
                .unwrap_or_default(),
        };
    }

    /// The zoom lane: interactive zoom blocks that can be selected, dragged to move,
    /// resized by their edges and removed with Backspace/Delete. Clean at rest — a
    /// single ScreenStudio-style `+` ghost appears only while hovering an open spot
    /// strictly inside a kept clip segment.
    fn zoom_lane(&self, duration: f64, cx: &Context<Self>) -> Stateful<Div> {
        let locked = self.busy() || self.opening;
        let lane_px = self.lane_px;
        let kept_segments = self.kept_segments();
        let cuts = self.scene().resolved_cuts(duration);
        let at = |t: f64| relative((t / duration).clamp(0., 1.) as f32);

        let hover_slot = if !locked && !self.cut_mode && lane_px > 0. {
            self.zoom_hover_t.and_then(|t| {
                zoom_edit::hover_zoom_slot(&self.zooms, &kept_segments, t, duration, lane_px)
            })
        } else {
            None
        };

        let hover_ghost = hover_slot.map(|slot| {
            let insert_at = slot.at;
            div()
                .id("zoom-hover-add")
                .role(Role::Button)
                .aria_label("Add zoom")
                .absolute()
                .top(px(space::XXS))
                .bottom(px(space::XXS))
                .left(relative(slot.left / lane_px))
                .w(relative(slot.width / lane_px))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::CONTROL))
                .bg(Tone::Selected)
                .border_1()
                .border_color(Tone::Accent.hsla().opacity(0.75))
                .cursor_pointer()
                .hover(|s| s.bg(Tone::AccentSubtle).border_color(Tone::Accent))
                .child(
                    svg()
                        .path(IconName::Plus.path())
                        .flex_none()
                        .size(px(size::ICON_SMALL))
                        .text_color(Tone::Accent),
                )
                .tooltip(ui::tooltip("Add zoom here", Some("z")))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        s.clear_zoom_hover(cx);
                        s.add_zoom_at(insert_at, w, cx);
                    }),
                )
        });

        let lane = div()
            .id("zoom-lane")
            .relative()
            .w_full()
            .h(px(size::LANE))
            .flex_none()
            .rounded(px(radius::CONTROL))
            .bg(Tone::Surface)
            .border_1()
            .border_color(Tone::Border)
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                s.hover_zoom_at(e.position.x, cx);
            }))
            .on_hover(cx.listener(|s, hovered: &bool, _, cx| {
                if !*hovered {
                    s.clear_zoom_hover(cx);
                }
            }));

        // Shade interior cut-out gaps across the zoom lane so removed ranges align.
        let cut_shades: Vec<Div> = cuts
            .iter()
            .map(|cut| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(at(cut.start))
                    .w(at(cut.duration()))
                    .bg(Tone::Canvas.hsla().opacity(0.68))
            })
            .collect();

        if self.zooms.is_empty() {
            let show_hint =
                hover_ghost.is_none() && self.timeline_zoom <= TIMELINE_ZOOM_MIN + 0.001;
            return lane
                .when(show_hint, |el| {
                    el.child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(small("Hover to add a zoom", Tone::TextMuted)),
                    )
                })
                .children(cut_shades)
                .children(hover_ghost);
        }
        if lane_px <= 0. {
            return lane;
        }
        let times: Vec<(f64, f64)> = self
            .zooms
            .iter()
            .map(|zoom| {
                let start = zoom.start.clamp(0., duration);
                (start, zoom.end.clamp(start, duration))
            })
            .collect();
        let short_labels: Vec<String> = self
            .zooms
            .iter()
            .map(|zoom| super::look::Dial::Zoom.label(zoom.scale))
            .collect();
        let full_labels: Vec<String> = self
            .zooms
            .iter()
            .zip(&short_labels)
            .map(|(zoom, depth)| {
                let mode = match zoom.focus {
                    floe_core::ZoomFocus::FollowCursor => "Auto",
                    floe_core::ZoomFocus::Fixed { .. } => "Manual",
                };
                format!("{depth} \u{00b7} {mode}")
            })
            .collect();
        let to_px = |t: f64| (t / duration) as f32 * lane_px;
        let spans: Vec<(f32, f32)> = times.iter().map(|&(s, e)| (to_px(s), to_px(e))).collect();
        let font_family = cx.theme().font_family.clone();
        let needs: Vec<f32> = short_labels
            .iter()
            .map(|label| {
                label_width(label, font_family.clone(), cx).unwrap_or(size::LANE_LABEL)
                    + 2. * space::XS
            })
            .collect();
        let full_needs: Vec<f32> = full_labels
            .iter()
            .map(|label| {
                label_width(label, font_family.clone(), cx).unwrap_or(size::LANE_LABEL * 2.)
                    + 2. * (ZOOM_GRIP + space::XS)
            })
            .collect();
        let blocks = zoom_blocks(&spans, &needs, lane_px);
        let dragging_id = match self.zoom_drag {
            Some(zoom_edit::ZoomDrag::Move { id, .. }) => Some(id),
            _ => None,
        };

        let segments = blocks
            .into_iter()
            .zip(&self.zooms)
            .zip(times)
            .zip(short_labels)
            .zip(full_labels)
            .zip(full_needs)
            .enumerate()
            .map(
                |(i, (((((block, seg), (start, end)), short), full), full_need))| {
                    let id = seg.id;
                    let selected = self.selected_zoom == Some(id);
                    let show_full = block.labelled && block.width >= full_need;
                    let shown_label = if show_full { full.clone() } else { short };
                    let tip = format!(
                        "{full} zoom, {} to {} \u{00b7} Drag to move, edges to resize",
                        timecode(start),
                        timecode(end)
                    );
                    let can_resize = !locked && block.width >= 2. * ZOOM_GRIP + 8.;
                    let handle = |edge: floe_core::ZoomEdge| {
                        let edge_name = match edge {
                            floe_core::ZoomEdge::Start => "start",
                            floe_core::ZoomEdge::End => "end",
                        };
                        div()
                            .id((
                                "zoom-grip",
                                i * 2 + usize::from(edge == floe_core::ZoomEdge::End),
                            ))
                            .group("zoom-grip")
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .w(px(ZOOM_GRIP + 2.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .map(|el| match edge {
                                floe_core::ZoomEdge::Start => el.left_0(),
                                floe_core::ZoomEdge::End => el.right_0(),
                            })
                            .cursor(CursorStyle::ResizeLeftRight)
                            .role(Role::Button)
                            .aria_label(format!("Resize zoom {edge_name}"))
                            .child(
                                div()
                                    .w(px(2.))
                                    .h(px(10.))
                                    .rounded_full()
                                    .bg(Tone::OnAccent.hsla().opacity(if selected {
                                        0.55
                                    } else {
                                        0.28
                                    }))
                                    .group_hover("zoom-grip", |s| {
                                        s.bg(Tone::OnAccent.hsla().opacity(0.85))
                                    }),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, _: &MouseDownEvent, w, cx| {
                                    cx.stop_propagation();
                                    s.begin_zoom_resize(id, edge, w, cx);
                                }),
                            )
                    };
                    div()
                        .id(("zoom", i))
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(block.left / lane_px))
                        .w(relative(block.width / lane_px))
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(px(space::XS))
                        .overflow_hidden()
                        .rounded(px(radius::CONTROL))
                        .border_1()
                        .map(|el| {
                            if selected {
                                el.bg(Tone::ZoomHover).border_color(Tone::AccentHover)
                            } else {
                                el.bg(Tone::Zoom)
                                    .border_color(Tone::OnAccent.hsla().opacity(0.18))
                                    .hover(|style| style.bg(Tone::ZoomHover))
                            }
                        })
                        .when(!locked, |el| {
                            el.cursor(if dragging_id == Some(id) {
                                CursorStyle::ClosedHand
                            } else {
                                CursorStyle::OpenHand
                            })
                        })
                        .role(Role::Button)
                        .aria_label(tip.clone())
                        .when(block.labelled, |el| {
                            el.child(
                                small(shown_label, Tone::OnAccent)
                                    .font_weight(FontWeight::MEDIUM)
                                    .whitespace_nowrap(),
                            )
                        })
                        .when(can_resize, |el| {
                            el.child(handle(floe_core::ZoomEdge::Start))
                                .child(handle(floe_core::ZoomEdge::End))
                        })
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                                cx.stop_propagation();
                                s.begin_zoom_move(id, e.position.x, w, cx);
                            }),
                        )
                },
            );

        lane.children(segments)
            .children(cut_shades)
            .children(hover_ghost)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LABEL_GAP, LabelSide, ZOOM_GAP, ZOOM_MIN, ZoomBlock, centered_scroll_x,
        cursor_anchored_scroll_x, follow_playhead_scroll_x, ruler_labels, scroll_from_thumb_left,
        scrollbar_thumb, tick_label, tick_step, zoom_blocks,
    };

    /// Room a "2×" label takes with its padding, about what the interface font gives.
    const NEED: f32 = 24.;

    #[test]
    fn a_zoom_wide_enough_for_its_label_keeps_its_span() {
        let blocks = zoom_blocks(&[(100., 160.)], &[NEED], 1000.);
        assert_eq!(
            blocks,
            [ZoomBlock {
                left: 100.,
                width: 60.,
                labelled: true
            }]
        );
    }

    #[test]
    fn a_short_zoom_grows_from_its_start_to_fit_its_label() {
        // A single click on a two-minute take over 1000 px: 2.05 s is about 17 px.
        let blocks = zoom_blocks(&[(400., 417.)], &[NEED], 1000.);
        assert_eq!(
            blocks,
            [ZoomBlock {
                left: 400.,
                width: NEED,
                labelled: true
            }]
        );
    }

    #[test]
    fn a_short_zoom_at_the_end_of_the_lane_grows_leftwards() {
        let blocks = zoom_blocks(&[(990., 1000.)], &[NEED], 1000.);
        assert_eq!(blocks[0].left + blocks[0].width, 1000.);
        assert_eq!(blocks[0].width, NEED);
        assert!(blocks[0].labelled);
    }

    #[test]
    fn grown_zooms_stay_apart_and_in_order() {
        // Two short zooms 12 px apart: each may take up to the middle of the gap.
        let spans = [(100., 110.), (122., 132.), (300., 310.)];
        let blocks = zoom_blocks(&spans, &[NEED; 3], 1000.);
        for pair in blocks.windows(2) {
            assert!(pair[0].left + pair[0].width + ZOOM_GAP <= pair[1].left + 1e-3);
        }
        assert!(blocks.iter().all(|b| b.labelled));
        // The first had no room to its right, so it grew leftwards instead.
        assert!(blocks[0].left < 100.);
        // Every block still covers its own span.
        for (block, &(start, end)) in blocks.iter().zip(&spans) {
            assert!(block.left <= start && block.left + block.width >= end);
        }
    }

    #[test]
    fn a_crowded_zoom_keeps_its_width_and_drops_its_label() {
        // Neighbours on both sides leave about 10 px, too little for any label.
        let spans = [(100., 104.), (106., 108.), (110., 114.)];
        let blocks = zoom_blocks(&spans, &[NEED; 3], 1000.);
        assert_eq!(
            blocks[1],
            ZoomBlock {
                left: 106.,
                width: ZOOM_MIN,
                labelled: false
            }
        );
    }

    #[test]
    fn an_empty_lane_lays_out_nothing() {
        assert!(zoom_blocks(&[], &[], 1000.).is_empty());
    }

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
    fn ruler_labels_start_after_their_ticks() {
        // A 30 s take on 1200 px: every label has room after its tick.
        let ticks = [(0., 20.), (80., 20.), (160., 20.)];
        assert_eq!(ruler_labels(&ticks, 1200.), vec![Some(LabelSide::After); 3]);
    }

    #[test]
    fn a_label_at_the_rulers_end_sits_before_its_tick() {
        // "7.5s" on a take 7.6 s long: 8 px left after its tick, never the 4 px
        // sliver it used to be squeezed into one character a line.
        let ticks = [(0., 29.), (600., 29.), (1180., 29.)];
        assert_eq!(
            ruler_labels(&ticks, 1188.),
            vec![
                Some(LabelSide::After),
                Some(LabelSide::After),
                Some(LabelSide::Before)
            ]
        );
    }

    #[test]
    fn a_label_with_no_room_either_side_is_left_out() {
        // Ticks 72 px apart, the narrowest the ruler draws, with "10:00" labels: the
        // last one before its tick would run into its neighbour.
        let ticks = [(0., 36.), (72., 36.), (144., 36.)];
        assert_eq!(
            ruler_labels(&ticks, 150.),
            vec![Some(LabelSide::After), Some(LabelSide::After), None]
        );
    }

    #[test]
    fn placed_ruler_labels_stay_apart_and_on_the_ruler() {
        let lane = 500.;
        for end_room in [0., 3., 10., 20., 40.] {
            let ticks: Vec<(f32, f32)> = (0..=6)
                .map(|k| ((k as f32 * 80.).min(lane - end_room), 33.))
                .collect();
            let placed: Vec<(f32, f32)> = ruler_labels(&ticks, lane)
                .into_iter()
                .zip(&ticks)
                .filter_map(|(side, &(x, w))| match side? {
                    LabelSide::After => Some((x + 4., x + 4. + w)),
                    LabelSide::Before => Some((x - 4. - w, x - 4.)),
                })
                .collect();
            for &(start, end) in &placed {
                assert!(start >= 0. && end <= lane, "{start}..{end} off the ruler");
            }
            for pair in placed.windows(2) {
                assert!(pair[1].0 - pair[0].1 >= LABEL_GAP, "{pair:?} too close");
            }
        }
    }

    #[test]
    fn ruler_labels_read_as_seconds_then_minutes() {
        assert_eq!(tick_label(1.5, 0.5), "1.5s");
        assert_eq!(tick_label(12., 2.), "12s");
        assert_eq!(tick_label(90., 30.), "1:30");
        assert_eq!(tick_label(600., 300.), "10:00");
    }

    #[test]
    fn zoomed_scroll_keeps_playhead_centered_and_clamped() {
        assert_eq!(centered_scroll_x(1000., 1.0, 0.5), 0.0);
        // At 4x (content=4000px), playhead at 50% (2000px) centres at 2000 - 500 = 1500px.
        assert_eq!(centered_scroll_x(1000., 4.0, 0.5), 1500.0);
        // Near start/end clamps cleanly to [0, 3000].
        assert_eq!(centered_scroll_x(1000., 4.0, 0.05), 0.0);
        assert_eq!(centered_scroll_x(1000., 4.0, 0.98), 3000.0);
    }

    #[test]
    fn cursor_anchored_zoom_keeps_hovered_timestamp_stationary() {
        // At 2x (content=2000px), scroll=500, cursor at 250px sits at 750/2000 = 0.375.
        // Zooming to 4x (content=4000px) puts 0.375 at 1500px -> scroll should be 1250px.
        let next = cursor_anchored_scroll_x(500., 1000., 2.0, 4.0, 250.);
        assert!((next - 1250.).abs() < 1e-4, "got {next}");
    }

    #[test]
    fn scrollbar_thumb_and_playhead_follow_round_trip() {
        let (left, width) = scrollbar_thumb(1500., 1000., 4.0);
        assert!((width - 250.).abs() < 1e-4);
        assert!((left - 375.).abs() < 1e-4);
        let back = scroll_from_thumb_left(left, width, 1000., 4.0);
        assert!((back - 1500.).abs() < 1e-4);

        // Playhead inside visible window leaves scroll unchanged; beyond right edge advances it.
        let follow = |frac| follow_playhead_scroll_x(1000., 1000., 4.0, frac, false);
        assert_eq!(follow(0.35), 1000.);
        assert!(follow(0.55) > 1200.);
        assert!(follow(0.10) < 400.);
    }

    #[test]
    fn a_held_zoom_keeps_its_time_under_a_still_pointer() {
        // A 40 s take at 4x in 1000 px. The zoom from 9 to 11 s runs past the right edge;
        // pressing it at x = 950 seeks to its middle, 10 s, which is out of view.
        let pointer_time = |scroll: f32| f64::from((scroll + 950.) / 4000.) * 40.;
        let grab_offset = pointer_time(0.) - 9.;
        let start = |held| {
            let scroll = follow_playhead_scroll_x(0., 1000., 4.0, 10. / 40., held);
            pointer_time(scroll) - grab_offset
        };
        assert_eq!(start(true), 9., "the zoom moved without the pointer");
        // Once it is let go, the timeline follows the playhead again.
        assert!(start(false) > 9.4);
    }
}
