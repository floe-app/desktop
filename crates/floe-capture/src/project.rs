//! A project is one movable directory. Its name is for people, not a key stored in
//! the take: opening a copy or an older, extensionless recording needs no migration.
use crate::{OpenedTake, err, open_take, take::reserve_dir};
use chrono::{Local, NaiveDateTime};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Dots in the time keep the same name valid on Windows.
const PROJECT_TIME: &str = "Floe %Y-%m-%d %H.%M.%S";
const TRASH: &str = "Floe Trash";
const NOT_PROJECT: &str = "Choose a Floe project folder containing take.json and source.mkv.";

/// When a take started, if its directory still has the name Floe gave it. New
/// names use local wall time; older `Take-<unix millis>-<n>` names are absolute.
pub fn take_started(dir: &Path) -> Option<SystemTime> {
    let name = dir.file_name()?.to_str()?;
    if let Some(legacy) = name.strip_prefix("Take-") {
        let millis = legacy.split('-').next()?.parse().ok()?;
        return UNIX_EPOCH.checked_add(Duration::from_millis(millis));
    }
    let stem = name.strip_suffix(".floe")?;
    let timestamp = stem.split_once(" (").map_or(stem, |(time, _)| time);
    let time = NaiveDateTime::parse_from_str(timestamp, PROJECT_TIME).ok()?;
    time.and_local_timezone(Local).earliest().map(Into::into)
}

/// Reserve the directory before starting FFmpeg. `take.json`, not the extension,
/// publishes the project once capture has finished.
pub(crate) fn fresh_project(root: &Path) -> io::Result<PathBuf> {
    let stamp = Local::now().format(PROJECT_TIME).to_string();
    reserve_project(root, &stamp)
}

fn reserve_project(root: &Path, stamp: &str) -> io::Result<PathBuf> {
    if root.join("take.json").try_exists()? || is_bundle(root) {
        return Err(err(
            "Choose a folder for new projects in Settings, not an individual project.",
        ));
    }
    reserve_dir(root, |n| match n {
        0 => format!("{stamp}.floe"),
        _ => format!("{stamp} ({}).floe", n + 1),
    })
}

fn is_bundle(dir: &Path) -> bool {
    dir.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("floe"))
}

/// Only names issued by the old recorder qualify for moving an unmarked folder.
/// An arbitrary folder with two matching files can be opened but not moved.
fn is_legacy(dir: &Path) -> bool {
    let Some((millis, n)) = dir
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("Take-"))
        .and_then(|s| s.split_once('-'))
    else {
        return false;
    };
    !millis.is_empty()
        && millis.bytes().all(|b| b.is_ascii_digit())
        && n.len() == 3
        && n.bytes().all(|b| b.is_ascii_digit())
}

/// A directory that the studio has opened successfully. Keep the path as picked,
/// including the original name of a legacy take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    dir: PathBuf,
    // A path can be reused while a confirmation dialog is on screen. Unlike
    // take.json, the captured source never changes during a scene edit.
    bytes: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    file_id: (u64, u64),
    #[cfg(windows)]
    created: Option<SystemTime>,
}

/// Check the two mandatory files without following links out of a project. The
/// source's modification time, unlike the folder's or the scene's, does not change
/// with an edit or export.
fn source_metadata(dir: &Path) -> io::Result<fs::Metadata> {
    if !fs::symlink_metadata(dir)?.is_dir()
        || !fs::symlink_metadata(dir.join("take.json"))?.is_file()
    {
        return Err(err(NOT_PROJECT));
    }
    let source = fs::symlink_metadata(dir.join("source.mkv"))?;
    if !source.is_file() {
        return Err(err("The recording must be a file inside the project."));
    }
    Ok(source)
}

