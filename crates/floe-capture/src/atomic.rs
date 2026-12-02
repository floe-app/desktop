//! Replacing a file so that a crash or power loss leaves the old or the new contents,
//! never half a file.
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

/// Write `temp` with `write`, flush it to disk, then rename it to `path`.
///
/// `temp` must be in the same directory as `path`, so the rename replaces the file in one
/// step. If anything fails, `path` is left as it was and `temp` may remain.
pub(crate) fn replace(
    path: &Path,
    temp: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    let mut out = BufWriter::new(File::create(temp)?);
    write(&mut out)?;
    out.flush()?;
    out.get_ref().sync_all()?;
    drop(out);
    fs::rename(temp, path)?;
    sync_parent(path);
    Ok(())
}

/// Best effort: make the rename itself durable. Windows has no portable equivalent.
#[cfg(unix)]
fn sync_parent(path: &Path) {
    if let Some(dir) = path.parent()
        && let Ok(dir) = File::open(dir)
    {
        let _ = dir.sync_all();
    }
}
#[cfg(not(unix))]
fn sync_parent(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn replaces_the_file_and_removes_the_temporary_one() {
        let dir = Scratch::new("atomic-replace");
        let (path, temp) = (dir.join("data.json"), dir.join("data.partial.json"));
        replace(&path, &temp, |out| out.write_all(b"first, longer contents")).unwrap();
        replace(&path, &temp, |out| out.write_all(b"second")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert!(!temp.exists());
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let dir = Scratch::new("atomic-failure");
        let (path, temp) = (dir.join("data.json"), dir.join("data.partial.json"));
        fs::write(&path, b"old").unwrap();
        let failed = replace(&path, &temp, |out| {
            out.write_all(b"new")?;
            Err(io::Error::other("serializer failed"))
        });
        assert_eq!(failed.unwrap_err().to_string(), "serializer failed");
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
}
