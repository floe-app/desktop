//! Timeline zoom editing state and actions: selecting, adding, moving, resizing,
//! retuning depth/focus, and deleting individual zoom segments.
//!
//! All timeline invariants (sorting, non-overlap, minimum duration, bounds clamping)
//! live in `floe_core::zoom`; this module connects those pure operations to `Studio`'s
//! history, preview still and inspector state.
use super::inspector::Page;
use super::*;
use floe_core::{
    MIN_ZOOM_DURATION, Vec2, ZoomEdge, ZoomFocus, ZoomSegment, add_zoom, delete_zoom, free_gaps,
    merge_auto_zooms, move_zoom, resize_zoom, set_zoom_focus, set_zoom_scale,
};
use gpui::component::slider::SliderEvent;

/// Narrowest free gap on the zoom lane (in pixels) that shows an inline `+` pill.
const ADD_PILL_MIN_GAP_PX: f32 = 36.;
/// Visual width bounds of an inline `+` add-zoom pill on the zoom lane.
const ADD_PILL_MIN_W: f32 = 28.;
const ADD_PILL_MAX_W: f32 = 52.;

/// An active pointer drag on a zoom segment in the timeline lane.
#[derive(Clone, Copy, Debug)]
pub(super) enum ZoomDrag {
    /// Sliding a segment along the timeline while keeping `grab_offset` under the pointer.
    Move { id: u64, grab_offset: f64 },
    /// Dragging a segment's start or end handle.
    Resize { id: u64, edge: ZoomEdge },
}

/// Geometry of one inline `+` add-zoom pill positioned in a free gap of the zoom lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ZoomAddSlot {
    /// Pixel offset from the lane's left edge.
    pub left: f32,
    /// Pixel width of the pill.
    pub width: f32,
    /// Time (seconds) at the centre of the gap where a click inserts the new zoom.
    pub at: f64,
}

