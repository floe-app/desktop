//! What an export makes: the options chosen for it, and the plan they give for one
//! take.
use super::*;
use crate::settings::{FRAME_RATES, Quality, Resolution};
use serde::Serialize;

/// The kind of file an export writes. MP4 (H.264 with AAC audio) is the only one so
/// far; the choice is stored so other formats can join without changing the settings
/// file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Mp4,
}
impl ExportFormat {
    pub const ALL: [Self; 1] = [Self::Mp4];
    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
        }
    }
    /// The published file's name in its render folder.
    pub(super) fn file_name(self) -> &'static str {
        match self {
            Self::Mp4 => "Floe.mp4",
        }
    }
}

/// The options of an export, kept in the settings for the next one. They are wishes:
/// the plan for a take keeps them within what the take holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportOptions {
    pub format: ExportFormat,
    /// Largest output size. The take is fitted inside and never upscaled.
    pub size: Resolution,
    pub quality: Quality,
    /// Frames per second, capped at the take's own rate. `None` keeps the take's rate.
    pub fps: Option<u32>,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Mp4,
            size: Resolution::P1080,
            quality: Quality::High,
            fps: None,
        }
    }
}
impl ExportOptions {
    /// What these options make of a take whose source is `source` pixels and was
    /// recorded at `take_fps` frames per second.
    pub fn plan(&self, source: (u32, u32), take_fps: u32) -> ExportPlan {
        let (width, height) = render::output_size(source.0, source.1, self.size.bounds());
        ExportPlan {
            format: self.format,
            width,
            height,
            fps: self.frame_rate(take_fps),
            quality: self.quality,
        }
    }
    /// The frame rate these options give a take recorded at `take_fps`: the one
    /// chosen, never above the take's.
    pub fn frame_rate(&self, take_fps: u32) -> u32 {
        let take_fps = take_fps.max(1);
        self.fps.map_or(take_fps, |f| f.clamp(1, take_fps))
    }
    /// Replace a frame rate edited by hand that is not one of [`FRAME_RATES`] with
    /// the take's own.
    pub(crate) fn sanitized(mut self) -> Self {
        if self.fps.is_some_and(|f| !FRAME_RATES.contains(&f)) {
            self.fps = None;
        }
        self
    }
}

/// The frame rates an export of a take recorded at `take_fps` can have: the capture
/// rates below it, then the take's own rate. Exports never add frames.
pub fn export_frame_rates(take_fps: u32) -> Vec<u32> {
    let take_fps = take_fps.max(1);
    let mut rates: Vec<u32> = FRAME_RATES.into_iter().filter(|&f| f < take_fps).collect();
    rates.push(take_fps);
    rates
}

/// An export as it will be written for one take: the options resolved against its
/// source size and frame rate. Options that resolve to the same plan, such as 1440p
/// and Native for a 1080p take, make the same file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportPlan {
    pub format: ExportFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: Quality,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_never_upscales_or_adds_frames() {
        let options = ExportOptions {
            size: Resolution::P1440,
            fps: Some(60),
            ..ExportOptions::default()
        };
        let plan = options.plan((1920, 1080), 30);
        assert_eq!((plan.width, plan.height, plan.fps), (1920, 1080, 30));
        let plan = ExportOptions {
            size: Resolution::P720,
            fps: Some(24),
            ..options
        }
        .plan((2560, 1440), 60);
        assert_eq!((plan.width, plan.height, plan.fps), (1280, 720, 24));
        // No rate chosen keeps the take's.
        let plan = ExportOptions::default().plan((640, 360), 15);
        assert_eq!((plan.width, plan.height, plan.fps), (640, 360, 15));
    }

    #[test]
    fn options_that_resolve_alike_make_the_same_plan() {
        let wide = ExportOptions {
            size: Resolution::P1440,
            ..ExportOptions::default()
        };
        let native = ExportOptions {
            size: Resolution::Native,
            ..ExportOptions::default()
        };
        assert_eq!(wide.plan((1920, 1080), 30), native.plan((1920, 1080), 30));
    }

    #[test]
    fn frame_rates_stop_at_the_take_rate() {
        assert_eq!(export_frame_rates(60), [15, 24, 30, 60]);
        assert_eq!(export_frame_rates(30), [15, 24, 30]);
        assert_eq!(export_frame_rates(25), [15, 24, 25]);
        assert_eq!(export_frame_rates(10), [10]);
    }

    #[test]
    fn options_missing_from_an_older_file_keep_their_defaults() {
        let options: ExportOptions = serde_json::from_str(r#"{"quality":"maximum"}"#).unwrap();
        assert_eq!(
            options,
            ExportOptions {
                quality: Quality::Maximum,
                ..ExportOptions::default()
            }
        );
        let text = serde_json::to_string(&ExportOptions::default()).unwrap();
        assert_eq!(
            text,
            r#"{"format":"mp4","size":"1080p","quality":"high","fps":null}"#
        );
    }

    #[test]
    fn a_hand_edited_frame_rate_falls_back_to_the_take_rate() {
        let odd = ExportOptions {
            fps: Some(7),
            ..ExportOptions::default()
        };
        assert_eq!(odd.sanitized().fps, None);
        let fine = ExportOptions {
            fps: Some(24),
            ..ExportOptions::default()
        };
        assert_eq!(fine.sanitized(), fine);
    }
}
