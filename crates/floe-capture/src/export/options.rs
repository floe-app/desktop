//! What an export makes: the options chosen for it, the plan they give for one take,
//! and the record each export leaves beside its file, so the same export is not made
//! twice.
use super::*;
use crate::settings::{FRAME_RATES, Quality, Resolution};
use serde::Serialize;

/// Frame rates offered for GIF exports. GIF stores delays in 10 ms centiseconds, so
/// 10, 15, 20 and 30 fps keep smooth pacing without oversized files.
pub const GIF_FRAME_RATES: [u32; 4] = [10, 15, 20, 30];

/// Highest frame rate exported to GIF.
const GIF_MAX_FPS: u32 = 30;
/// Default GIF frame rate when no explicit rate is chosen (`fps: None`).
const GIF_DEFAULT_FPS: u32 = 15;

/// The kind of file an export writes: MP4 (H.264 with AAC audio) or an animated GIF
/// encoded with an adaptive palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    #[default]
    Mp4,
    Gif,
}

impl ExportFormat {
    pub const ALL: [Self; 2] = [Self::Mp4, Self::Gif];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Gif => "GIF",
        }
    }

    /// The published file's name in its render folder.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Mp4 => "Floe.mp4",
            Self::Gif => "Floe.gif",
        }
    }

    /// Temporary file written before validation and atomic rename.
    pub(super) fn partial_file_name(self) -> &'static str {
        match self {
            Self::Mp4 => "render.partial.mp4",
            Self::Gif => "render.partial.gif",
        }
    }

    /// Whether this container carries a microphone audio stream.
    pub fn supports_audio(self) -> bool {
        matches!(self, Self::Mp4)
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
    /// Frames per second, capped at the take's own rate (and 30 fps for GIF).
    /// `None` keeps the take's rate for MP4, or 15 fps (capped at take rate) for GIF.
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

    /// The resolution button these options correspond to for a take of `source`
    /// pixels: presets that do not downscale `source` resolve to [`Resolution::Native`].
    pub fn effective_size(&self, source: (u32, u32)) -> Resolution {
        if export_resolutions(source).contains(&self.size) {
            self.size
        } else {
            Resolution::Native
        }
    }

    /// The frame rate these options give a take recorded at `take_fps`: the one
    /// chosen, never above the take's (and capped at 30 fps for GIF). A GIF rate chosen
    /// for a take of another rate becomes the nearest lower one this take offers.
    pub fn frame_rate(&self, take_fps: u32) -> u32 {
        let take_fps = take_fps.max(1);
        match self.format {
            ExportFormat::Mp4 => self.fps.map_or(take_fps, |f| f.clamp(1, take_fps)),
            ExportFormat::Gif => {
                let cap = take_fps.min(GIF_MAX_FPS);
                let nearest = |f: u32| {
                    export_frame_rates_for(ExportFormat::Gif, take_fps)
                        .into_iter()
                        .rfind(|&rate| rate <= f)
                        .unwrap_or(f.clamp(1, cap))
                };
                self.fps.map_or(GIF_DEFAULT_FPS.min(cap), nearest)
            }
        }
    }

    /// Replace a frame rate edited by hand that is not valid for the selected
    /// export format with `None`. Valid is whatever the export offers for a take of any
    /// rate Floe records at, so a choice made there is kept.
    pub(crate) fn sanitized(mut self) -> Self {
        let offered = |f| {
            FRAME_RATES
                .iter()
                .any(|&take| export_frame_rates_for(self.format, take).contains(&f))
        };
        if self.fps.is_some_and(|f| !offered(f)) {
            self.fps = None;
        }
        self
    }
}

/// The resolutions an export of a take of `source` pixels can meaningfully choose:
/// every standard preset that strictly downscales the recording, followed by
/// [`Resolution::Native`]. Sizes larger than the recording are omitted because
/// Floe never upscales.
pub fn export_resolutions(source: (u32, u32)) -> Vec<Resolution> {
    let native = render::output_size(source.0, source.1, None);
    let mut choices: Vec<Resolution> = Resolution::ALL
        .into_iter()
        .filter(|&r| {
            r.bounds().is_some() && render::output_size(source.0, source.1, r.bounds()) != native
        })
        .collect();
    choices.push(Resolution::Native);
    choices
}

/// The MP4 frame rates an export of a take recorded at `take_fps` can have: the
/// capture rates below it, then the take's own rate. Exports never add frames.
pub fn export_frame_rates(take_fps: u32) -> Vec<u32> {
    export_frame_rates_for(ExportFormat::Mp4, take_fps)
}

