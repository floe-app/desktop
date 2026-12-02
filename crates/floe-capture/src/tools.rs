//! FFmpeg and FFprobe: where they are found and how they are started.
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
};

/// Release packages ship `ffmpeg` and `ffprobe` with Floe, so nobody has to install them.
/// Search order: `FLOE_FFMPEG_DIR`, the folder of the Floe executable (Windows zip/MSI,
/// macOS app bundle), `../lib/floe` next to it (Linux packages and AppImage), then `PATH`.
pub(crate) fn tool(name: &str) -> PathBuf {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("FLOE_FFMPEG_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        let packaged = exe_dir.join("..").join("lib").join("floe");
        dirs.extend([exe_dir, packaged]);
    }
    bundled(name, &dirs).unwrap_or_else(|| PathBuf::from(name))
}
fn bundled(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter()
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
}
/// Avoid a flashing console window for each child on Windows. No shell interprets arguments.
pub(crate) fn program(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(tool(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}
/// Reap even if a later pipe operation fails.
pub(crate) struct Process(pub(crate) Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn bundled_tools_win_in_search_order() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("floe-tools-{}-{n}", std::process::id()));
        let (first, second) = (root.join("first"), root.join("second"));
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let file = format!("ffprobe{}", std::env::consts::EXE_SUFFIX);
        fs::write(second.join(&file), b"").unwrap();
        let dirs = [first.clone(), second.clone()];
        assert_eq!(bundled("ffprobe", &dirs), Some(second.join(&file)));
        fs::write(first.join(&file), b"").unwrap();
        assert_eq!(bundled("ffprobe", &dirs), Some(first.join(&file)));
        assert_eq!(bundled("ffmpeg", &dirs), None);
        fs::remove_dir_all(&root).unwrap();
    }
}
