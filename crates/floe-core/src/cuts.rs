//! Non-destructive interior cut fragments on a take's timeline.
//!
//! The source recording is never rewritten: a take's kept output is its [`crate::Trim`]
//! span minus any [`CutRange`] gaps stored in [`Scene::cuts`]. Preview playback,
//! timeline rendering and MP4/GIF export all derive the kept clip segments through
//! the pure functions here so they stay frame-accurate and consistent.

use serde::{Deserialize, Serialize};

use crate::scene::Scene;

/// Shortest cut fragment accepted when dragging or resizing a cut, in seconds.
pub const MIN_CUT_DURATION: f64 = 0.1;

/// Shortest kept clip piece preserved between two adjacent cuts when resizing an
/// interior cut edge, in seconds.
pub const MIN_CLIP_SEGMENT: f64 = 0.2;

/// Tolerance for treating floating-point timestamps as equal or adjacent.
const EPS: f64 = 1e-6;

/// One removed fragment of the take, in seconds of the untouched source recording.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CutRange {
    pub start: f64,
    pub end: f64,
}

impl CutRange {
    pub fn duration(self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// Which boundary of a [`CutRange`] is being dragged on the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutEdge {
    Start,
    End,
}

/// Canonicalises `cuts` within the outer `kept` span `(from, to)`: drops non-finite
/// or empty spans, clamps to `kept`, sorts by `start` and merges overlapping or
/// touching gaps. If the cuts would leave less than `Scene::MIN_KEPT` kept, returns
/// an empty list rather than emptying the take.
pub fn normalize_cuts(cuts: Vec<CutRange>, kept: (f64, f64)) -> Vec<CutRange> {
    let from = kept.0.max(0.0);
    let to = kept.1.max(from);
    if !from.is_finite() || !to.is_finite() || to - from <= EPS {
        return Vec::new();
    }
    let mut clean: Vec<CutRange> = cuts
        .into_iter()
        .filter(|c| c.start.is_finite() && c.end.is_finite())
        .map(|c| {
            let (a, b) = if c.start <= c.end {
                (c.start, c.end)
            } else {
                (c.end, c.start)
            };
            CutRange {
                start: a.clamp(from, to),
                end: b.clamp(from, to),
            }
        })
        .filter(|c| c.end - c.start > EPS)
        .collect();

    clean.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));

    let mut merged: Vec<CutRange> = Vec::with_capacity(clean.len());
    for cut in clean {
        if let Some(last) = merged.last_mut()
            && cut.start <= last.end + EPS
        {
            last.end = last.end.max(cut.end);
        } else {
            merged.push(cut);
        }
    }

    let removed: f64 = merged.iter().map(|c| c.duration()).sum();
    let min_kept = Scene::MIN_KEPT.min(to - from);
    if (to - from) - removed + EPS < min_kept {
        return Vec::new();
    }
    merged
}

/// Ordered, disjoint source-time segments `(start, end)` kept after applying `cuts`
/// inside the outer `kept` span.
pub fn kept_segments(kept: (f64, f64), cuts: &[CutRange]) -> Vec<(f64, f64)> {
    let from = kept.0.max(0.0);
    let to = kept.1.max(from);
    if !from.is_finite() || !to.is_finite() || to - from <= EPS {
        return Vec::new();
    }
    let norm = normalize_cuts(cuts.to_vec(), (from, to));
    if norm.is_empty() {
        return vec![(from, to)];
    }
    let mut segments = Vec::with_capacity(norm.len() + 1);
    let mut cursor = from;
    for cut in norm {
        if cut.start - cursor > EPS {
            segments.push((cursor, cut.start));
        }
        cursor = cut.end.max(cursor);
    }
    if to - cursor > EPS {
        segments.push((cursor, to));
    }
    if segments.is_empty() {
        vec![(from, to)]
    } else {
        segments
    }
}

/// Total kept duration across `segments`, in seconds.
pub fn segments_duration(segments: &[(f64, f64)]) -> f64 {
    segments.iter().map(|(s, e)| (e - s).max(0.0)).sum()
}

/// Cuts out the fragment between `a` and `b` seconds inside `kept`. Returns `true`
/// when `cuts` changed, or `false` if the fragment was shorter than
/// [`MIN_CUT_DURATION`] or would leave less than [`Scene::MIN_KEPT`] kept.
pub fn add_cut(cuts: &mut Vec<CutRange>, a: f64, b: f64, kept: (f64, f64)) -> bool {
    let from = kept.0.max(0.0);
    let to = kept.1.max(from);
    if !a.is_finite() || !b.is_finite() || to - from <= EPS {
        return false;
    }
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let start = start.clamp(from, to);
    let end = end.clamp(from, to);
    if end - start + EPS < MIN_CUT_DURATION {
        return false;
    }

    let mut candidate = cuts.clone();
    candidate.push(CutRange { start, end });
    let norm = normalize_cuts(candidate, (from, to));
    // Reject if normalization had to drop everything because too little stayed kept.
    if norm.is_empty() {
        return false;
    }
    let prev = normalize_cuts(cuts.clone(), (from, to));
    if norm == prev {
        return false;
    }
    *cuts = norm;
    true
}

