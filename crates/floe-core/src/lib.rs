//! # floe-core
//!
//! The engine behind Floe's exports: cursor smoothing, auto-zoom, the virtual
//! camera and scene framing. It has no UI or platform code, so the exporter and
//! the studio share it and it is unit tested on its own.
//!
//! The pipeline from raw input to a finished shot:
//!
//! ```text
//! CursorTrack ──smooth──▶ SmoothedCursor ─┐
//!      │                                  ├──▶ CameraPath ──▶ Camera at time t
//!      └──auto_zoom──▶ [ZoomSegment] ─────┘
//! ```
//!
//! * [`cursor`]: recorded pointer samples and spring smoothing.
//! * [`zoom`]: turning clicks into zoom segments.
//! * [`camera`]: a spring-driven virtual camera that follows the action.
//! * [`scene`]: framing; [`dither`] draws the backgrounds of version-1 takes.

pub mod camera;
pub mod cursor;
pub mod cuts;
pub mod dither;
pub mod geometry;
mod sampled;
pub mod scene;
pub mod spring;
pub mod zoom;

pub use camera::{Camera, CameraPath};
pub use cursor::{
    ClickEvent, CursorSample, CursorTrack, MouseButton, Ripple, SmoothedCursor, Smoothing,
};
pub use cuts::{
    CutEdge, CutRange, MIN_CLIP_SEGMENT, MIN_CUT_DURATION, add_cut, kept_segments, normalize_cuts,
    remove_cut, resize_cut, segments_duration, snap_to_kept, source_time_at_output,
};
pub use geometry::{Rect, Vec2};
pub use scene::{Background, CursorStyle, Scene, Trim};
pub use spring::{Spring, SpringParams};
pub use zoom::{
    DEFAULT_NEW_ZOOM_DURATION, MAX_ZOOM_SCALE, MIN_ZOOM_DURATION, MIN_ZOOM_SCALE, ZoomConfig,
    ZoomEdge, ZoomFocus, ZoomOrigin, ZoomSegment, add_zoom, add_zoom_within, auto_zoom_segments,
    delete_zoom, free_gaps, max_zoom_scale, merge_auto_zooms, move_zoom, next_zoom_id,
    normalize_zooms, resize_zoom, set_zoom_focus, set_zoom_scale, zoom_room,
};
