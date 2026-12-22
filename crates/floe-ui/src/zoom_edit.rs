//! Timeline zoom editing state and actions: selecting, adding, moving, resizing,
//! retuning depth/focus, and deleting individual zoom segments.
//!
//! All timeline invariants (sorting, non-overlap, minimum duration, bounds clamping)
//! live in `floe_core::zoom`; this module connects those pure operations to `Studio`'s
//! history, preview still and inspector state.
use super::inspector::Page;
use super::*;
use floe_core::{
    MIN_ZOOM_DURATION, Vec2, ZoomEdge, ZoomFocus, ZoomSegment, add_zoom_within, delete_zoom,
    free_gaps, merge_auto_zooms, move_zoom, resize_zoom, set_zoom_focus, set_zoom_scale, zoom_room,
};
use gpui::component::slider::SliderEvent;

/// Narrowest open gap on the zoom lane (in pixels) that shows the hover `+` ghost.
const HOVER_PILL_MIN_GAP_PX: f32 = 28.;
/// Width bounds of the hover `+` ghost block on the zoom lane.
const HOVER_PILL_MIN_W: f32 = 30.;
const HOVER_PILL_MAX_W: f32 = 68.;

/// An active pointer drag on a zoom segment in the timeline lane.
#[derive(Clone, Copy, Debug)]
pub(super) enum ZoomDrag {
    /// Sliding a segment along the timeline while keeping `grab_offset` under the pointer.
    Move {
        id: u64,
        grab_offset: f64,
        moved: bool,
    },
    /// Dragging a segment's start or end handle.
    Resize {
        id: u64,
        edge: ZoomEdge,
        moved: bool,
    },
}

/// Geometry of the single ScreenStudio-style hover `+` ghost pill on the zoom lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ZoomAddSlot {
    /// Pixel offset from the lane's left edge.
    pub left: f32,
    /// Pixel width of the ghost pill.
    pub width: f32,
    /// Time (seconds) where clicking inserts the new zoom.
    pub at: f64,
}

/// Computes the single hover `+` add-zoom ghost pill for pointer position `hover_t`.
///
/// The pill appears ONLY when `hover_t` falls strictly inside one of the kept clip
/// segments (never outside trimmed ends or inside cut-out fragments) and inside an
/// open zoom gap wide enough for a new zoom both in seconds and on screen.
pub(super) fn hover_zoom_slot(
    segments: &[ZoomSegment],
    kept_segments: &[(f64, f64)],
    hover_t: f64,
    duration: f64,
    lane_px: f32,
) -> Option<ZoomAddSlot> {
    if !duration.is_finite() || !hover_t.is_finite() || duration <= 0.0 || lane_px <= 0.0 {
        return None;
    }
    let &(clip_lo, clip_hi) = kept_segments
        .iter()
        .find(|&&(s, e)| hover_t >= s && hover_t <= e)?;
    let (gap_lo, gap_hi) = free_gaps(segments, duration, MIN_ZOOM_DURATION)
        .into_iter()
        .filter_map(|(lo, hi)| {
            let lo = lo.max(clip_lo);
            let hi = hi.min(clip_hi);
            (hi - lo + 1e-9 >= MIN_ZOOM_DURATION && hover_t >= lo && hover_t <= hi)
                .then_some((lo, hi))
        })
        .next()?;

    let left_px = (gap_lo / duration) as f32 * lane_px;
    let right_px = (gap_hi / duration) as f32 * lane_px;
    let gap_px = right_px - left_px;
    if gap_px < HOVER_PILL_MIN_GAP_PX {
        return None;
    }
    let ideal_px = (floe_core::DEFAULT_NEW_ZOOM_DURATION / duration) as f32 * lane_px;
    let width = ideal_px
        .clamp(HOVER_PILL_MIN_W, HOVER_PILL_MAX_W)
        .min((gap_px - 2. * space::XXS).max(HOVER_PILL_MIN_W.min(gap_px)));
    let hover_px = (hover_t / duration) as f32 * lane_px;
    let min_left = left_px + space::XXS.min((gap_px - width) / 2.0).max(0.0);
    let max_left = (right_px - width - space::XXS).max(min_left);
    let left = (hover_px - width / 2.0).clamp(min_left, max_left);
    let at = f64::from((left + width / 2.0) / lane_px) * duration;
    Some(ZoomAddSlot {
        left,
        width,
        at: at.clamp(gap_lo, gap_hi),
    })
}

