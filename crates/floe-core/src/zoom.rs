//! Auto-zoom and timeline zoom editing: deciding *when* and *how much* the camera
//! moves in.
//!
//! The auto-zoom heuristic mirrors how a human editor works: every click is a moment
//! worth looking at, clicks that happen close together belong to one beat, and the
//! camera should arrive slightly before the action and linger a little after it.
//!
//! Manual timeline edits (adding, moving, resizing, retuning or deleting individual
//! segments) all pass through the pure operations here so segments stay sorted,
//! non-overlapping and clamped to the take's duration.

use serde::{Deserialize, Serialize};

use crate::{cursor::CursorTrack, geometry::Vec2};

/// Shortest span a zoom segment can be resized or created to, in seconds.
pub const MIN_ZOOM_DURATION: f64 = 0.4;
/// Default duration of a newly inserted manual zoom segment, in seconds.
pub const DEFAULT_NEW_ZOOM_DURATION: f64 = 2.0;
/// Smallest magnification offered for a zoom segment.
pub const MIN_ZOOM_SCALE: f32 = 1.25;
/// Largest magnification offered for a zoom segment.
pub const MAX_ZOOM_SCALE: f32 = 3.0;

/// Which end of a zoom segment a resize operation drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomEdge {
    Start,
    End,
}

/// What the camera looks at while a segment is active.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ZoomFocus {
    /// Track the (smoothed) cursor.
    FollowCursor,
    /// Stay locked on one point of the surface.
    Fixed { point: Vec2 },
}

impl ZoomFocus {
    /// Keeps a fixed target point inside the normalised `0..=1` surface, replacing
    /// non-finite coordinates with the surface centre so corrupt scenes stay safe.
    pub fn clamped(self) -> Self {
        let safe = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        match self {
            Self::FollowCursor => Self::FollowCursor,
            Self::Fixed { point } => Self::Fixed {
                point: Vec2::new(safe(point.x), safe(point.y)),
            },
        }
    }
}

/// Who created a segment. Regenerating auto-zoom only replaces `Auto`
/// segments, so manual edits are never thrown away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoomOrigin {
    Auto,
    Manual,
}

/// A span of the timeline during which the camera is zoomed in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoomSegment {
    /// Stable identity for selection in the editor.
    pub id: u64,
    /// Start time in seconds.
    pub start: f64,
    /// End time in seconds (the camera starts easing back out here).
    pub end: f64,
    /// Magnification: `2.0` shows half the surface in each dimension.
    pub scale: f32,
    pub focus: ZoomFocus,
    pub origin: ZoomOrigin,
}

impl ZoomSegment {
    pub fn duration(&self) -> f64 {
        self.end - self.start
    }

    pub fn contains(&self, t: f64) -> bool {
        t >= self.start && t < self.end
    }
}

/// Tunables for [`auto_zoom_segments`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoomConfig {
    /// Master switch for automatic zooming.
    pub enabled: bool,
    /// Magnification of generated segments.
    pub scale: f32,
    /// How long before a click the camera starts moving in (seconds).
    pub lead_in: f64,
    /// How long the camera stays after the last click of a group (seconds).
    pub hold: f64,
    /// Two zooms closer together than this are merged instead of zooming
    /// out and straight back in (seconds).
    pub merge_gap: f64,
}

impl Default for ZoomConfig {
    fn default() -> Self {
        ZoomConfig {
            enabled: true,
            scale: 2.0,
            lead_in: 0.45,
            hold: 1.6,
            merge_gap: 1.2,
        }
    }
}

/// Generates zoom segments from the clicks in `track`.
///
/// Returns segments sorted by time, non-overlapping and clamped to
/// `0..=duration`. Ids start at `first_id` and increase by one.
pub fn auto_zoom_segments(
    track: &CursorTrack,
    config: &ZoomConfig,
    duration: f64,
    first_id: u64,
) -> Vec<ZoomSegment> {
    if !config.enabled || duration <= 0.0 {
        return Vec::new();
    }

    let mut clicks: Vec<f64> = track
        .clicks
        .iter()
        .map(|click| click.t)
        .filter(|t| (0.0..=duration).contains(t))
        .collect();
    clicks.sort_by(f64::total_cmp);

    // Fold clicks into `(start, end)` spans, extending the current span while
    // the next click's zoom would begin before the camera had time to leave.
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for t in clicks {
        let (start, end) = (t - config.lead_in, t + config.hold);
        match spans.last_mut() {
            Some(span) if start <= span.1 + config.merge_gap => span.1 = span.1.max(end),
            _ => spans.push((start, end)),
        }
    }

    spans
        .into_iter()
        .map(|(start, end)| (start.max(0.0), end.min(duration)))
        .filter(|(start, end)| end > start)
        .zip(first_id..)
        .map(|((start, end), id)| ZoomSegment {
            id,
            start,
            end,
            scale: config.scale.max(1.0),
            focus: ZoomFocus::FollowCursor,
            origin: ZoomOrigin::Auto,
        })
        .collect()
}