impl Project {
    /// The folder that contains the source and the editable take document.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// Check a folder chosen in the studio and read its scene and pointer once.
    /// A `.floe` suffix alone is not evidence that this is a complete recording.
    pub fn open(dir: &Path) -> io::Result<(Self, OpenedTake)> {
        let source = source_metadata(dir).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => err(NOT_PROJECT),
            _ => e,
        })?;
        Ok((
            Self {
                dir: dir.to_owned(),
                bytes: source.len(),
                modified: source.modified().ok(),
                #[cfg(unix)]
                file_id: {
                    use std::os::unix::fs::MetadataExt;
                    (source.dev(), source.ino())
                },
                #[cfg(windows)]
                created: source.created().ok(),
            },
            open_take(dir)?,
        ))
    }

    /// The UI can check eligibility without touching the disk. Recheck the
    /// actual project on the worker immediately before moving it.
    pub fn can_trash(&self) -> bool {
        (is_bundle(&self.dir) || is_legacy(&self.dir))
            && self.modified.is_some()
            && !self
                .dir
                .components()
                .any(|part| part == std::path::Component::ParentDir)
            && !self
                .dir
                .ancestors()
                .skip(1)
                .any(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(TRASH)))
    }

    /// Move the whole project into a private slot beside the original. A rename
    /// either moves every file or none. Never fall back to copying or recursive
    /// deletion: a locked source on Windows must not leave half a project.
    pub fn move_to_trash(&self) -> io::Result<PathBuf> {
        if !self.can_trash() {
            return Err(err(
                "Only a named Floe project outside Floe Trash can be moved.",
            ));
        }
        let parent = self.dir.parent().ok_or_else(|| err(NOT_PROJECT))?;
        let name = self.dir.file_name().ok_or_else(|| err(NOT_PROJECT))?;
        let trash = parent.join(TRASH);
        match fs::create_dir(&trash) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !fs::symlink_metadata(&trash)?.is_dir() || trash.join("take.json").try_exists()? {
            return Err(err(
                "Floe Trash must be a separate folder beside the recording.",
            ));
        }
        // A new slot per move prevents same-name projects from replacing each
        // other and preserves the original filename for a manual restore.
        let stamp = Local::now().format("%Y-%m-%d %H.%M.%S").to_string();
        let slot = reserve_dir(&trash, |n| format!("{stamp}-{n:03}"))?;
        let destination = slot.join(name);
        let moved = Self::open(&self.dir).and_then(|(current, _)| {
            if current != *self {
                return Err(err("The recording on disk has changed. Reopen it first."));
            }
            fs::rename(&self.dir, &destination)
        });
        if let Err(e) = moved {
            // Only our own, still-empty reservation can be removed.
            let _ = fs::remove_dir(slot);
            return Err(e);
        }
        Ok(destination)
    }

    /// Open the latest finished recording in a library, without decoding media or
    /// reading every pointer track. A damaged project cannot hide an older one.
    pub fn newest(root: &Path) -> io::Result<Option<(Self, OpenedTake)>> {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut candidates = Vec::new();
        for entry in entries {
            let dir = entry?.path();
            if let Ok(source) = source_metadata(&dir) {
                candidates.push((source.modified().ok(), dir));
            }
        }
        candidates.sort_unstable();
        let mut latest_error = None;
        for (_, dir) in candidates.into_iter().rev() {
            match Self::open(&dir) {
                Ok(project) => return Ok(Some(project)),
                Err(e) => {
                    latest_error.get_or_insert(e);
                }
            }
        }
        latest_error.map_or(Ok(None), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    fn write_project(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("source.mkv"), b"source").unwrap();
        fs::write(
            dir.join("take.json"),
            include_bytes!("../tests/fixtures/alpha-pack-ice.json"),
        )
        .unwrap();
    }

    #[test]
    fn projects_in_the_same_second_reserve_distinct_names_but_renders_are_not_projects() {
        let root = Scratch::new("project-name");
        let stamp = "Floe 2026-12-25 21.24.00";
        let a = reserve_project(&root, stamp).unwrap();
        let b = reserve_project(&root, stamp).unwrap();
        assert_eq!(a, root.join("Floe 2026-12-25 21.24.00.floe"));
        assert_eq!(b, root.join("Floe 2026-12-25 21.24.00 (2).floe"));
        assert!(take_started(&a).is_some());
        assert_eq!(take_started(&a), take_started(&b));
        assert!(fresh_project(&a).is_err());
        assert!(
            crate::take::fresh_dir(&a.join("renders"))
                .unwrap()
                .extension()
                .is_none()
        );
        assert!(Project::newest(&root).unwrap().is_none());
    }

    #[test]
    fn an_old_take_and_its_renamed_bundle_open_without_migration() {
        let root = Scratch::new("project-move");
        let old = root.join("Take-1764500000000-002");
        write_project(&old);
        let (project, take) = Project::newest(&root).unwrap().unwrap();
        assert_eq!(project.path(), old);
        assert!(fresh_project(&old).is_err());
        let renamed = root.join("Demo v1.2.floe");
        fs::rename(&old, &renamed).unwrap();
        let (project, reopened) = Project::open(&renamed).unwrap();
        assert_eq!(project.path(), renamed);
        assert_eq!(reopened, take);
        assert_eq!(
            fs::read(renamed.join("take.json")).unwrap(),
            include_bytes!("../tests/fixtures/alpha-pack-ice.json")
        );
        assert_eq!(fs::read_dir(renamed).unwrap().count(), 2);
    }

    #[test]
    fn the_whole_project_can_be_restored_even_after_a_name_collision() {
        let root = Scratch::new("project-trash");
        let dir = root.join("Demo.floe");
        write_project(&dir);
        let render = Path::new("renders/Take-1000-000/Floe.mp4");
        fs::create_dir_all(dir.join(render).parent().unwrap()).unwrap();
        fs::write(dir.join(render), b"export").unwrap();
        let (project, original) = Project::open(&dir).unwrap();
        let first = project.move_to_trash().unwrap();
        assert!(!dir.exists());
        assert_eq!(first.file_name(), dir.file_name());
        assert_eq!(fs::read(first.join(render)).unwrap(), b"export");
        assert_eq!(fs::read(first.join("source.mkv")).unwrap(), b"source");
        assert!(Project::newest(&root).unwrap().is_none());
        assert!(!Project::open(&first).unwrap().0.can_trash());
        write_project(&dir);
        let second = Project::open(&dir).unwrap().0.move_to_trash().unwrap();
        assert_ne!(first, second);
        fs::rename(&first, &dir).unwrap();
        assert_eq!(Project::open(&dir).unwrap().1, original);
        assert!(dir.join(render).is_file());
        assert!(second.join("take.json").is_file());
    }

    #[test]
    fn deletion_rechecks_the_recording_and_never_moves_unmarked_folders() {
        let root = Scratch::new("project-replaced");
        let dir = root.join("Take-123-000");
        write_project(&dir);
        let (project, _) = Project::open(&dir).unwrap();
        let renamed = root.join("Family videos");
        fs::rename(&dir, &renamed).unwrap();
        assert!(Project::open(&renamed).unwrap().0.move_to_trash().is_err());
        write_project(&dir);
        fs::write(dir.join("source.mkv"), b"different recording").unwrap();
        assert!(project.move_to_trash().is_err());
        assert!(renamed.is_dir() && dir.is_dir());
        let current = Project::open(&dir).unwrap().0;
        assert!(
            current
                .move_to_trash()
                .unwrap()
                .join("source.mkv")
                .is_file()
        );
        assert!(renamed.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn deletion_never_follows_links_or_partially_removes_a_project() {
        use std::os::unix::fs::symlink;
        let root = Scratch::new("project-links");
        let dir = root.join("Demo.floe");
        let elsewhere = root.join("other");
        write_project(&dir);
        write_project(&elsewhere);
        let project = Project::open(&dir).unwrap().0;
        symlink(&dir, root.join("Alias.floe")).unwrap();
        assert!(Project::open(&root.join("Alias.floe")).is_err());
        symlink(&elsewhere, root.join(TRASH)).unwrap();
        assert!(project.move_to_trash().is_err());
        assert!(dir.join("source.mkv").is_file() && dir.join("take.json").is_file());
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 2);
        fs::remove_file(root.join(TRASH)).unwrap();
        for file in ["source.mkv", "take.json"] {
            fs::remove_file(dir.join(file)).unwrap();
            symlink(elsewhere.join(file), dir.join(file)).unwrap();
            assert!(Project::open(&dir).is_err());
            assert!(project.move_to_trash().is_err());
            assert!(dir.is_dir());
            fs::remove_file(dir.join(file)).unwrap();
            write_project(&dir);
        }
    }

    #[test]
    fn startup_uses_the_recording_not_the_folder_name_or_last_edit() {
        let root = Scratch::new("project-start");
        let old = root.join("Z.floe");
        let new = root.join("A.floe");
        write_project(&old);
        write_project(&new);
        fs::File::options()
            .write(true)
            .open(old.join("source.mkv"))
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
            .unwrap();
        crate::save_scene(&old, &floe_core::Scene::default()).unwrap();
        let incomplete = fresh_project(&root).unwrap();
        fs::write(incomplete.join("source.mkv"), b"running").unwrap();
        let broken = root.join("Zebra.floe");
        write_project(&broken);
        fs::write(broken.join("take.json"), b"invalid").unwrap();
        assert!(Project::open(&root).is_err());
        assert!(Project::open(&incomplete).is_err());
        assert!(Project::open(&broken).is_err());
        assert_eq!(Project::newest(&root).unwrap().unwrap().0.path(), new);
        fs::remove_file(new.join("source.mkv")).unwrap();
        assert!(Project::open(&new).is_err());
        assert_eq!(Project::newest(&root).unwrap().unwrap().0.path(), old);
    }
}