/// Applies `change` to the zooms a scene has of its own, or, for a take whose zooms are
/// still planned from its clicks, to the `planned` ones as shown. The scene keeps the
/// list only if `change` succeeds: an edit that is refused must not turn the planned
/// zooms into fixed ones, which no longer follow the zoom settings.
fn edit_zooms<R>(
    own: &mut Option<Vec<ZoomSegment>>,
    planned: &[ZoomSegment],
    change: impl FnOnce(&mut Vec<ZoomSegment>) -> Option<R>,
) -> Option<R> {
    let mut zooms = own.clone().unwrap_or_else(|| planned.to_vec());
    let done = change(&mut zooms)?;
    *own = Some(zooms);
    Some(done)
}

impl Studio {
    /// Duration of the open take in seconds, or `0.0` when none is open.
    pub(super) fn zoom_duration(&self) -> f64 {
        self.pointer
            .as_ref()
            .map(|(_, d)| *d)
            .or_else(|| self.playhead.map(|p| p.duration()))
            .unwrap_or(0.0)
    }

    /// Whether the open take carries recorded pointer samples (required for
    /// `ZoomFocus::FollowCursor`).
    pub(super) fn has_pointer_track(&self) -> bool {
        self.pointer
            .as_ref()
            .is_some_and(|(track, _)| !track.is_empty())
    }

    /// The zoom segment currently selected on the timeline, if still present.
    pub(super) fn selected_zoom(&self) -> Option<&ZoomSegment> {
        let id = self.selected_zoom?;
        self.zooms.iter().find(|z| z.id == id)
    }

    /// Keeps `selected_zoom` pointing at a live segment and syncs its depth slider.
    pub(super) fn reconcile_selected_zoom(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_zoom
            && !self.zooms.iter().any(|z| z.id == id)
        {
            self.selected_zoom = None;
        }
        self.sync_selected_zoom_slider(w, cx);
    }

    /// Moves the per-zoom depth slider to match the selected segment without firing a
    /// slider event.
    pub(super) fn sync_selected_zoom_slider(&self, w: &mut Window, cx: &mut Context<Self>) {
        let scale = self
            .selected_zoom()
            .map_or(self.scene.zoom.scale, |z| z.scale)
            .clamp(floe_core::MIN_ZOOM_SCALE, floe_core::MAX_ZOOM_SCALE);
        self.selected_zoom_slider
            .update(cx, |state, cx| state.set_value(scale, w, cx));
    }

    /// Selects `id` (or clears selection when `None`), optionally opening the Zoom
    /// inspector page to show its controls.
    pub(super) fn select_zoom(
        &mut self,
        id: Option<u64>,
        open_inspector: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_zoom = id;
        self.sync_selected_zoom_slider(w, cx);
        if id.is_some() && open_inspector {
            self.show_zoom_page(cx);
        }
        cx.notify();
    }

    /// [`edit_zooms`] on the open take's scene.
    fn edit_zooms<R>(
        &mut self,
        change: impl FnOnce(&mut Vec<ZoomSegment>) -> Option<R>,
    ) -> Option<R> {
        edit_zooms(&mut self.scene.zooms, &self.zooms, change)
    }

    /// Whether a new zoom segment can be inserted around `at` seconds inside a kept
    /// clip segment without overlapping an existing zoom.
    pub(super) fn can_add_zoom_at(&self, at: f64) -> bool {
        let duration = self.zoom_duration();
        if duration < MIN_ZOOM_DURATION || self.take.is_none() || self.style_locked() {
            return false;
        }
        let at = at.clamp(0.0, duration);
        self.kept_clip_at(at)
            .is_some_and(|clip| zoom_room(&self.zooms, at, duration, clip).is_some())
    }

    /// The kept clip segment `at` seconds lies in.
    fn kept_clip_at(&self, at: f64) -> Option<(f64, f64)> {
        self.kept_segments()
            .into_iter()
            .find(|&(s, e)| at >= s - 1e-6 && at <= e + 1e-6)
    }

