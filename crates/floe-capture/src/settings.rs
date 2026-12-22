//! User preferences, saved as JSON in the platform config folder: one small screen
//! for recording (resolution, frame rate, quality, microphone and output folder) and
//! the options of the last export. Every field has a default, so files written by
//! older or newer versions still load.
use crate::export::ExportOptions;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Largest video size for recordings and exports. Sources are fitted inside the box
/// and never upscaled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolution {
    #[serde(rename = "720p")]
    P720,
    #[default]
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "1440p")]
    P1440,
    #[serde(rename = "native")]
    Native,
}
impl Resolution {
    pub const ALL: [Self; 4] = [Self::P720, Self::P1080, Self::P1440, Self::Native];
    /// Bounding box in pixels, or `None` to keep the source size.
    pub fn bounds(self) -> Option<(u32, u32)> {
        match self {
            Self::P720 => Some((1280, 720)),
            Self::P1080 => Some((1920, 1080)),
            Self::P1440 => Some((2560, 1440)),
            Self::Native => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "1440p",
            Self::Native => "Native",
        }
    }
}

/// Encoder quality. Higher keeps more detail and produces larger files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Standard,
    #[default]
    High,
    Maximum,
}
impl Quality {
    pub const ALL: [Self; 3] = [Self::Standard, Self::High, Self::Maximum];
    /// x264 constant rate factor for the live capture (preset ultrafast).
    pub fn capture_crf(self) -> u8 {
        match self {
            Self::Standard => 23,
            Self::High => 17,
            Self::Maximum => 12,
        }
    }
    /// x264 constant rate factor and preset for exported MP4 files.
    pub fn export_crf(self) -> (u8, &'static str) {
        match self {
            Self::Standard => (24, "veryfast"),
            Self::High => (18, "veryfast"),
            Self::Maximum => (14, "medium"),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::High => "High",
            Self::Maximum => "Maximum",
        }
    }
}

/// Capture frame rates offered in the UI. An export can also have any of them below
/// its take's rate.
pub const FRAME_RATES: [u32; 4] = [15, 24, 30, 60];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub monitor: Option<String>,
    pub force_gdi: bool,
    pub cpu_encoder: bool,
    pub resolution: Resolution,
    /// Frames per second, one of [`FRAME_RATES`].
    pub fps: u32,
    pub quality: Quality,
    /// Record the default microphone with the screen. Off by default.
    pub microphone: bool,
    /// Output folder for takes. `None` uses `Videos/Floe`.
    pub library: Option<PathBuf>,
    /// Format, size, frame rate and quality of the next export, as last chosen. Files
    /// from before exports had options carry over the recording's size and quality,
    /// which exports used then.
    pub export: ExportOptions,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            monitor: None,
            force_gdi: false,
            cpu_encoder: false,
            resolution: Resolution::P1080,
            fps: 30,
            quality: Quality::High,
            microphone: false,
            library: None,
            export: ExportOptions::default(),
        }
    }
}

