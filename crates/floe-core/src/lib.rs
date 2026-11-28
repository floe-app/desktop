//! # floe-core
//!
//! Everything that makes a Floe recording look good, with no UI or platform
//! code in sight. The crate is deliberately pure so it can be unit tested,
//! reused by the exporter and driven from any front end.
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
//! * [`scene`]: backgrounds, framing and ready-made scene presets.

pub mod camera;
pub mod cursor;
pub mod geometry;
pub mod scene;
pub mod spring;
pub mod zoom;

pub use camera::{Camera, CameraPath};
pub use cursor::{ClickEvent, CursorSample, CursorTrack, MouseButton, SmoothedCursor, Smoothing};
pub use geometry::{Rect, Vec2};
pub use scene::{Background, CursorStyle, Scene, ScenePreset};
pub use spring::{Spring, SpringParams};
pub use zoom::{ZoomConfig, ZoomFocus, ZoomOrigin, ZoomSegment, auto_zoom_segments};

/// Re-exported so dependants do not need a direct `floe-dither` dependency
/// just to describe a scene background.
pub use floe_dither as dither;
