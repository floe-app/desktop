//! Auto-zoom: deciding *when* the camera should move in.
//!
//! The heuristic mirrors how a human editor works: every click is a moment
//! worth looking at, clicks that happen close together belong to one beat,
//! and the camera should arrive slightly before the action and linger a
//! little after it.

use serde::{Deserialize, Serialize};

use crate::{cursor::CursorTrack, geometry::Vec2};

/// What the camera looks at while a segment is active.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ZoomFocus {
    /// Track the (smoothed) cursor.
    FollowCursor,
    /// Stay locked on one point of the surface.
    Fixed { point: Vec2 },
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

/// Replaces the automatic segments in `segments` with freshly generated
/// ones, keeping every manual segment. Auto segments that would overlap a
/// manual one are dropped: the user's edit wins.
pub fn regenerate_auto_zoom(
    segments: &mut Vec<ZoomSegment>,
    track: &CursorTrack,
    config: &ZoomConfig,
    duration: f64,
) {
    segments.retain(|segment| segment.origin == ZoomOrigin::Manual);
    let first_id = segments.iter().map(|segment| segment.id).max().unwrap_or(0) + 1;
    let manual = segments.clone();
    let overlaps_manual = |candidate: &ZoomSegment| {
        manual
            .iter()
            .any(|m| candidate.start < m.end && m.start < candidate.end)
    };
    segments.extend(
        auto_zoom_segments(track, config, duration, first_id)
            .into_iter()
            .filter(|candidate| !overlaps_manual(candidate)),
    );
    segments.sort_by(|a, b| a.start.total_cmp(&b.start));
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
    fn regenerating_keeps_manual_segments() {
        let manual = ZoomSegment {
            id: 7,
            start: 4.5,
            end: 6.0,
            scale: 3.0,
            focus: ZoomFocus::Fixed {
                point: Vec2::new(0.2, 0.2),
            },
            origin: ZoomOrigin::Manual,
        };
        let stale_auto = ZoomSegment {
            id: 8,
            origin: ZoomOrigin::Auto,
            start: 0.0,
            end: 1.0,
            ..manual
        };
        let mut segments = vec![manual, stale_auto];

        // One click collides with the manual segment, one is far away.
        let track = track_with_clicks(&[5.0, 12.0]);
        regenerate_auto_zoom(&mut segments, &track, &ZoomConfig::default(), 20.0);

        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0], manual);
        assert_eq!(segments[1].origin, ZoomOrigin::Auto);
        assert!(segments[1].contains(12.0));
        assert!(segments[1].id > manual.id);
    }
}
