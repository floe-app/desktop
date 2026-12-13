//! What an export makes: the options chosen for it, the plan they give for one take,
//! and the record each export leaves beside its file, so the same export is not made
//! twice.
use super::*;
use crate::settings::{FRAME_RATES, Quality, Resolution};
use serde::Serialize;

/// The kind of file an export writes. MP4 (H.264 with AAC audio) is the only one so
/// far; the choice is stored so other formats can join without changing the settings
/// file or the record.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportPlan {
    pub format: ExportFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: Quality,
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

    /// A render folder as an export leaves it: the record and, unless `published` is
    /// false, the file.
    fn job(renders: &Path, name: &str, plan: ExportPlan, scene: &Scene, published: bool) {
        let job = renders.join(name);
        fs::create_dir_all(&job).unwrap();
        write_record(&job, plan, scene).unwrap();
        if published {
            fs::write(job.join("Floe.mp4"), b"mp4").unwrap();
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
}
