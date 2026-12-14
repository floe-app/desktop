//! The on-disk take library: where takes live, how a take directory is named and the
//! `take.json` document next to each recording.
use crate::{atomic, err};
use floe_core::{CursorTrack, Scene};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{self, BufReader},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Non-destructive metadata. The source file is always next to this document.
#[derive(Serialize, Deserialize)]
pub struct Take {
    pub version: u32,
    pub scene: Scene,
    pub pointer: CursorTrack,
    pub duration: f64,
    /// Recorded frames per second. Takes from 0.3 and earlier were always 30.
    #[serde(default = "Take::legacy_fps")]
    pub fps: u32,
}
impl Take {
    fn legacy_fps() -> u32 {
        30
    }
    /// The recorded rate, guarding against hand-edited metadata.
    pub fn frame_rate(&self) -> u32 {
        checked_rate(self.fps)
    }
    /// Read and check the `take.json` in `dir`. The pointer track comes back in time
    /// order, which playback, preview and export look it up by, even if the file was
    /// edited by hand. The file itself is not touched.
    pub(crate) fn read(dir: &Path) -> Result<Self, ReadError> {
        let mut take: Self = read(dir, |take: &Self| take.version)?;
        take.pointer.sort_by_time();
        Ok(take)
    }
}
/// Why `take.json` could not be read. Callers word these differently, so they stay apart;
/// [`io::Error::from`] gives the plain error.
pub(crate) enum ReadError {
    Open(io::Error),
    Parse(serde_json::Error),
    Unsupported,
}
impl From<ReadError> for io::Error {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::Open(e) => e,
            ReadError::Parse(e) => e.into(),
            ReadError::Unsupported => err("Unsupported take format"),
        }
    }
}
/// Parse the `take.json` in `dir` as `T`, then accept only version 1.
fn read<T: DeserializeOwned>(dir: &Path, version: impl Fn(&T) -> u32) -> Result<T, ReadError> {
    let file = fs::File::open(dir.join("take.json")).map_err(ReadError::Open)?;
    let document: T = serde_json::from_reader(BufReader::new(file)).map_err(ReadError::Parse)?;
    if version(&document) != 1 {
        return Err(ReadError::Unsupported);
    }
    Ok(document)
}
fn checked_rate(fps: u32) -> u32 {
    if (1..=240).contains(&fps) {
        fps
    } else {
        Take::legacy_fps()
    }
}
/// What the studio needs to open a take: its look, length and rate.
#[derive(Clone, Debug, PartialEq)]
pub struct TakeHead {
    pub scene: Scene,
    pub info: TakeInfo,
}
/// Read the head of the take in `dir`. The pointer track is parsed past, not kept.
pub fn read_head(dir: &Path) -> io::Result<TakeHead> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
        scene: Scene,
        duration: f64,
        #[serde(default = "Take::legacy_fps")]
        fps: u32,
    }
    let head = read(dir, |head: &Head| head.version)?;
    Ok(TakeHead {
        scene: head.scene,
        info: TakeInfo {
            duration: head.duration,
            fps: checked_rate(head.fps),
        },
    })
}
/// A take as the studio opens it: the head, and the pointer track the zoom lane is
/// planned from, read in one pass.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenedTake {
    pub head: TakeHead,
    pub pointer: CursorTrack,
}
/// Read the take in `dir` for the studio. Call it off the UI thread: the pointer track
/// of a long take is large.
pub fn open_take(dir: &Path) -> io::Result<OpenedTake> {
    let take = Take::read(dir)?;
    let info = TakeInfo {
        duration: take.duration,
        fps: take.frame_rate(),
    };
    Ok(OpenedTake {
        head: TakeHead {
            scene: take.scene,
            info,
        },
        pointer: take.pointer,
    })
}
/// Write `scene` into the take in `dir`. Every other field of `take.json`, including
/// ones this build does not know, is written back as it was.
///
/// Only a take this build can open is written. The studio shows the default look for
/// a take it could not read, such as one whose look comes from a newer Floe, and
/// saving over it would lose the look the take really has.
pub fn save_scene(dir: &Path, scene: &Scene) -> io::Result<()> {
    let version = |d: &serde_json::Value| {
        d.get("version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0)
    };
    let mut document: serde_json::Value = read(dir, version)?;
    Take::deserialize(&document)?;
    let Some(fields) = document.as_object_mut() else {
        return Err(err("Unsupported take format"));
    };
    fields.insert("scene".into(), serde_json::to_value(scene)?);
    atomic::replace(
        &dir.join("take.json"),
        &dir.join("take.scene.json"),
        |out| Ok(serde_json::to_writer(out, &document)?),
    )
}
/// Length and recorded rate of a take, for listing it. Only `take.json` is read; the
/// scene and pointer track are skipped and nothing is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeInfo {
    pub duration: f64,
    pub fps: u32,
}
pub fn take_info(dir: &Path) -> io::Result<TakeInfo> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
        duration: f64,
        #[serde(default = "Take::legacy_fps")]
        fps: u32,
    }
    let head = read(dir, |head: &Head| head.version)?;
    Ok(TakeInfo {
        duration: head.duration,
        fps: checked_rate(head.fps),
    })
}
/// When a take started, from the `Take-<unix millis>-<n>` name its directory gets on
/// creation. `None` for directories named any other way.
pub fn take_started(dir: &Path) -> Option<SystemTime> {
    let name = dir.file_name()?.to_str()?;
    let millis = name
        .strip_prefix("Take-")?
        .split('-')
        .next()?
        .parse()
        .ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}
