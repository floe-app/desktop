//! Clip fragment cutting on the timeline: the ScreenStudio-style Scissors tool
//! (`C` or transport bar button) lets the user drag across any unwanted fragment
//! (or click start then end) to remove it non-destructively, resize any cut edge
//! via the neighbouring clip handles, and restore individual cuts in one click.
use super::*;
use floe_core::{CutEdge, MIN_CUT_DURATION, add_cut, remove_cut, resize_cut};

/// Active pointer drag belonging to the clip cutting instrument.
#[derive(Clone, Copy, Debug)]
pub(super) enum CutDrag {
    /// Dragging across the clip lane in Cut mode to highlight a fragment to cut out.
    Select { anchor: f64, current: f64 },
    /// Dragging the left or right boundary of an existing cut gap (`index` in
    /// `scene.cuts`).
    Resize { index: usize, edge: CutEdge },
}

/// Computes the ordered `(start, end)` preview span while selecting a fragment to cut,
/// whether from an active pointer drag or between a pending Cut-In click and the
/// hovered cursor position.
pub(super) fn preview_cut_span(
    drag: Option<CutDrag>,
    pending_start: Option<f64>,
    hover_t: Option<f64>,
) -> Option<(f64, f64)> {
    let (a, b) = match drag {
        Some(CutDrag::Select { anchor, current }) => (anchor, current),
        Some(CutDrag::Resize { .. }) => return None,
        None => (pending_start?, hover_t?),
    };
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    (hi - lo >= 0.02).then_some((lo, hi))
}

impl Studio {
    /// Ordered kept clip segments `(start, end)` of the open take after trim and cuts.
    pub(super) fn kept_segments(&self) -> Vec<(f64, f64)> {
        self.playhead
            .map(|p| self.scene().kept_segments(p.duration()))
            .unwrap_or_default()
    }

    /// Total kept duration of the open take after trim and interior cuts, in seconds.
    pub(super) fn kept_duration(&self) -> f64 {
        self.playhead
            .map_or(0.0, |p| self.scene().kept_duration(p.duration()))
    }

    /// Whether the take has either an outer trim or any interior cut fragments.
    pub(super) fn has_clip_edits(&self) -> bool {
        self.scene.trim.is_some() || !self.scene.cuts.is_empty()
    }

    /// Toggle the Scissors cut tool (`C` or transport bar button).
    pub(super) fn toggle_cut_mode(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.opening || self.playhead.is_none() {
            return;
        }
        if self.cut_mode {
            self.exit_cut_mode(cx);
        } else {
            if self.playing() {
                self.pause(cx);
            }
            self.cut_mode = true;
            self.selected_zoom = None;
            self.zoom_hover_t = None;
            cx.notify();
        }
    }

    /// Leave Cut mode and clear any pending Cut-In point or cut preview.
    pub(super) fn exit_cut_mode(&mut self, cx: &mut Context<Self>) {
        let had = self.cut_mode
            || self.cut_pending_start.is_some()
            || self.clip_hover_t.is_some()
            || matches!(self.cut_drag, Some(CutDrag::Select { .. }));
        self.cut_mode = false;
        self.cut_pending_start = None;
        self.clip_hover_t = None;
        if matches!(self.cut_drag, Some(CutDrag::Select { .. })) {
            self.cut_drag = None;
        }
        if had {
            cx.notify();
        }
    }

    /// Restore both outer trim and all interior cut fragments as one undoable step.
    pub(super) fn reset_clip_edits(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.opening || !self.has_clip_edits() {
            return;
        }
        self.scene.trim = None;
        self.scene.cuts.clear();
        self.cut_pending_start = None;
        self.commit_scene(cx);
        self.show_still(cx);
        cx.notify();
    }

    /// Maps window X inside the timeline track to a raw timestamp on the full take.
    fn raw_time_at_x(&self, x: Pixels) -> Option<f64> {
        let (track, playhead) = (self.track?, self.playhead?);
        let width: f32 = track.size.width.into();
        if width <= 0.0 || playhead.duration() <= 0.0 {
            return None;
        }
        let offset: f32 = (x - track.origin.x).into();
        Some(f64::from((offset / width).clamp(0.0, 1.0)) * playhead.duration())
    }

    /// Maps window X inside the timeline track to a timestamp clamped to the outer kept
    /// span (used during active drags so dragging past an edge snaps cleanly to it).
    fn kept_time_at_x(&self, x: Pixels) -> Option<f64> {
        let (from, to) = self.kept()?;
        Some(self.raw_time_at_x(x)?.clamp(from, to))
    }