/// Next unused zoom segment id (always at least 1).
pub fn next_zoom_id(segments: &[ZoomSegment]) -> u64 {
    segments.iter().map(|s| s.id).max().unwrap_or(0) + 1
}

/// Highest magnification across `segments`, or `1.0` when empty.
pub fn max_zoom_scale(segments: &[ZoomSegment]) -> f32 {
    segments
        .iter()
        .filter(|s| s.scale.is_finite())
        .map(|s| s.scale)
        .fold(1.0_f32, f32::max)
        .clamp(1.0, 4.0)
}

/// Enforces all timeline invariants on `segments`: finite bounds clamped inside
/// `0..=duration`, sorted by start time, strictly non-overlapping, valid scale and
/// focus, and unique non-zero ids.
pub fn normalize_zooms(segments: Vec<ZoomSegment>, duration: f64) -> Vec<ZoomSegment> {
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let mut cleaned: Vec<ZoomSegment> = segments
        .into_iter()
        .filter(|s| s.start.is_finite() && s.end.is_finite())
        .map(|mut s| {
            s.start = s.start.clamp(0.0, duration);
            s.end = s.end.clamp(s.start, duration);
            s.scale = if s.scale.is_finite() {
                s.scale.clamp(1.0, 4.0)
            } else {
                2.0
            };
            s.focus = s.focus.clamped();
            s
        })
        .filter(|s| s.end - s.start > 1e-6)
        .collect();
    cleaned.sort_by(|a, b| a.start.total_cmp(&b.start).then_with(|| a.id.cmp(&b.id)));

    let mut out: Vec<ZoomSegment> = Vec::with_capacity(cleaned.len());
    let mut next_id = cleaned.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let mut used_ids = std::collections::HashSet::with_capacity(cleaned.len());
    for mut seg in cleaned {
        if let Some(prev) = out.last() {
            seg.start = seg.start.max(prev.end);
        }
        if seg.end - seg.start <= 1e-6 {
            continue;
        }
        if seg.id == 0 || !used_ids.insert(seg.id) {
            seg.id = next_id;
            next_id += 1;
            used_ids.insert(seg.id);
        }
        out.push(seg);
    }
    out
}

/// Open gaps along `0..=duration` between `segments` that are at least `min_gap`
/// seconds wide, in chronological order.
pub fn free_gaps(segments: &[ZoomSegment], duration: f64, min_gap: f64) -> Vec<(f64, f64)> {
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let min_gap = min_gap.max(0.0);
    let mut gaps = Vec::new();
    let mut cursor = 0.0_f64;
    for seg in segments {
        let start = seg.start.clamp(0.0, duration);
        let end = seg.end.clamp(start, duration);
        if start - cursor >= min_gap - 1e-9 {
            gaps.push((cursor, start));
        }
        cursor = cursor.max(end);
    }
    if duration - cursor >= min_gap - 1e-9 {
        gaps.push((cursor, duration));
    }
    gaps
}

/// The open room `(start, end)` around `at` where a new zoom segment fits: the free gap
/// it lies in, kept inside the clip `within`. `None` if `at` is taken by a segment or
/// outside the clip, or if the room is shorter than [`MIN_ZOOM_DURATION`].
pub fn zoom_room(
    segments: &[ZoomSegment],
    at: f64,
    duration: f64,
    within: (f64, f64),
) -> Option<(f64, f64)> {
    if !at.is_finite() {
        return None;
    }
    free_gaps(segments, duration, MIN_ZOOM_DURATION)
        .into_iter()
        .map(|(lo, hi)| (lo.max(within.0), hi.min(within.1)))
        .find(|&(lo, hi)| hi - lo >= MIN_ZOOM_DURATION - 1e-9 && at >= lo - 1e-9 && at <= hi + 1e-9)
}