/// Computes inline `+` add-zoom pill slots inside open gaps of the zoom lane.
/// Only gaps wide enough both in time (`MIN_ZOOM_DURATION`) and in screen pixels
/// (`ADD_PILL_MIN_GAP_PX`) receive a pill so narrow slivers stay uncluttered.
pub(super) fn zoom_add_slots(
    segments: &[ZoomSegment],
    duration: f64,
    lane_px: f32,
) -> Vec<ZoomAddSlot> {
    if !duration.is_finite() || duration <= 0.0 || lane_px <= 0.0 {
        return Vec::new();
    }
    free_gaps(segments, duration, MIN_ZOOM_DURATION)
        .into_iter()
        .filter_map(|(lo, hi)| {
            let left_px = (lo / duration) as f32 * lane_px;
            let right_px = (hi / duration) as f32 * lane_px;
            let gap_px = right_px - left_px;
            if gap_px < ADD_PILL_MIN_GAP_PX {
                return None;
            }
            let width = (gap_px - 2. * space::XS).clamp(ADD_PILL_MIN_W, ADD_PILL_MAX_W);
            let left = (left_px + right_px - width) / 2.0;
            Some(ZoomAddSlot {
                left,
                width,
                at: (lo + hi) / 2.0,
            })
        })
        .collect()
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

    /// Ensures `self.scene.zooms` holds an explicit list before applying a manual edit,
    /// leaving untouched legacy takes with `zooms: None`.
    fn materialize_zooms(&mut self) -> &mut Vec<ZoomSegment> {
        if self.scene.zooms.is_none() {
            self.scene.zooms = Some(self.zooms.clone());
        }
        self.scene
            .zooms
            .as_mut()
            .expect("zooms was materialized above")
    }

    /// Whether a new zoom segment can be inserted around `at` seconds without
    /// overlapping an existing segment.
    pub(super) fn can_add_zoom_at(&self, at: f64) -> bool {
        let duration = self.zoom_duration();
        if duration < MIN_ZOOM_DURATION || self.take.is_none() || self.style_locked() {
            return false;
        }
        let at = at.clamp(0.0, duration);
        if self.zooms.iter().any(|s| at > s.start && at < s.end) {
            return false;
        }
        free_gaps(&self.zooms, duration, MIN_ZOOM_DURATION)
            .into_iter()
            .any(|(lo, hi)| at >= lo - 1e-9 && at <= hi + 1e-9)
    }

    /// Inserts a new manual zoom segment around `at`, selects it, opens the Zoom
    /// inspector and seeks into the new zoom so the frame shows its effect at once.
    pub(super) fn add_zoom_at(&mut self, at: f64, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        let duration = self.zoom_duration();
        let default_scale = self.scene.zoom.scale;
        let focus = if self.has_pointer_track() {
            ZoomFocus::FollowCursor
        } else {
            ZoomFocus::Fixed {
                point: Vec2::CENTER,
            }
        };
        let created = {
            let segs = self.materialize_zooms();
            add_zoom(segs, at, duration, default_scale, focus)
        };
        let Some(id) = created else {
            return;
        };
        self.refresh_zooms();
        self.selected_zoom = Some(id);
        self.sync_selected_zoom_slider(w, cx);
        self.show_zoom_page(cx);
        if let Some(seg) = self.zooms.iter().find(|z| z.id == id).copied() {
            let mid = (seg.start + seg.end) / 2.0;
            self.seek_to(mid, cx);
        }
        self.restyled_scene(cx);
        cx.notify();
    }

    /// Removes zoom segment `id` and saves the scene as one undoable step.
    pub(super) fn delete_zoom_by_id(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        let removed = {
            let segs = self.materialize_zooms();
            delete_zoom(segs, id)
        };
        if !removed {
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
        if self.playing() {
            self.pause();
        }
        let Some(seg) = self.zooms.iter().find(|z| z.id == id).copied() else {
            return;
        };
        let pointer_t = self.time_at_x(x).unwrap_or(seg.start);
        let grab_offset = (pointer_t - seg.start).clamp(0.0, seg.duration());
        self.select_zoom(Some(id), true, w, cx);
        let inside = self
            .playhead
            .is_some_and(|p| p.time() >= seg.start && p.time() <= seg.end);
        if !inside {
            self.seek_to((seg.start + seg.end) / 2.0, cx);
        }
        self.zoom_drag = Some(ZoomDrag::Move { id, grab_offset });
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
        if self.playing() {
            self.pause();
        }
        self.select_zoom(Some(id), true, w, cx);
        self.zoom_drag = Some(ZoomDrag::Resize { id, edge });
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
        let changed = {
            let segs = self.materialize_zooms();
            match drag {
                ZoomDrag::Move { id, grab_offset } => {
                    move_zoom(segs, id, t - grab_offset, duration)
                }
                ZoomDrag::Resize { id, edge } => resize_zoom(segs, id, edge, t, duration),
            }
        };
        if changed {
            self.refresh_zooms();
            cx.notify();
        }
    }

    /// Finalises a zoom move or resize drag, saving one undoable step and refreshing
    /// the frame still.
    pub(super) fn finish_zoom_drag(&mut self, cx: &mut Context<Self>) {
        if self.zoom_drag.take().is_none() {
            return;
        }
        self.restyled_scene(cx);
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
        let changed = {
            let segs = self.materialize_zooms();
            set_zoom_scale(segs, id, value.start())
        };
        if changed {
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
        let changed = {
            let segs = self.materialize_zooms();
            set_zoom_focus(segs, id, focus)
        };
        if changed {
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
    use super::{ADD_PILL_MAX_W, ADD_PILL_MIN_W, zoom_add_slots};
    use floe_core::{Vec2, ZoomFocus, ZoomOrigin, ZoomSegment};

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
    fn add_pill_slots_appear_only_in_gaps_wide_enough_in_time_and_pixels() {
        let segs = [seg(1, 0.0, 2.0), seg(2, 2.2, 5.0)];
        // 0.2 s gap between seg 1 and 2 is below MIN_ZOOM_DURATION; trailing 5..10 s gap qualifies.
        let slots = zoom_add_slots(&segs, 10.0, 1000.0);
        assert_eq!(slots.len(), 1);
        assert!((slots[0].at - 7.5).abs() < 1e-6);
        assert!(slots[0].width >= ADD_PILL_MIN_W && slots[0].width <= ADD_PILL_MAX_W);
        // On a very narrow lane, even a 1 s gap under 36 px stays uncluttered.
        assert!(zoom_add_slots(&[seg(1, 0.0, 9.0)], 10.0, 200.0).is_empty());
    }
}