    /// Update the hovered timestamp on the zoom lane (used to position the single
    /// hover `+` ghost pill strictly inside kept clip segments).
    pub(super) fn hover_zoom_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.cut_mode || self.zoom_drag.is_some() || self.trimming.is_some() || self.scrubbing {
            if self.zoom_hover_t.take().is_some() {
                cx.notify();
            }
            return;
        }
        let next = self.time_at_x(x);
        if self.zoom_hover_t != next {
            self.zoom_hover_t = next;
            cx.notify();
        }
    }

    /// Clear the hover `+` ghost when the pointer leaves the zoom lane.
    pub(super) fn clear_zoom_hover(&mut self, cx: &mut Context<Self>) {
        if self.zoom_hover_t.take().is_some() {
            cx.notify();
        }
    }

    /// Inserts a new manual zoom segment around `at` inside its enclosing kept clip
    /// segment, selects it, opens the Zoom inspector and seeks into the new zoom so
    /// the frame shows its effect at once.
    pub(super) fn add_zoom_at(&mut self, at: f64, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        let duration = self.zoom_duration();
        let Some(clip) = self.kept_clip_at(at) else {
            return;
        };
        self.exit_cut_mode(cx);
        self.zoom_hover_t = None;
        let default_scale = self.scene.zoom.scale;
        let focus = if self.has_pointer_track() {
            ZoomFocus::FollowCursor
        } else {
            ZoomFocus::Fixed {
                point: Vec2::CENTER,
            }
        };
        // The kept clip bounds the room, so a new zoom never spills across a cut gap or
        // into a trimmed-off end.
        let created =
            self.edit_zooms(|segs| add_zoom_within(segs, at, duration, clip, default_scale, focus));
        let Some(id) = created else {
            return;
        };
        self.refresh_zooms();
        self.selected_zoom = Some(id);
        self.sync_selected_zoom_slider(w, cx);
        self.show_zoom_page(cx);
        if let Some(seg) = self.zooms.iter().find(|z| z.id == id).copied()
            && let Some(playhead) = self.playhead.as_mut()
        {
            playhead.seek((seg.start + seg.end) / 2.0);
            self.clamp_to_kept();
            self.keep_playhead_visible();
        }
        // One commit and one still decode at the new playhead position.
        self.restyled_scene(cx);
        cx.notify();
    }

    /// Removes zoom segment `id` and saves the scene as one undoable step.
    pub(super) fn delete_zoom_by_id(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        if self
            .edit_zooms(|segs| delete_zoom(segs, id).then_some(()))
            .is_none()
        {
            return;
        }
        if self.selected_zoom == Some(id) {
            self.selected_zoom = None;
        }
        self.restyled_scene(cx);
        self.sync_selected_zoom_slider(w, cx);
        cx.notify();
    }

    /// Deletes whichever zoom segment is currently selected, if any.
    pub(super) fn delete_selected_zoom(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_zoom {
            self.delete_zoom_by_id(id, w, cx);
        }
    }

    /// Maps a window X coordinate onto a timestamp along the timeline track.
    fn time_at_x(&self, x: Pixels) -> Option<f64> {
        let track = self.track?;
        let duration = self.zoom_duration();
        let width: f32 = track.size.width.into();
        if width <= 0.0 || duration <= 0.0 {
            return None;
        }
        let offset: f32 = (x - track.origin.x).into();
        let fraction = f64::from((offset / width).clamp(0.0, 1.0));
        Some(fraction * duration)
    }

    /// Starts dragging a zoom segment's body on the timeline, selecting it and seeking
    /// into it when the playhead is outside its span.
    pub(super) fn begin_zoom_move(
        &mut self,
        id: u64,
        x: Pixels,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        self.exit_cut_mode(cx);
        self.zoom_hover_t = None;
        if self.playing() {
            self.pause(cx);
        }
        let Some(seg) = self.zooms.iter().find(|z| z.id == id).copied() else {
            return;
        };
        let pointer_t = self.time_at_x(x).unwrap_or(seg.start);
        let grab_offset = (pointer_t - seg.start).clamp(0.0, seg.duration());
        self.select_zoom(Some(id), true, w, cx);
        // Held from here on, so the seek below does not scroll the zoom from under the
        // pointer.
        self.zoom_drag = Some(ZoomDrag::Move {
            id,
            grab_offset,
            moved: false,
        });
        let inside = self
            .playhead
            .is_some_and(|p| p.time() >= seg.start && p.time() <= seg.end);
        if !inside {
            self.seek_to((seg.start + seg.end) / 2.0, cx);
        }
    }

    /// Starts dragging the start or end handle of zoom segment `id`.
    pub(super) fn begin_zoom_resize(
        &mut self,
        id: u64,
        edge: ZoomEdge,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        self.exit_cut_mode(cx);
        self.zoom_hover_t = None;
        if self.playing() {
            self.pause(cx);
        }
        self.select_zoom(Some(id), true, w, cx);
        self.zoom_drag = Some(ZoomDrag::Resize {
            id,
            edge,
            moved: false,
        });
    }

    /// Updates the dragged zoom segment live as the pointer moves across the timeline.
    pub(super) fn drag_zoom_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.zoom_drag else {
            return;
        };
        let Some(t) = self.time_at_x(x) else {
            return;
        };
        let duration = self.zoom_duration();
        let changed = self.edit_zooms(|segs| {
            match drag {
                ZoomDrag::Move {
                    id, grab_offset, ..
                } => move_zoom(segs, id, t - grab_offset, duration),
                ZoomDrag::Resize { id, edge, .. } => resize_zoom(segs, id, edge, t, duration),
            }
            .then_some(())
        });
        if changed.is_some() {
            if let Some(ZoomDrag::Move { moved, .. } | ZoomDrag::Resize { moved, .. }) =
                &mut self.zoom_drag
            {
                *moved = true;
            }
            self.refresh_zooms();
            cx.notify();
        }
    }

    /// Finalises a zoom move or resize drag, saving one undoable step and refreshing
    /// the frame still only when the segment actually changed.
    pub(super) fn finish_zoom_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.zoom_drag.take() else {
            return;
        };
        let moved = match drag {
            ZoomDrag::Move { moved, .. } | ZoomDrag::Resize { moved, .. } => moved,
        };
        if moved {
            self.restyled_scene(cx);
        } else {
            // A plain press went to the zoom; show the playhead there now.
            self.keep_playhead_visible();
        }
        cx.notify();
    }

    /// Handles the per-zoom depth slider for the currently selected zoom segment.
    pub(super) fn turn_selected_zoom(&mut self, e: &SliderEvent, cx: &mut Context<Self>) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = e;
        if self.style_locked() || self.take.is_none() {
            return;
        }
        let Some(id) = self.selected_zoom else {
            return;
        };
        let changed = self.edit_zooms(|segs| set_zoom_scale(segs, id, value.start()).then_some(()));
        if changed.is_some() {
            self.refresh_zooms();
        }
        if matches!(e, SliderEvent::Release(_)) {
            self.restyled_scene(cx);
        }
        cx.notify();
    }

    /// Switches or aims the focus of the currently selected zoom segment.
    pub(super) fn set_selected_zoom_focus(
        &mut self,
        focus: ZoomFocus,
        commit: bool,
        cx: &mut Context<Self>,
    ) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        let Some(id) = self.selected_zoom else {
            return;
        };
        let changed = self.edit_zooms(|segs| set_zoom_focus(segs, id, focus).then_some(()));
        if changed.is_some() {
            self.refresh_zooms();
        }
        if commit {
            self.restyled_scene(cx);
        }
        cx.notify();
    }

    /// Toggles automatic click-to-zoom while keeping any manual zoom segments intact.
    pub(super) fn toggle_auto_zoom(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        self.scene.zoom.enabled = on;
        if let Some(existing) = &self.scene.zooms {
            let has_manual = existing
                .iter()
                .any(|z| z.origin == floe_core::ZoomOrigin::Manual);
            if !has_manual {
                self.scene.zooms = None;
            } else if let Some((pointer, duration)) = &self.pointer {
                self.scene.zooms = Some(merge_auto_zooms(
                    existing,
                    pointer,
                    &self.scene.zoom,
                    *duration,
                ));
            }
        }
        self.restyled_scene(cx);
        cx.notify();
    }

    /// Switches the inspector to `Page::Zoom`, unfolding it if currently folded.
    fn show_zoom_page(&mut self, cx: &mut Context<Self>) {
        if !self.inspector_open {
            self.page = Page::Zoom;
            self.fold(layout::Panel::Inspector, cx);
        } else if self.page != Page::Zoom {
            if self.recording().is_none() {
                self.page_direction = 1.;
                self.page_transition += 1;
            }
            self.page = Page::Zoom;
        }
    }

    /// Commits the scene, re-resolves zooms and refreshes the frame still.
    fn restyled_scene(&mut self, cx: &mut Context<Self>) {
        self.commit_scene(cx);
        self.refresh_zooms();
        self.show_still(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{HOVER_PILL_MAX_W, HOVER_PILL_MIN_W, edit_zooms, hover_zoom_slot};
    use floe_core::{Vec2, ZoomFocus, ZoomOrigin, ZoomSegment, add_zoom, delete_zoom, move_zoom};

    fn seg(id: u64, start: f64, end: f64) -> ZoomSegment {
        ZoomSegment {
            id,
            start,
            end,
            scale: 2.0,
            focus: ZoomFocus::Fixed {
                point: Vec2::CENTER,
            },
            origin: ZoomOrigin::Manual,
        }
    }

    #[test]
    fn a_refused_edit_leaves_the_zooms_planned() {
        let planned = [seg(1, 1.0, 3.0), seg(2, 6.0, 8.0)];
        let focus = ZoomFocus::FollowCursor;
        let mut own = None;
        // Inside a zoom there is no room for another, and nothing to move or delete.
        assert!(edit_zooms(&mut own, &planned, |z| add_zoom(z, 2., 10., 2., focus)).is_none());
        assert!(
            edit_zooms(&mut own, &planned, |z| move_zoom(z, 1, 1., 10.)
                .then_some(()))
            .is_none()
        );
        assert!(edit_zooms(&mut own, &planned, |z| delete_zoom(z, 9).then_some(())).is_none());
        assert_eq!(own, None);
        // An edit that holds starts from the planned zooms and keeps the whole list.
        assert!(edit_zooms(&mut own, &planned, |z| add_zoom(z, 4.5, 10., 2., focus)).is_some());
        assert_eq!(own.as_ref().map(Vec::len), Some(3));
        // From then on the list of its own counts, not the planned one.
        let kept = own.clone();
        assert!(edit_zooms(&mut own, &[], |z| delete_zoom(z, 9).then_some(())).is_none());
        assert_eq!(own, kept);
    }

    #[test]
    fn hover_zoom_slot_stays_strictly_inside_kept_clip_and_free_gaps() {
        let zooms = [seg(1, 1.0, 3.0), seg(2, 6.0, 8.0)];
        let kept = [(1.0, 4.5), (5.5, 9.0)];
        // Trimmed-out left (0.4s) and right (9.5s) regions NEVER show a + ghost.
        assert!(hover_zoom_slot(&zooms, &kept, 0.4, 10.0, 1000.0).is_none());
        assert!(hover_zoom_slot(&zooms, &kept, 9.5, 10.0, 1000.0).is_none());
        // Interior cut gap (5.0s) NEVER shows a + ghost.
        assert!(hover_zoom_slot(&zooms, &kept, 5.0, 10.0, 1000.0).is_none());
        // Hovering an existing zoom (2.0s) does not show a + ghost.
        assert!(hover_zoom_slot(&zooms, &kept, 2.0, 10.0, 1000.0).is_none());
        // Hovering an open kept spot (3.8s in kept [1..4.5], gap [3.0..4.5]) places the ghost cleanly inside [3.0..4.5].
        let slot = hover_zoom_slot(&zooms, &kept, 3.8, 10.0, 1000.0).expect("open kept gap");
        assert!(slot.width >= HOVER_PILL_MIN_W && slot.width <= HOVER_PILL_MAX_W);
        assert!(slot.left >= 300.0 && slot.left + slot.width <= 450.0);
        assert!(slot.at >= 3.0 && slot.at <= 4.5);
    }
}