/// Inserts a new manual zoom segment around `at`, keeping `segments` sorted and
/// non-overlapping and the new one inside the clip `within`. Returns the new segment's
/// id, or `None` with `segments` untouched if there is no [`zoom_room`] for it.
pub fn add_zoom_within(
    segments: &mut Vec<ZoomSegment>,
    at: f64,
    duration: f64,
    within: (f64, f64),
    scale: f32,
    focus: ZoomFocus,
) -> Option<u64> {
    let (lo, hi) = zoom_room(segments, at, duration, within)?;
    let span = DEFAULT_NEW_ZOOM_DURATION.min(hi - lo);
    // A segment that fills the room may compute a last start just before the room.
    let start = (at - span / 2.0).clamp(lo, (hi - span).max(lo));
    let end = (start + span).min(hi);
    let id = next_zoom_id(segments);
    segments.push(ZoomSegment {
        id,
        start,
        end,
        scale: scale.clamp(MIN_ZOOM_SCALE, MAX_ZOOM_SCALE),
        focus: focus.clamped(),
        origin: ZoomOrigin::Manual,
    });
    segments.sort_by(|a, b| a.start.total_cmp(&b.start));
    Some(id)
}

/// [`add_zoom_within`] the whole take.
pub fn add_zoom(
    segments: &mut Vec<ZoomSegment>,
    at: f64,
    duration: f64,
    scale: f32,
    focus: ZoomFocus,
) -> Option<u64> {
    if !at.is_finite() || !duration.is_finite() || duration < MIN_ZOOM_DURATION {
        return None;
    }
    let at = at.clamp(0.0, duration);
    add_zoom_within(segments, at, duration, (0.0, duration), scale, focus)
}

/// Slides segment `id` to `new_start` while preserving its duration and staying
/// strictly between its neighbouring segments and `0..=duration`.
pub fn move_zoom(segments: &mut [ZoomSegment], id: u64, new_start: f64, duration: f64) -> bool {
    let Some(i) = segments.iter().position(|s| s.id == id) else {
        return false;
    };
    if !new_start.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return false;
    }
    let lo = i.checked_sub(1).map_or(0.0, |p| segments[p].end);
    let hi = segments
        .get(i + 1)
        .map_or(duration, |n| n.start.min(duration));
    let len = segments[i].duration().min(hi - lo).max(0.0);
    let start = new_start.clamp(lo, (hi - len).max(lo));
    let end = (start + len).min(hi);
    let changed = (segments[i].start - start).abs() > 1e-9 || (segments[i].end - end).abs() > 1e-9;
    segments[i].start = start;
    segments[i].end = end;
    changed
}

/// Moves `edge` of segment `id` towards `new_time`, enforcing [`MIN_ZOOM_DURATION`]
/// and clamping against neighbouring segments and `0..=duration`.
pub fn resize_zoom(
    segments: &mut [ZoomSegment],
    id: u64,
    edge: ZoomEdge,
    new_time: f64,
    duration: f64,
) -> bool {
    let Some(i) = segments.iter().position(|s| s.id == id) else {
        return false;
    };
    if !new_time.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return false;
    }
    let lo = i.checked_sub(1).map_or(0.0, |p| segments[p].end);
    let hi = segments
        .get(i + 1)
        .map_or(duration, |n| n.start.min(duration));
    let min_len = MIN_ZOOM_DURATION.min(hi - lo);
    match edge {
        ZoomEdge::Start => {
            let max_start = (segments[i].end - min_len).max(lo);
            let start = new_time.clamp(lo, max_start);
            let changed = (segments[i].start - start).abs() > 1e-9;
            segments[i].start = start;
            changed
        }
        ZoomEdge::End => {
            let min_end = (segments[i].start + min_len).min(hi);
            let end = new_time.clamp(min_end, hi);
            let changed = (segments[i].end - end).abs() > 1e-9;
            segments[i].end = end;
            changed
        }
    }
}

/// Sets the magnification of segment `id`, clamped to `[MIN_ZOOM_SCALE, MAX_ZOOM_SCALE]`.
pub fn set_zoom_scale(segments: &mut [ZoomSegment], id: u64, scale: f32) -> bool {
    let Some(seg) = segments.iter_mut().find(|s| s.id == id) else {
        return false;
    };
    if !scale.is_finite() {
        return false;
    }
    let next = scale.clamp(MIN_ZOOM_SCALE, MAX_ZOOM_SCALE);
    let changed = (seg.scale - next).abs() > 1e-6;
    seg.scale = next;
    changed
}

/// Updates the focus mode/target of segment `id`.
pub fn set_zoom_focus(segments: &mut [ZoomSegment], id: u64, focus: ZoomFocus) -> bool {
    let Some(seg) = segments.iter_mut().find(|s| s.id == id) else {
        return false;
    };
    let next = focus.clamped();
    let changed = seg.focus != next;
    seg.focus = next;
    changed
}

/// Removes segment `id`. Returns `true` if a segment was removed.
pub fn delete_zoom(segments: &mut Vec<ZoomSegment>, id: u64) -> bool {
    let before = segments.len();
    segments.retain(|s| s.id != id);
    segments.len() != before
}

