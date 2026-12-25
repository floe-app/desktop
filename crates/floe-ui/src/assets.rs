//! The app's asset source: the Lucide icons the studio draws, then GPUI Kit's default
//! component icons. Only the icons listed here are embedded, not the whole catalog.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// The existing app mark is only used on the start screen, never in a frame.
pub(super) const MARK: &str = "floe-mark.png";

gpui::assets::icon_assets!(
    StudioIcons,
    [
        Film,
        FolderOpen,
        Image,
        MousePointer2,
        MoveHorizontal,
        Palette,
        Pause,
        Play,
        Plus,
        Redo2,
        RotateCcw,
        Scissors,
        Settings,
        SkipBack,
        SkipForward,
        Trash,
        Undo2,
        Upload,
        X,
        ZoomIn
    ]
);

/// Pass to `with_assets` when the application starts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == MARK {
            return Ok(Some(Cow::Borrowed(include_bytes!(
                "../assets/floe-mark.png"
            ))));
        }
        match StudioIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = StudioIcons.list(path)?;
        paths.extend(gpui::assets::Assets.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