/// The frame rates an export in `format` of a take recorded at `take_fps` can have.
/// Never adds frames above `take_fps`, and caps GIF at 30 fps.
pub fn export_frame_rates_for(format: ExportFormat, take_fps: u32) -> Vec<u32> {
    let (presets, cap): (&[u32], u32) = match format {
        ExportFormat::Mp4 => (&FRAME_RATES, take_fps.max(1)),
        ExportFormat::Gif => (&GIF_FRAME_RATES, take_fps.clamp(1, GIF_MAX_FPS)),
    };
    let mut rates: Vec<u32> = presets.iter().copied().filter(|&f| f < cap).collect();
    rates.push(cap);
    rates
}

/// An export as it will be written for one take: the options resolved against its
/// source size and frame rate. Options that resolve to the same plan, such as 1440p
/// and Native for a 1080p take, make the same file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportPlan {
    pub format: ExportFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: Quality,
}

impl ExportPlan {
    /// Approximate output file size in bytes for a typical screen recording of
    /// `duration_s` seconds. Used as a UI preview so users can see the size tradeoff
    /// between formats, sizes, frame rates and quality levels before exporting.
    pub fn estimated_bytes(self, duration_s: f64, has_audio: bool) -> u64 {
        if !duration_s.is_finite() || duration_s <= 0.0 {
            return 0;
        }
        let pixels = (f64::from(self.width) * f64::from(self.height)) / (1920.0 * 1080.0);
        let fps_factor = f64::from(self.fps.max(1));
        let video_bytes_per_sec = match self.format {
            ExportFormat::Mp4 => {
                // Typical H.264 screen recording at 1080p30: ~1.1 / 2.2 / 4.2 Mbps.
                let base_kbps = match self.quality {
                    Quality::Standard => 1_100.0,
                    Quality::High => 2_200.0,
                    Quality::Maximum => 4_200.0,
                };
                let scaled_kbps = base_kbps * pixels.powf(0.85) * (fps_factor / 30.0).powf(0.55);
                let audio_kbps = if has_audio { 160.0 } else { 0.0 };
                (scaled_kbps + audio_kbps) * 1_000.0 / 8.0
            }
            ExportFormat::Gif => {
                // Palette-dithered GIF at 1080p15: ~5.5 / 9.0 / 13.5 Mbps.
                let base_kbps = match self.quality {
                    Quality::Standard => 5_500.0,
                    Quality::High => 9_000.0,
                    Quality::Maximum => 13_500.0,
                };
                let scaled_kbps = base_kbps * pixels.powf(0.9) * (fps_factor / 15.0).powf(0.75);
                scaled_kbps * 1_000.0 / 8.0
            }
        };
        (video_bytes_per_sec * duration_s).round().max(0.0) as u64
    }
}

/// The record beside an export's file: what it was made from and by which version of
/// Floe. A newer Floe may render the same look differently, so its exports never
/// stand in for an older one's, nor the other way round.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Record {
    version: u32,
    floe: String,
    plan: ExportPlan,
    scene: Scene,
}
impl Record {
    const FILE: &'static str = "export.json";
    const VERSION: u32 = 1;
    fn new(plan: ExportPlan, scene: &Scene) -> Self {
        Self {
            version: Self::VERSION,
            floe: env!("CARGO_PKG_VERSION").to_owned(),
            plan,
            scene: scene.clone(),
        }
    }
    fn read(job: &Path) -> io::Result<Self> {
        Ok(serde_json::from_slice(&fs::read(job.join(Self::FILE))?)?)
    }
}

/// Write the record of the export in `job` before its file is published, so every
/// published file has one. Written whole or not at all.
pub(super) fn write_record(job: &Path, plan: ExportPlan, scene: &Scene) -> io::Result<()> {
    let record = Record::new(plan, scene);
    crate::atomic::replace(
        &job.join(Record::FILE),
        &job.join("export.json.partial"),
        |out| {
            serde_json::to_writer_pretty(&mut *out, &record)?;
            out.write_all(b"\n")
        },
    )
}

/// The newest export of the take in `dir` that exporting it with `scene` and
/// `options` would make again: the same look, trim, format, size, frame rate and
/// quality, made by this version of Floe, with its file still in place. Exports from
/// before exports kept a record never match. Reads the take and probes its source,
/// so call it off the UI thread. Nothing is written.
pub fn existing_export(
    dir: &Path,
    scene: &Scene,
    options: &ExportOptions,
) -> io::Result<Option<PathBuf>> {
    let take = crate::take::read_head(dir)?;
    let src = probe(&dir.join("source.mkv"))?;
    let plan = options.plan((src.w, src.h), take.info.fps);
    Ok(newest_matching(&dir.join("renders"), plan, scene))
}

