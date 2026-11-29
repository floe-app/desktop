//! User preferences for capture and export, saved as JSON in the platform config folder.
//! Every field has a default, so files written by older or newer versions still load.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Largest output size. Sources are never upscaled, only fitted inside the box.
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
    pub fn key(self) -> &'static str {
        match self {
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "1440p",
            Self::Native => "native",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == key)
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
    pub fn key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::High => "high",
            Self::Maximum => "maximum",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.key() == key)
    }
}

pub const FRAME_RATES: [u32; 4] = [15, 24, 30, 60];
pub const COUNTDOWNS: [u32; 3] = [0, 3, 5];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureSettings {
    pub fps: u32,
    pub resolution: Resolution,
    pub quality: Quality,
    /// Show the mouse pointer in recordings.
    pub cursor: bool,
}
impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            fps: 30,
            resolution: Resolution::P1080,
            quality: Quality::High,
            cursor: true,
        }
    }
}
impl CaptureSettings {
    /// Clamp values edited by hand to something the encoder accepts.
    pub fn sanitized(mut self) -> Self {
        if !FRAME_RATES.contains(&self.fps) {
            self.fps = 30
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    /// `Native` keeps the recorded size.
    pub resolution: Resolution,
    pub quality: Quality,
    /// Zoom towards clicks (needs a recorded pointer track, currently Windows only).
    pub zoom: bool,
    /// Smooth the pointer path (needs a recorded pointer track).
    pub smooth_cursor: bool,
}
impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            resolution: Resolution::P1080,
            quality: Quality::High,
            zoom: true,
            smooth_cursor: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub capture: CaptureSettings,
    pub export: ExportSettings,
    /// Seconds to count down before capture starts (0 = start at once).
    pub countdown: u32,
    /// Minimize the Floe window while recording so it is not in the video.
    pub minimize_while_recording: bool,
    /// Where takes are saved. `None` uses `Videos/Floe`.
    pub library: Option<PathBuf>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            capture: CaptureSettings::default(),
            export: ExportSettings::default(),
            countdown: 3,
            minimize_while_recording: false,
            library: None,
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
        let mut s: Self = serde_json::from_slice(&fs::read(path)?)?;
        s.capture = s.capture.sanitized();
        if !COUNTDOWNS.contains(&s.countdown) {
            s.countdown = 3
        }
        Ok(s)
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
        let temp = path.with_extension("json.partial");
        {
            let mut f = fs::File::create(&temp)?;
            serde_json::to_writer_pretty(&mut f, self)?;
            f.write_all(b"\n")?;
            f.sync_all()?;
        }
        fs::rename(temp, path)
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

    #[test]
    fn partial_and_unknown_fields_keep_defaults() {
        let s: Settings =
            serde_json::from_str(r#"{"capture":{"fps":60},"future_option":1}"#).unwrap();
        assert_eq!(s.capture.fps, 60);
        assert_eq!(s.capture.resolution, Resolution::P1080);
        assert_eq!(s.export, ExportSettings::default());
        assert_eq!(s.countdown, 3);
    }

    #[test]
    fn round_trips_through_disk_and_sanitizes() {
        let dir = std::env::temp_dir().join(format!("floe-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut s = Settings::default();
        s.capture.fps = 24;
        s.capture.resolution = Resolution::Native;
        s.export.quality = Quality::Maximum;
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);
        fs::write(&path, r#"{"capture":{"fps":7},"countdown":9}"#).unwrap();
        let fixed = Settings::load_from(&path).unwrap();
        assert_eq!((fixed.capture.fps, fixed.countdown), (30, 3));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keys_round_trip() {
        for r in Resolution::ALL {
            assert_eq!(Resolution::from_key(r.key()), Some(r));
        }
        for q in Quality::ALL {
            assert_eq!(Quality::from_key(q.key()), Some(q));
        }
        assert_eq!(
            serde_json::to_string(&Resolution::P1080).unwrap(),
            "\"1080p\""
        );
    }
}