    /// Update the hover guide over the clip lane while Cut mode is armed. Stays inside
    /// the outer kept span so trimmed-out ends never show a stray cut hairline.
    pub(super) fn hover_clip_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if !self.cut_mode {
            if self.clip_hover_t.take().is_some() {
                cx.notify();
            }
            return;
        }
        let next = self
            .raw_time_at_x(x)
            .zip(self.kept())
            .and_then(|(t, (from, to))| (t >= from && t <= to).then_some(t));
        if self.clip_hover_t != next {
            self.clip_hover_t = next;
            cx.notify();
        }
    }

    /// Begin dragging (or clicking) on the clip lane while Cut mode is armed.
    pub(super) fn begin_cut_select(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.busy() || self.opening {
            return;
        }
        let (Some(t), Some((from, to))) = (self.raw_time_at_x(x), self.kept()) else {
            return;
        };
        if t < from || t > to {
            return;
        }
        if self.playing() {
            self.pause(cx);
        }
        self.selected_zoom = None;
        self.cut_drag = Some(CutDrag::Select {
            anchor: t,
            current: t,
        });
        cx.notify();
    }

    /// Begin dragging the start or end handle of an existing cut gap.
    pub(super) fn begin_cut_resize(&mut self, index: usize, edge: CutEdge, cx: &mut Context<Self>) {
        if self.busy() || self.opening {
            return;
        }
        if self.playing() {
            self.pause(cx);
        }
        self.selected_zoom = None;
        self.cut_pending_start = None;
        self.cut_drag = Some(CutDrag::Resize { index, edge });
        cx.notify();
    }

    /// Update an active cut selection or cut edge resize as the pointer moves.
    pub(super) fn drag_cut_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.cut_drag else {
            return;
        };
        let Some(t) = self.kept_time_at_x(x) else {
            return;
        };
        match drag {
            CutDrag::Select { anchor, .. } => {
                self.cut_drag = Some(CutDrag::Select { anchor, current: t });
                self.clip_hover_t = Some(t);
                cx.notify();
            }
            CutDrag::Resize { index, edge } => {
                let Some(kept) = self.kept() else {
                    return;
                };
                if resize_cut(&mut self.scene.cuts, index, edge, t, kept) {
                    if let Some(playhead) = self.playhead.as_mut() {
                        let boundary = self.scene.cuts.get(index).map(|c| match edge {
                            CutEdge::Start => (c.start - 1.0 / f64::from(playhead.fps())).max(0.0),
                            CutEdge::End => c.end,
                        });
                        if let Some(at) = boundary {
                            playhead.seek(at);
                        }
                    }
                    self.show_still(cx);
                    cx.notify();
                }
            }
        }
    }

    /// Finalise a cut drag (either committing the dragged fragment, recording/finishing
    /// a two-click cut, or committing an edge resize).
    pub(super) fn finish_cut_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.cut_drag.take() else {
            return;
        };
        let Some(kept) = self.kept() else {
            return;
        };
        match drag {
            CutDrag::Select { anchor, current } => {
                if (current - anchor).abs() >= MIN_CUT_DURATION {
                    self.cut_pending_start = None;
                    if add_cut(&mut self.scene.cuts, anchor, current, kept) {
                        self.clamp_to_kept_dir(true);
                        self.commit_scene(cx);
                        self.show_still(cx);
                    }
                } else if let Some(first) = self.cut_pending_start.take() {
                    if (anchor - first).abs() >= MIN_CUT_DURATION
                        && add_cut(&mut self.scene.cuts, first, anchor, kept)
                    {
                        self.clamp_to_kept_dir(true);
                        self.commit_scene(cx);
                        self.show_still(cx);
                    }
                } else {
                    self.cut_pending_start = Some(anchor);
                    if let Some(playhead) = self.playhead.as_mut() {
                        playhead.seek(anchor);
                        self.clamp_to_kept_dir(true);
                    }
                    self.show_still(cx);
                }
            }
            CutDrag::Resize { .. } => {
                self.clamp_to_kept_dir(true);
                self.commit_scene(cx);
                self.show_still(cx);
            }
        }
        cx.notify();
    }

    /// Restore one cut-out fragment by its index in the resolved cuts list.
    pub(super) fn restore_cut_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy() || self.opening {
            return;
        }
        let Some(kept) = self.kept() else {
            return;
        };
        self.scene.cuts = floe_core::normalize_cuts(self.scene.cuts.clone(), kept);
        if remove_cut(&mut self.scene.cuts, index) {
            self.commit_scene(cx);
            self.show_still(cx);
            cx.notify();
        }
    }

    /// Current cut preview fragment `(start, end)` to highlight on the clip lane.
    pub(super) fn active_cut_preview(&self) -> Option<(f64, f64)> {
        preview_cut_span(self.cut_drag, self.cut_pending_start, self.clip_hover_t)
    }
}

#[cfg(test)]
mod tests {
    use super::{CutDrag, preview_cut_span};

    #[test]
    fn preview_cut_span_tracks_drag_or_two_click_hover() {
        assert_eq!(
            preview_cut_span(
                Some(CutDrag::Select {
                    anchor: 5.0,
                    current: 3.0
                }),
                None,
                None
            ),
            Some((3.0, 5.0))
        );
        assert_eq!(
            preview_cut_span(None, Some(2.0), Some(4.5)),
            Some((2.0, 4.5))
        );
        // Tiny sub-frame jitter does not flash a zero-width preview box.
        assert_eq!(preview_cut_span(None, Some(2.0), Some(2.01)), None);
    }
}
