//! The on-disk take library: where takes live, how a take directory is named and the
//! `take.json` document next to each recording.
use crate::err;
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
    /// Read and check the `take.json` in `dir`.
    pub(crate) fn read(dir: &Path) -> Result<Self, ReadError> {
        read(dir, |take: &Self| take.version)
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
/// `FLOE_LIBRARY`, otherwise `Videos/Floe`. [`Settings::library`] adds the chosen folder.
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
}