fn newest_matching(renders: &Path, plan: ExportPlan, scene: &Scene) -> Option<PathBuf> {
    let mut jobs: Vec<PathBuf> = fs::read_dir(renders)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    // Render folders are named by the time they were made, so the newest sorts last.
    jobs.sort();
    let wanted = Record::new(plan, scene);
    jobs.into_iter().rev().find_map(|job| {
        let file = job.join(plan.format.file_name());
        (Record::read(&job).ok()? == wanted && file.is_file()).then_some(file)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;
    use floe_core::Trim;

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
    fn export_resolutions_omit_presets_that_would_upscale_or_duplicate_native() {
        assert_eq!(export_resolutions((1280, 720)), [Resolution::Native]);
        assert_eq!(
            export_resolutions((1920, 1080)),
            [Resolution::P720, Resolution::Native]
        );
        assert_eq!(
            export_resolutions((2560, 1440)),
            [Resolution::P720, Resolution::P1080, Resolution::Native]
        );
        assert_eq!(
            export_resolutions((3840, 2160)),
            [
                Resolution::P720,
                Resolution::P1080,
                Resolution::P1440,
                Resolution::Native,
            ]
        );
        let p1440 = ExportOptions {
            size: Resolution::P1440,
            ..ExportOptions::default()
        };
        assert_eq!(p1440.effective_size((1920, 1080)), Resolution::Native);
        assert_eq!(p1440.effective_size((3840, 2160)), Resolution::P1440);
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
    fn frame_rates_stop_at_the_take_rate_and_cap_gif_at_30() {
        assert_eq!(export_frame_rates(60), [15, 24, 30, 60]);
        assert_eq!(export_frame_rates(30), [15, 24, 30]);
        assert_eq!(export_frame_rates(25), [15, 24, 25]);
        assert_eq!(export_frame_rates(10), [10]);
        assert_eq!(
            export_frame_rates_for(ExportFormat::Gif, 60),
            [10, 15, 20, 30]
        );
        assert_eq!(
            export_frame_rates_for(ExportFormat::Gif, 24),
            [10, 15, 20, 24]
        );
        let gif = ExportOptions {
            format: ExportFormat::Gif,
            fps: None,
            ..ExportOptions::default()
        };
        assert_eq!(gif.frame_rate(60), 15);
        assert_eq!(gif.frame_rate(10), 10);
    }

    #[test]
    fn every_offered_rate_is_kept_and_used() {
        for format in ExportFormat::ALL {
            for take in FRAME_RATES {
                for fps in export_frame_rates_for(format, take) {
                    let chosen = ExportOptions {
                        format,
                        fps: Some(fps),
                        ..ExportOptions::default()
                    };
                    assert_eq!(chosen.sanitized(), chosen, "{format:?} {fps} of {take}");
                    assert_eq!(chosen.plan((1920, 1080), take).fps, fps);
                }
            }
        }
        let chosen = |format, fps| ExportOptions {
            format,
            fps: Some(fps),
            ..ExportOptions::default()
        };
        // The rate of a 24 fps take is not one a 60 fps take offers.
        assert_eq!(chosen(ExportFormat::Gif, 24).frame_rate(60), 20);
        assert_eq!(chosen(ExportFormat::Gif, 60).sanitized().fps, None);
        assert_eq!(chosen(ExportFormat::Mp4, 20).sanitized().fps, None);
    }

    #[test]
    fn size_estimates_order_formats_sizes_and_qualities_sensibly() {
        let make = |format, size, quality| {
            ExportOptions {
                format,
                size,
                quality,
                fps: Some(15),
            }
            .plan((1920, 1080), 60)
            .estimated_bytes(10.0, false)
        };
        let std = make(ExportFormat::Mp4, Resolution::P1080, Quality::Standard);
        let high = make(ExportFormat::Mp4, Resolution::P1080, Quality::High);
        let max = make(ExportFormat::Mp4, Resolution::P1080, Quality::Maximum);
        let small = make(ExportFormat::Mp4, Resolution::P720, Quality::High);
        let gif = make(ExportFormat::Gif, Resolution::P1080, Quality::High);
        assert!(std < high && high < max);
        assert!(small < high);
        assert!(gif > high);
        assert_eq!(
            ExportOptions::default()
                .plan((1920, 1080), 30)
                .estimated_bytes(0.0, true),
            0
        );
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
        let gif_rate = ExportOptions {
            format: ExportFormat::Gif,
            fps: Some(10),
            ..ExportOptions::default()
        };
        assert_eq!(gif_rate.sanitized(), gif_rate);
    }

    /// A render folder as an export leaves it: the record and, unless `published` is
    /// false, the file.
    fn job(renders: &Path, name: &str, plan: ExportPlan, scene: &Scene, published: bool) {
        let job = renders.join(name);
        fs::create_dir_all(&job).unwrap();
        write_record(&job, plan, scene).unwrap();
        if published {
            fs::write(job.join(plan.format.file_name()), b"out").unwrap();
        }
    }

    #[test]
    fn the_newest_export_of_the_same_look_and_plan_is_found() {
        let dir = Scratch::new("export-record");
        let renders = dir.join("renders");
        let plan = ExportOptions::default().plan((1920, 1080), 30);
        let scene = Scene::default();
        assert_eq!(newest_matching(&renders, plan, &scene), None, "no renders");
        job(&renders, "Take-1000-000", plan, &scene, true);
        job(&renders, "Take-2000-000", plan, &scene, true);
        let found = newest_matching(&renders, plan, &scene).unwrap();
        assert_eq!(found, renders.join("Take-2000-000").join("Floe.mp4"));
        // A record whose file never landed or was removed stands for nothing.
        job(&renders, "Take-3000-000", plan, &scene, false);
        assert_eq!(newest_matching(&renders, plan, &scene), Some(found));
        assert!(!renders.join("Take-1000-000/export.json.partial").exists());
    }

    #[test]
    fn another_look_trim_or_plan_is_a_new_export() {
        let dir = Scratch::new("export-record-other");
        let renders = dir.join("renders");
        let plan = ExportOptions::default().plan((1920, 1080), 30);
        let scene = Scene::default();
        job(&renders, "Take-1000-000", plan, &scene, true);
        let trimmed = Scene {
            trim: Some(Trim { start: 1., end: 2. }),
            ..Scene::default()
        };
        assert_eq!(newest_matching(&renders, plan, &trimmed), None);
        let padded = Scene {
            padding: 0.05,
            ..Scene::default()
        };
        assert_eq!(newest_matching(&renders, plan, &padded), None);
        for other in [
            ExportPlan {
                format: ExportFormat::Gif,
                ..plan
            },
            ExportPlan { fps: 24, ..plan },
            ExportPlan {
                width: 1280,
                height: 720,
                ..plan
            },
            ExportPlan {
                quality: Quality::Maximum,
                ..plan
            },
        ] {
            assert_eq!(newest_matching(&renders, other, &scene), None, "{other:?}");
        }
    }

    #[test]
    fn exports_without_a_record_or_from_another_version_never_match() {
        let dir = Scratch::new("export-record-legacy");
        let renders = dir.join("renders");
        let plan = ExportOptions::default().plan((1920, 1080), 30);
        let scene = Scene::default();
        // An export from before records: logs and the file only.
        let old = renders.join("Take-1000-000");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("Floe.mp4"), b"mp4").unwrap();
        assert_eq!(newest_matching(&renders, plan, &scene), None);
        // Another version's record, and a record that does not parse.
        let mut record = Record::new(plan, &scene);
        record.floe = "0.0.1".to_owned();
        fs::write(
            old.join("export.json"),
            serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        assert_eq!(newest_matching(&renders, plan, &scene), None);
        fs::write(old.join("export.json"), b"{not json").unwrap();
        assert_eq!(newest_matching(&renders, plan, &scene), None);
    }

    #[test]
    fn sanitized_rejects_frame_rates_that_belong_to_another_format() {
        let mp4_with_gif_fps = ExportOptions {
            format: ExportFormat::Mp4,
            fps: Some(10),
            ..ExportOptions::default()
        }
        .sanitized();
        assert_eq!(mp4_with_gif_fps.fps, None);

        let mp4_with_gif_20 = ExportOptions {
            format: ExportFormat::Mp4,
            fps: Some(20),
            ..ExportOptions::default()
        }
        .sanitized();
        assert_eq!(mp4_with_gif_20.fps, None);

        let gif_with_mp4_fps = ExportOptions {
            format: ExportFormat::Gif,
            fps: Some(60),
            ..ExportOptions::default()
        }
        .sanitized();
        assert_eq!(gif_with_mp4_fps.fps, None);

        let gif_valid = ExportOptions {
            format: ExportFormat::Gif,
            fps: Some(20),
            ..ExportOptions::default()
        }
        .sanitized();
        assert_eq!(gif_valid.fps, Some(20));
    }
}