/// Restores the cut fragment at `index`. Returns `true` if removed.
pub fn remove_cut(cuts: &mut Vec<CutRange>, index: usize) -> bool {
    if index >= cuts.len() {
        return false;
    }
    cuts.remove(index);
    true
}

/// Moves one edge of `cuts[index]` to `target`, keeping the cut at least
/// [`MIN_CUT_DURATION`] wide, keeping neighbouring clip pieces at least
/// [`MIN_CLIP_SEGMENT`] wide and preserving at least [`Scene::MIN_KEPT`] total.
pub fn resize_cut(
    cuts: &mut Vec<CutRange>,
    index: usize,
    edge: CutEdge,
    target: f64,
    kept: (f64, f64),
) -> bool {
    if !target.is_finite() {
        return false;
    }
    let from = kept.0.max(0.0);
    let to = kept.1.max(from);
    let mut norm = normalize_cuts(cuts.clone(), (from, to));
    if index >= norm.len() {
        return false;
    }
    let current = norm[index];
    let prev_end = index.checked_sub(1).map_or(from, |i| norm[i].end);
    let next_start = norm.get(index + 1).map_or(to, |c| c.start);

    // Reserve at least MIN_CLIP_SEGMENT on the side shared with another cut so two
    // cuts don't collapse a clip piece to zero unexpectedly during an edge drag.
    let floor = if index > 0 {
        (prev_end + MIN_CLIP_SEGMENT).min(current.start)
    } else {
        from
    };
    let ceiling = if index + 1 < norm.len() {
        (next_start - MIN_CLIP_SEGMENT).max(current.end)
    } else {
        to
    };

    let updated = match edge {
        CutEdge::Start => {
            let max_start = (current.end - MIN_CUT_DURATION).max(floor);
            CutRange {
                start: target.clamp(floor, max_start),
                end: current.end,
            }
        }
        CutEdge::End => {
            let min_end = (current.start + MIN_CUT_DURATION).min(ceiling);
            CutRange {
                start: current.start,
                end: target.clamp(min_end, ceiling),
            }
        }
    };

    if (updated.start - current.start).abs() <= EPS && (updated.end - current.end).abs() <= EPS {
        return false;
    }

    norm[index] = updated;
    let removed: f64 = norm.iter().map(|c| c.duration()).sum();
    let min_kept = Scene::MIN_KEPT.min(to - from);
    if (to - from) - removed + EPS < min_kept {
        return false;
    }
    *cuts = norm;
    true
}

/// Keeps a source timestamp `t` inside one of `segments`. When `t` falls inside a
/// removed cut gap between two segments, `prefer_forward` chooses whether to land on
/// the following segment's start (`true`) or the preceding segment's end (`false`).
pub fn snap_to_kept(segments: &[(f64, f64)], t: f64, prefer_forward: bool) -> f64 {
    let Some(&(first_start, _)) = segments.first() else {
        return t.max(0.0);
    };
    let &(_, last_end) = segments.last().unwrap();
    if t <= first_start + EPS {
        return first_start;
    }
    if t >= last_end - EPS {
        return last_end;
    }
    for (i, &(s, e)) in segments.iter().enumerate() {
        if t >= s - EPS && t <= e + EPS {
            return t.clamp(s, e);
        }
        if let Some(&(next_s, _)) = segments.get(i + 1)
            && t > e
            && t < next_s
        {
            return if prefer_forward { next_s } else { e };
        }
    }
    last_end
}