/// `FLOE_LIBRARY`, otherwise `Videos/Floe`. [`crate::Settings::library`] adds the chosen folder.
pub fn default_library() -> io::Result<PathBuf> {
    if let Some(p) = std::env::var_os("FLOE_LIBRARY") {
        return Ok(p.into());
    }
    dirs::video_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Videos")))
        .map(|p| p.join("Floe"))
        .ok_or_else(|| {
            io::Error::other("No videos directory. Set FLOE_LIBRARY to a writable directory.")
        })
}
pub(crate) fn fresh_dir(root: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for n in 0..1000 {
        let p = root.join(format!("Take-{millis}-{n:03}"));
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Could not reserve a new take"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;
    use floe_core::{Background, dither::Rgba8};

    #[test]
    fn take_start_comes_from_the_directory_name() {
        let library = Scratch::new("take-started");
        let started = take_started(&fresh_dir(&library).unwrap()).unwrap();
        let age = SystemTime::now().duration_since(started).unwrap();
        assert!(age < Duration::from_secs(60));
        assert_eq!(
            take_started(Path::new("library/Take-1764500000000-002")),
            UNIX_EPOCH.checked_add(Duration::from_millis(1_764_500_000_000))
        );
        for other in ["library/renders", "library/Take-", "library/Take-soon-000"] {
            assert_eq!(take_started(Path::new(other)), None);
        }
    }

    #[test]
    fn take_info_reads_length_and_rate_without_the_pointer_track() {
        let root = Scratch::new("take-info");
        let write = |json: &str| fs::write(root.join("take.json"), json).unwrap();
        write(r#"{"version":1,"scene":{},"pointer":{"samples":[]},"duration":42.5,"fps":60}"#);
        assert_eq!(
            take_info(&root).unwrap(),
            TakeInfo {
                duration: 42.5,
                fps: 60
            }
        );
        write(r#"{"version":1,"duration":3.0}"#);
        assert_eq!(take_info(&root).unwrap().fps, 30);
        write(r#"{"version":1,"duration":3.0,"fps":0}"#);
        assert_eq!(take_info(&root).unwrap().fps, 30);
        write(r#"{"version":2,"duration":3.0}"#);
        assert!(take_info(&root).is_err());
    }

    #[test]
    fn read_errors_keep_their_cause() {
        let root = Scratch::new("take-read");
        let plain = |dir: &Path| io::Error::from(Take::read(dir).err().unwrap());
        assert!(matches!(Take::read(&root), Err(ReadError::Open(_))));
        assert_eq!(plain(&root).kind(), io::ErrorKind::NotFound);
        fs::write(root.join("take.json"), "{not json").unwrap();
        assert!(matches!(Take::read(&root), Err(ReadError::Parse(_))));
        assert_eq!(plain(&root).kind(), io::ErrorKind::InvalidData);
        let write = |version| {
            let take = Take {
                version,
                scene: Scene::default(),
                pointer: CursorTrack::new(),
                duration: 1.0,
                fps: 0,
            };
            fs::write(root.join("take.json"), serde_json::to_vec(&take).unwrap()).unwrap();
        };
        write(2);
        assert_eq!(plain(&root).to_string(), "Unsupported take format");
        assert_eq!(
            take_info(&root).unwrap_err().to_string(),
            "Unsupported take format"
        );
        write(1);
        assert_eq!(Take::read(&root).ok().unwrap().frame_rate(), 30);
    }

    fn sample_take() -> Take {
        Take {
            version: 1,
            scene: Scene::default(),
            pointer: CursorTrack::new(),
            duration: 12.25,
            fps: 60,
        }
    }

    #[test]
    fn an_opened_take_has_the_head_and_the_pointer_track() {
        let root = Scratch::new("take-open");
        let mut take = sample_take();
        let at = floe_core::Vec2::new(0.25, 0.75);
        take.pointer
            .push_click(1.5, at, floe_core::MouseButton::Left);
        fs::write(root.join("take.json"), serde_json::to_vec(&take).unwrap()).unwrap();
        let opened = open_take(&root).unwrap();
        assert_eq!(opened.head, read_head(&root).unwrap());
        assert_eq!(opened.pointer, take.pointer);
        assert_eq!(opened.head.info.fps, 60);
    }

    #[test]
    fn a_saved_scene_reads_back_and_the_rest_of_the_take_is_kept() {
        let root = Scratch::new("take-scene");
        fs::write(
            root.join("take.json"),
            serde_json::to_vec(&sample_take()).unwrap(),
        )
        .unwrap();
        let scene = Scene {
            padding: 0.09,
            corner_radius: 0.022,
            shadow: 0.7,
            background: Background::Gradient {
                from: Rgba8::rgb(0x4fd1c5),
                to: Rgba8::rgb(0x3b5bdb),
                angle: 45.0,
            },
            ..Scene::default()
        };
        save_scene(&root, &scene).unwrap();
        let info = TakeInfo {
            duration: 12.25,
            fps: 60,
        };
        assert_eq!(read_head(&root).unwrap(), TakeHead { scene, info });
        assert_eq!(take_info(&root).unwrap(), info);
        assert!(!root.join("take.scene.json").exists());
    }

    #[test]
    fn fields_this_build_does_not_know_survive_a_scene_save() {
        let root = Scratch::new("take-scene-unknown");
        let mut document = serde_json::to_value(sample_take()).unwrap();
        document["future"] = serde_json::json!({ "kept": true });
        fs::write(
            root.join("take.json"),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        save_scene(&root, &Scene::default()).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("take.json")).unwrap()).unwrap();
        assert_eq!(after["future"], serde_json::json!({ "kept": true }));
    }

    #[test]
    fn a_scene_is_not_written_into_a_take_this_build_cannot_read() {
        let root = Scratch::new("take-scene-unsupported");
        let mut take = sample_take();
        take.version = 2;
        let bytes = serde_json::to_vec(&take).unwrap();
        fs::write(root.join("take.json"), &bytes).unwrap();
        let e = save_scene(&root, &Scene::default()).unwrap_err();
        assert_eq!(e.to_string(), "Unsupported take format");
        assert_eq!(fs::read(root.join("take.json")).unwrap(), bytes);
        assert!(read_head(&root).is_err());
    }

    #[test]
    fn a_take_this_build_cannot_open_keeps_its_look() {
        let root = Scratch::new("take-scene-unreadable");
        let take = serde_json::to_value(sample_take()).unwrap();
        // A background from a newer build, and a pointer track that is not one.
        let mut newer = take.clone();
        newer["scene"]["background"] = serde_json::json!({ "type": "video" });
        let mut damaged = take;
        damaged["pointer"] = serde_json::json!(5);
        for document in [newer, damaged] {
            let bytes = serde_json::to_vec(&document).unwrap();
            fs::write(root.join("take.json"), &bytes).unwrap();
            assert!(open_take(&root).is_err());
            assert!(save_scene(&root, &Scene::default()).is_err());
            assert_eq!(fs::read(root.join("take.json")).unwrap(), bytes);
        }
    }
}