impl Settings {
    /// `FLOE_CONFIG_DIR/settings.json`, or `<config dir>/floe/settings.json`.
    pub fn path() -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os("FLOE_CONFIG_DIR") {
            return Some(PathBuf::from(dir).join("settings.json"));
        }
        dirs::config_dir().map(|d| d.join("floe").join("settings.json"))
    }
    /// Missing or unreadable settings fall back to defaults; Floe must always start.
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| Self::load_from(&p).ok())
            .unwrap_or_default()
    }
    pub fn load_from(path: &Path) -> io::Result<Self> {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        let carry_over = value.get("export").is_none();
        let mut s: Self = serde_json::from_value(value)?;
        if carry_over {
            s.export = ExportOptions {
                size: s.resolution,
                quality: s.quality,
                ..ExportOptions::default()
            };
        }
        Ok(s.sanitized())
    }
    /// Replace values edited by hand that the encoder would reject.
    pub fn sanitized(mut self) -> Self {
        if !FRAME_RATES.contains(&self.fps) {
            self.fps = Self::default().fps;
        }
        if self
            .library
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            self.library = None;
        }
        self.export = self.export.sanitized();
        self
    }
    pub fn save(&self) -> io::Result<()> {
        let path = Self::path().ok_or_else(|| io::Error::other("No config directory"))?;
        self.save_to(&path)
    }
    /// Write a temporary file and rename it, so a crash never leaves half a file.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        crate::atomic::replace(path, &path.with_extension("json.partial"), |out| {
            serde_json::to_writer_pretty(&mut *out, self)?;
            out.write_all(b"\n")
        })
    }
    /// The take library: `FLOE_LIBRARY`, then the chosen folder, then `Videos/Floe`.
    pub fn library(&self) -> io::Result<PathBuf> {
        if let Some(p) = std::env::var_os("FLOE_LIBRARY") {
            return Ok(p.into());
        }
        if let Some(p) = &self.library {
            return Ok(p.clone());
        }
        crate::default_library()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn defaults_are_small_and_private() {
        let s = Settings::default();
        assert_eq!(s.resolution, Resolution::P1080);
        assert_eq!(s.fps, 30);
        assert_eq!(s.quality, Quality::High);
        assert!(!s.microphone, "the microphone is opt-in");
        assert_eq!(s.library, None);
        // An empty file and an empty object both mean "all defaults".
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap(), s);
    }

    #[test]
    fn partial_and_unknown_fields_keep_defaults() {
        let s: Settings = serde_json::from_str(r#"{"fps":60,"future_option":1}"#).unwrap();
        assert_eq!(s.fps, 60);
        assert_eq!(s.resolution, Resolution::P1080);
        assert_eq!(s.quality, Quality::High);
        assert!(!s.microphone);
    }

    #[test]
    fn loads_040_file_without_new_fields() {
        let dir = Scratch::new("settings-legacy-040");
        let p = dir.join("settings.json");
        fs::write(&p, r#"{"resolution":"1440p","fps":60,"quality":"maximum","microphone":true,"library":null}"#).unwrap();
        let s = Settings::load_from(&p).unwrap();
        assert_eq!(
            (s.resolution, s.fps, s.quality),
            (Resolution::P1440, 60, Quality::Maximum)
        );
        assert!(s.microphone && !s.cpu_encoder && !s.force_gdi && s.monitor.is_none());
    }
    #[test]
    fn a_file_without_export_options_exports_as_it_records() {
        let dir = Scratch::new("settings-export-carry-over");
        let p = dir.join("settings.json");
        fs::write(&p, r#"{"resolution":"720p","fps":60,"quality":"standard"}"#).unwrap();
        let s = Settings::load_from(&p).unwrap();
        assert_eq!(
            s.export,
            ExportOptions {
                size: Resolution::P720,
                quality: Quality::Standard,
                fps: None,
                ..ExportOptions::default()
            }
        );
        // Once saved, export options stand on their own.
        let s = Settings {
            resolution: Resolution::Native,
            ..s
        };
        s.save_to(&p).unwrap();
        assert_eq!(
            Settings::load_from(&p).unwrap().export.size,
            Resolution::P720
        );
        // An export object missing fields keeps their defaults, not the recording's.
        fs::write(&p, r#"{"resolution":"720p","export":{"fps":24}}"#).unwrap();
        let s = Settings::load_from(&p).unwrap();
        assert_eq!(
            s.export,
            ExportOptions {
                fps: Some(24),
                ..ExportOptions::default()
            }
        );
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = Scratch::new("settings-round-trip");
        let path = dir.join("nested").join("settings.json");
        let s = Settings {
            resolution: Resolution::Native,
            fps: 24,
            quality: Quality::Maximum,
            microphone: true,
            library: Some(dir.join("takes")),
            export: ExportOptions {
                size: Resolution::P720,
                quality: Quality::Standard,
                fps: Some(15),
                ..ExportOptions::default()
            },
            ..Settings::default()
        };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);
        assert!(!path.with_extension("json.partial").exists());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""resolution": "native""#), "{text}");
        assert!(text.contains(r#""quality": "maximum""#), "{text}");
        // Saving again replaces the file instead of appending to it.
        let smaller = Settings::default();
        smaller.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), smaller);
    }

    #[test]
    fn the_gif_rate_of_a_24_fps_take_survives_a_restart() {
        let dir = Scratch::new("settings-gif-24");
        let path = dir.join("settings.json");
        let s = Settings {
            export: ExportOptions {
                format: crate::ExportFormat::Gif,
                fps: Some(24),
                ..ExportOptions::default()
            },
            ..Settings::default()
        };
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);
    }

    #[test]
    fn hand_edited_values_are_sanitized() {
        let dir = Scratch::new("settings-sanitize");
        let path = dir.join("settings.json");
        fs::write(
            &path,
            r#"{"fps":7,"library":"","quality":"high","export":{"fps":5}}"#,
        )
        .unwrap();
        let fixed = Settings::load_from(&path).unwrap();
        assert_eq!((fixed.fps, fixed.library), (30, None));
        assert_eq!(fixed.export.fps, None);
    }

    #[test]
    fn broken_files_fail_to_load_without_panicking() {
        let dir = Scratch::new("settings-broken");
        let path = dir.join("settings.json");
        assert!(Settings::load_from(&path).is_err(), "missing file");
        fs::write(&path, "{not json").unwrap();
        assert!(Settings::load_from(&path).is_err());
        fs::write(&path, r#"{"resolution":"8k"}"#).unwrap();
        assert!(Settings::load_from(&path).is_err());
    }

    #[test]
    fn serialized_names_are_stable() {
        let names: Vec<_> = Resolution::ALL
            .iter()
            .map(|r| serde_json::to_string(r).unwrap())
            .collect();
        assert_eq!(
            names,
            [r#""720p""#, r#""1080p""#, r#""1440p""#, r#""native""#]
        );
        let names: Vec<_> = Quality::ALL
            .iter()
            .map(|q| serde_json::to_string(q).unwrap())
            .collect();
        assert_eq!(names, [r#""standard""#, r#""high""#, r#""maximum""#]);
    }

    #[test]
    fn quality_and_resolution_map_to_encoder_values() {
        assert_eq!(Resolution::P1080.bounds(), Some((1920, 1080)));
        assert_eq!(Resolution::Native.bounds(), None);
        let crf: Vec<_> = Quality::ALL.iter().map(|q| q.capture_crf()).collect();
        assert!(
            crf.windows(2).all(|w| w[0] > w[1]),
            "higher quality, lower CRF"
        );
        let crf: Vec<_> = Quality::ALL.iter().map(|q| q.export_crf().0).collect();
        assert!(crf.windows(2).all(|w| w[0] > w[1]));
    }
}