/// Maps an output timestamp `out_t` (`0..=segments_duration(segments)`) to its
/// original timestamp in the untouched source recording, so cursor motion and camera
/// zooms stay aligned across every cut.
///
/// A segment holds the frames from its start up to, but not including, its end, so the
/// time where two segments meet is the first frame after the cut. Only the last segment
/// answers with its own end.
pub fn source_time_at_output(segments: &[(f64, f64)], out_t: f64) -> f64 {
    let Some(&(first_start, _)) = segments.first() else {
        return out_t.max(0.0);
    };
    let mut remaining = out_t.max(0.0);
    for &(s, e) in segments {
        let len = (e - s).max(0.0);
        if remaining < len - EPS {
            return (s + remaining).clamp(s, e);
        }
        remaining -= len;
    }
    segments.last().map_or(first_start, |&(_, e)| e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sorts_clamps_and_merges_overlapping_cuts() {
        let cuts = vec![
            CutRange {
                start: 6.0,
                end: 8.0,
            },
            CutRange {
                start: 2.0,
                end: 4.0,
            },
            CutRange {
                start: 3.5,
                end: 5.0,
            },
            CutRange {
                start: -2.0,
                end: 1.5,
            },
        ];
        let norm = normalize_cuts(cuts, (1.0, 10.0));
        assert_eq!(
            norm,
            vec![
                CutRange {
                    start: 1.0,
                    end: 1.5
                },
                CutRange {
                    start: 2.0,
                    end: 5.0
                },
                CutRange {
                    start: 6.0,
                    end: 8.0
                },
            ]
        );
    }

    #[test]
    fn kept_segments_splits_outer_span_around_cuts() {
        let segs = kept_segments(
            (0.5, 10.0),
            &[
                CutRange {
                    start: 2.0,
                    end: 3.5,
                },
                CutRange {
                    start: 6.0,
                    end: 7.0,
                },
            ],
        );
        assert_eq!(segs, vec![(0.5, 2.0), (3.5, 6.0), (7.0, 10.0)]);
        assert!((segments_duration(&segs) - 7.0).abs() < 1e-9);
    }

    #[test]
    fn add_cut_rejects_too_short_or_whole_take_removal() {
        let mut cuts = Vec::new();
        assert!(!add_cut(&mut cuts, 2.0, 2.05, (0.0, 10.0)));
        assert!(!add_cut(&mut cuts, 0.0, 9.95, (0.0, 10.0)));
        assert!(cuts.is_empty());

        assert!(add_cut(&mut cuts, 5.0, 3.0, (0.0, 10.0)));
        assert_eq!(
            cuts,
            vec![CutRange {
                start: 3.0,
                end: 5.0
            }]
        );
    }

    #[test]
    fn resize_cut_respects_min_cut_and_neighbour_clip_room() {
        let mut cuts = vec![
            CutRange {
                start: 2.0,
                end: 3.0,
            },
            CutRange {
                start: 5.0,
                end: 6.0,
            },
        ];
        assert!(resize_cut(&mut cuts, 0, CutEdge::End, 4.95, (0.0, 10.0)));
        // Stopped at 5.0 - MIN_CLIP_SEGMENT = 4.8 so a clip piece survives between cuts.
        assert!((cuts[0].end - 4.8).abs() < 1e-6);

        assert!(resize_cut(&mut cuts, 1, CutEdge::Start, 5.99, (0.0, 10.0)));
        // Stopped at 6.0 - MIN_CUT_DURATION = 5.9.
        assert!((cuts[1].start - 5.9).abs() < 1e-6);
    }

    #[test]
    fn snap_and_source_time_mapping_skip_removed_gaps() {
        let segs = kept_segments(
            (1.0, 10.0),
            &[
                CutRange {
                    start: 3.0,
                    end: 5.0,
                },
                CutRange {
                    start: 7.0,
                    end: 8.0,
                },
            ],
        );
        // Segments: [1..3] (2s), [5..7] (2s), [8..10] (2s) => total 6s.
        assert!((snap_to_kept(&segs, 4.0, true) - 5.0).abs() < 1e-9);
        assert!((snap_to_kept(&segs, 4.0, false) - 3.0).abs() < 1e-9);
        assert!((snap_to_kept(&segs, 6.0, true) - 6.0).abs() < 1e-9);

        assert!((source_time_at_output(&segs, 0.0) - 1.0).abs() < 1e-9);
        assert!((source_time_at_output(&segs, 1.5) - 2.5).abs() < 1e-9);
        assert!((source_time_at_output(&segs, 2.5) - 5.5).abs() < 1e-9);
        assert!((source_time_at_output(&segs, 4.5) - 8.5).abs() < 1e-9);
        assert!((source_time_at_output(&segs, 6.0) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn the_frame_where_two_segments_meet_is_the_first_one_after_the_cut() {
        let segs = kept_segments(
            (0.0, 3.0),
            &[CutRange {
                start: 1.0,
                end: 2.0,
            }],
        );
        for (frame, source) in [(29, 29.0 / 30.0), (30, 2.0), (31, 61.0 / 30.0), (60, 3.0)] {
            let t = source_time_at_output(&segs, f64::from(frame) / 30.0);
            assert!((t - source).abs() < 1e-9, "frame {frame} is read at {t}");
        }
        // A sum of frame times may land a rounding error short of the meeting point.
        assert_eq!(source_time_at_output(&segs, 1.0 - 1e-12), 2.0);
    }
}