/// Regenerates `Auto` zoom segments from `pointer` and `config` while preserving
/// every `Manual` segment in `existing`. Auto spans that would overlap a manual
/// segment are omitted so manual edits always win.
pub fn merge_auto_zooms(
    existing: &[ZoomSegment],
    pointer: &CursorTrack,
    config: &ZoomConfig,
    duration: f64,
) -> Vec<ZoomSegment> {
    let manuals: Vec<ZoomSegment> = existing
        .iter()
        .copied()
        .filter(|s| s.origin == ZoomOrigin::Manual)
        .collect();
    let mut merged = manuals.clone();
    if config.enabled {
        let first_id = next_zoom_id(&manuals);
        for seg in auto_zoom_segments(pointer, config, duration, first_id) {
            let collides = manuals
                .iter()
                .any(|m| seg.start < m.end - 1e-6 && seg.end > m.start + 1e-6);
            if !collides {
                merged.push(seg);
            }
        }
    }
    normalize_zooms(merged, duration)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor::MouseButton;

    fn track_with_clicks(times: &[f64]) -> CursorTrack {
        let mut track = CursorTrack::new();
        for &t in times {
            track.push_click(t, Vec2::CENTER, MouseButton::Left);
        }
        track
    }

    #[test]
    fn a_single_click_becomes_one_segment_around_it() {
        let config = ZoomConfig::default();
        let segments = auto_zoom_segments(&track_with_clicks(&[5.0]), &config, 20.0, 1);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].id, 1);
        assert!((segments[0].start - (5.0 - config.lead_in)).abs() < 1e-9);
        assert!((segments[0].end - (5.0 + config.hold)).abs() < 1e-9);
        assert_eq!(segments[0].focus, ZoomFocus::FollowCursor);
    }

    #[test]
    fn nearby_clicks_merge_and_distant_clicks_do_not() {
        let config = ZoomConfig::default();
        let track = track_with_clicks(&[2.0, 2.8, 4.0, 15.0]);
        let segments = auto_zoom_segments(&track, &config, 30.0, 1);
        assert_eq!(segments.len(), 2);
        assert!((segments[0].end - (4.0 + config.hold)).abs() < 1e-9);
        assert!(segments[1].contains(15.0));
        assert!(segments.windows(2).all(|pair| pair[0].end <= pair[1].start));
    }

    #[test]
    fn a_new_zoom_fills_room_of_any_length_without_leaving_it() {
        // A clip from frame 12 to 45 at 30 fps ends before `start + (end - start)`.
        let clip = (12. / 30., 45. / 30.);
        let mut segs = Vec::new();
        add_zoom_within(&mut segs, 0.9, 3., clip, 2., ZoomFocus::FollowCursor).unwrap();
        assert_eq!(segs[0].start, clip.0);
        assert!((segs[0].end - clip.1).abs() < 1e-9 && segs[0].end <= clip.1);

        // Every clip on the frame grid, and the same room between two neighbours.
        for fps in [24., 25., 30., 50., 60.] {
            for first in 0..90 {
                for frames in 1..150 {
                    let (lo, hi) = (f64::from(first) / fps, f64::from(first + frames) / fps);
                    for at in [lo, (lo + hi) / 2., hi] {
                        let mut clipped = Vec::new();
                        let id = add_zoom_within(
                            &mut clipped,
                            at,
                            20.,
                            (lo, hi),
                            2.,
                            ZoomFocus::FollowCursor,
                        );
                        assert_eq!(id.is_some(), hi - lo >= MIN_ZOOM_DURATION - 1e-9);
                        let near = |id, start, end| ZoomSegment {
                            id,
                            start,
                            end,
                            scale: 2.,
                            focus: ZoomFocus::FollowCursor,
                            origin: ZoomOrigin::Manual,
                        };
                        let mut between = vec![near(1, 0., lo), near(2, hi, 20.)];
                        let added = add_zoom(&mut between, at, 20., 2., ZoomFocus::FollowCursor);
                        assert_eq!(added.is_some(), id.is_some());
                        let new = clipped.iter().chain(between.iter().filter(|z| z.id > 2));
                        for z in new {
                            assert!(z.start >= lo && z.end <= hi && z.start < z.end);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn segments_are_clamped_to_the_recording() {
        let segments = auto_zoom_segments(
            &track_with_clicks(&[0.1, 9.9]),
            &ZoomConfig::default(),
            10.0,
            1,
        );
        assert_eq!(segments.first().unwrap().start, 0.0);
        assert_eq!(segments.last().unwrap().end, 10.0);
    }

    #[test]
    fn disabled_config_generates_nothing() {
        let config = ZoomConfig {
            enabled: false,
            ..ZoomConfig::default()
        };
        assert!(auto_zoom_segments(&track_with_clicks(&[1.0]), &config, 10.0, 1).is_empty());
    }

    #[test]
    fn add_move_resize_retune_and_delete_preserve_timeline_invariants() {
        let mut segs = Vec::new();
        let a = add_zoom(&mut segs, 2.0, 10.0, 2.0, ZoomFocus::FollowCursor).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].origin, ZoomOrigin::Manual);
        assert!((segs[0].start - 1.0).abs() < 1e-9 && (segs[0].end - 3.0).abs() < 1e-9);

        // Adding inside an existing segment is refused.
        assert_eq!(
            add_zoom(&mut segs, 2.0, 10.0, 2.0, ZoomFocus::FollowCursor),
            None
        );

        let b = add_zoom(
            &mut segs,
            7.0,
            10.0,
            2.5,
            ZoomFocus::Fixed {
                point: Vec2::new(0.25, 0.75),
            },
        )
        .unwrap();
        assert_eq!(segs.len(), 2);

        // Moving segment A past B clamps cleanly against B's start.
        assert!(move_zoom(&mut segs, a, 9.0, 10.0));
        assert!((segs[0].end - segs[1].start).abs() < 1e-9);
        assert!((segs[0].duration() - 2.0).abs() < 1e-9);

        // Resizing cannot cross a touching neighbour; once space opens, it clamps cleanly.
        assert!(!resize_zoom(&mut segs, b, ZoomEdge::Start, 0.0, 10.0));
        assert!(move_zoom(&mut segs, a, 1.0, 10.0));
        assert!(resize_zoom(&mut segs, b, ZoomEdge::Start, 0.0, 10.0));
        assert!((segs[1].start - segs[0].end).abs() < 1e-9);
        assert!(resize_zoom(&mut segs, b, ZoomEdge::End, 0.0, 10.0));
        assert!((segs[1].duration() - MIN_ZOOM_DURATION).abs() < 1e-9);

        // Per-segment depth and focus edits only affect the targeted segment.
        assert!(set_zoom_scale(&mut segs, a, 2.75));
        assert_eq!(segs[0].scale, 2.75);
        assert_eq!(segs[1].scale, 2.5);
        assert_eq!(max_zoom_scale(&segs), 2.75);

        assert!(set_zoom_focus(
            &mut segs,
            a,
            ZoomFocus::Fixed {
                point: Vec2::new(1.5, -0.2),
            }
        ));
        assert_eq!(
            segs[0].focus,
            ZoomFocus::Fixed {
                point: Vec2::new(1.0, 0.0),
            }
        );

        // Deleting removes only that id.
        assert!(delete_zoom(&mut segs, a));
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].id, b);
    }

    #[test]
    fn free_gaps_reports_open_spans_wide_enough_for_a_zoom() {
        let mut segs = Vec::new();
        add_zoom(&mut segs, 1.0, 10.0, 2.0, ZoomFocus::FollowCursor);
        add_zoom(&mut segs, 5.0, 10.0, 2.0, ZoomFocus::FollowCursor);
        let gaps = free_gaps(&segs, 10.0, MIN_ZOOM_DURATION);
        assert_eq!(gaps, vec![(2.0, 4.0), (6.0, 10.0)]);
    }

    #[test]
    fn merge_auto_zooms_keeps_manual_segments_and_skips_collisions() {
        let mut manual = Vec::new();
        let manual_id = add_zoom(
            &mut manual,
            5.0,
            20.0,
            2.75,
            ZoomFocus::Fixed {
                point: Vec2::CENTER,
            },
        )
        .unwrap();
        let track = track_with_clicks(&[5.2, 14.0]);
        let merged = merge_auto_zooms(&manual, &track, &ZoomConfig::default(), 20.0);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, manual_id);
        assert_eq!(merged[0].origin, ZoomOrigin::Manual);
        assert_eq!(merged[0].scale, 2.75);
        assert_eq!(merged[1].origin, ZoomOrigin::Auto);
        assert!(merged[1].contains(14.0));
    }

    #[test]
    fn zoom_focus_clamped_replaces_non_finite_coordinates_with_center() {
        let bad = ZoomFocus::Fixed {
            point: Vec2::new(f32::NAN, f32::INFINITY),
        };
        assert_eq!(
            bad.clamped(),
            ZoomFocus::Fixed {
                point: Vec2::CENTER
            }
        );
    }
}
