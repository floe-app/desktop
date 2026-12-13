//! What recording, review and export need from the system, checked before first use,
//! so the studio can say what is missing and what to do instead of failing later
//! with an error from deep inside FFmpeg.
use crate::{
    capabilities::{finishes, listing, names},
    tools::program,
};
use std::{
    ffi::{OsStr, OsString},
    time::Duration,
};

/// Something the studio needs that this system lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A Wayland session. On Linux, Floe records only under X11 for now.
    Wayland,
    /// Windows Subsystem for Linux, whose desktop belongs to Windows.
    Wsl,
    /// A Linux session with no X11 display to record.
    NoDisplay,
    /// A system Floe does not record on.
    Platform,
    /// `ffmpeg` or `ffprobe` did not start. `custom_dir` is set when
    /// `FLOE_FFMPEG_DIR` chose where to look.
    MissingTool {
        name: &'static str,
        custom_dir: bool,
    },
    /// FFmpeg has no libx264, which recording and export encode with.
    NoEncoder { custom_dir: bool },
    /// FFmpeg has no input for this platform's screen.
    NoScreenInput {
        input: &'static str,
        custom_dir: bool,
    },
}

/// What a problem stops, from least to most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// Recording. Saved takes still play and export.
    Recording,
    /// Recording and export. Saved takes still play.
    Encoding,
    /// Everything that reads a take: the still, playback, export and recording.
    Everything,
}

impl Problem {
    pub fn reach(&self) -> Reach {
        match self {
            Self::MissingTool { .. } => Reach::Everything,
            Self::NoEncoder { .. } => Reach::Encoding,
            _ => Reach::Recording,
        }
    }

    /// A short line that names the problem, for a heading or beside Record.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Wayland => "Recording needs an X11 session",
            Self::Wsl => "Recording isn't available in WSL",
            Self::NoDisplay => "Recording needs an X11 display",
            Self::Platform => "Recording isn't available on this system",
            Self::MissingTool { .. } => "FFmpeg could not start",
            Self::NoEncoder { .. } => "FFmpeg has no H.264 encoder",
            Self::NoScreenInput { .. } => "FFmpeg can't capture the screen",
        }
    }

    /// What happened and what still works.
    pub fn detail(&self) -> String {
        match self {
            Self::Wayland => "This desktop session uses Wayland, and Floe can record only \
                under X11 for now. Saved takes still play and export."
                .into(),
            Self::Wsl => "Floe can't capture the Windows desktop from inside WSL. Saved \
                takes still play and export."
                .into(),
            Self::NoDisplay => "This session has no X11 display (DISPLAY is not set), so \
                there is no screen to record. Saved takes still play and export."
                .into(),
            Self::Platform => "Floe records on Windows, macOS and Linux with X11. Saved \
                takes still play and export."
                .into(),
            Self::MissingTool { name, .. } => format!(
                "Floe uses FFmpeg to record, show and export takes, and could not start \
                 {name}. Your takes are unchanged."
            ),
            Self::NoEncoder { .. } => "The FFmpeg that Floe found has no libx264, which \
                recording and export need. Saved takes still play and are unchanged."
                .into(),
            Self::NoScreenInput { input, .. } => format!(
                "The FFmpeg that Floe found has no {input} input, which recording needs. \
                 Saved takes still play and export."
            ),
        }
    }

    /// What to do about it.
    pub fn next_step(&self) -> &'static str {
        let custom = |dir: &bool| {
            if *dir {
                "Check that FLOE_FFMPEG_DIR names a folder with a complete FFmpeg build."
            } else {
                "Reinstall Floe to restore the FFmpeg it comes with, or install a complete \
                 FFmpeg build so that ffmpeg and ffprobe are on PATH."
            }
        };
        match self {
            Self::Wayland => {
                "To record, log out, choose an X11 or Xorg session on the login screen, \
                 and open Floe again."
            }
            Self::Wsl => "To record, install Floe for Windows and run it there.",
            Self::NoDisplay => "To record, open Floe from an X11 desktop session.",
            Self::Platform => "To record, use Floe on one of those systems.",
            Self::MissingTool { custom_dir, .. }
            | Self::NoEncoder { custom_dir }
            | Self::NoScreenInput { custom_dir, .. } => custom(custom_dir),
        }
    }

    /// The whole explanation in one paragraph, for an error message.
    pub fn message(&self) -> String {
        format!("{} {}", self.detail(), self.next_step())
    }
}

/// Why this session cannot record, judged from its environment alone. Cheap enough
/// to call on the UI thread.
pub fn session_problem() -> Option<Problem> {
    if cfg!(any(windows, target_os = "macos")) {
        None
    } else if cfg!(target_os = "linux") {
        linux_session(|name| std::env::var_os(name))
    } else {
        Some(Problem::Platform)
    }
}

/// A Linux session from its variables. WSL comes first: WSLg sets `WAYLAND_DISPLAY`
/// too, but logging in to an X11 session is no answer there. A Wayland session with
/// Xwayland also sets `DISPLAY`, yet x11grab sees only X11 windows in it, so any sign
/// of Wayland rules recording out.
fn linux_session(var: impl Fn(&str) -> Option<OsString>) -> Option<Problem> {
    if var("WSL_DISTRO_NAME").is_some() || var("WSL_INTEROP").is_some() {
        Some(Problem::Wsl)
    } else if var("WAYLAND_DISPLAY").is_some()
        || var("XDG_SESSION_TYPE").as_deref() == Some(OsStr::new("wayland"))
    {
        Some(Problem::Wayland)
    } else if var("DISPLAY").is_none_or(|d| d.is_empty()) {
        Some(Problem::NoDisplay)
    } else {
        None
    }
}

/// The FFmpeg input this platform records the screen with. Windows also has
/// Desktop Duplication, but falls back to GDI, which every build has.
const SCREEN_INPUT: Option<&str> = if cfg!(windows) {
    Some("gdigrab")
} else if cfg!(target_os = "macos") {
    Some("avfoundation")
} else if cfg!(target_os = "linux") {
    Some("x11grab")
} else {
    None
};

/// How long `-version` may take. A cold start on a busy machine, or a virus scan of
/// a fresh install on Windows, can take a few seconds.
const START: Duration = Duration::from_secs(10);

/// Start FFmpeg and FFprobe and ask FFmpeg for its encoders and inputs. This runs
/// several processes: call it off the UI thread. A listing that cannot be read is
/// not reported, so a problem found here is one FFmpeg itself has shown.
pub fn tool_problem() -> Option<Problem> {
    let custom_dir = std::env::var_os("FLOE_FFMPEG_DIR").is_some();
    for name in ["ffmpeg", "ffprobe"] {
        if !finishes(program(name).arg("-version"), START) {
            return Some(Problem::MissingTool { name, custom_dir });
        }
    }
    let encoders = listing(&["-hide_banner", "-encoders"]);
    if !encoders.is_empty() && !names(&encoders, false).iter().any(|e| e == "libx264") {
        return Some(Problem::NoEncoder { custom_dir });
    }
    // Where the session cannot record anyway, its own reason is the one to give.
    if session_problem().is_none()
        && let Some(input) = SCREEN_INPUT
    {
        let devices = listing(&["-hide_banner", "-devices"]);
        if !devices.is_empty() && !has_input(&devices, input) {
            return Some(Problem::NoScreenInput { input, custom_dir });
        }
    }
    None
}

/// Whether `ffmpeg -devices` lists `input` as an input device. Rows read
/// ` D  x11grab   X11 screen capture`, flags first; one row may list aliases joined
/// by commas, as in `video4linux2,v4l2`.
fn has_input(listing: &str, input: &str) -> bool {
    listing.lines().any(|line| {
        let mut cols = line.split_ascii_whitespace();
        let (Some(flags), Some(names)) = (cols.next(), cols.next()) else {
            return false;
        };
        // Rows pad their flags with spaces; the legend above them, ` D. = Demuxing
        // supported`, pads with dots.
        flags.contains('D')
            && flags.bytes().all(|b| b"DE".contains(&b))
            && names.split(',').any(|name| name == input)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(vars: &[(&str, &str)]) -> Option<Problem> {
        linux_session(|name| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        })
    }

    #[test]
    fn an_x11_session_records() {
        assert_eq!(session(&[("DISPLAY", ":0")]), None);
        assert_eq!(
            session(&[("DISPLAY", ":0"), ("XDG_SESSION_TYPE", "x11")]),
            None
        );
    }

    #[test]
    fn wayland_is_named_even_with_xwayland() {
        assert_eq!(
            session(&[("WAYLAND_DISPLAY", "wayland-0")]),
            Some(Problem::Wayland)
        );
        assert_eq!(
            session(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0")]),
            Some(Problem::Wayland)
        );
        assert_eq!(
            session(&[("DISPLAY", ":0"), ("XDG_SESSION_TYPE", "wayland")]),
            Some(Problem::Wayland)
        );
    }

    #[test]
    fn wsl_is_named_before_its_wayland() {
        assert_eq!(
            session(&[
                ("DISPLAY", ":0"),
                ("WAYLAND_DISPLAY", "wayland-0"),
                ("WSL_DISTRO_NAME", "Ubuntu"),
            ]),
            Some(Problem::Wsl)
        );
    }

    #[test]
    fn no_display_is_named() {
        assert_eq!(session(&[]), Some(Problem::NoDisplay));
        assert_eq!(session(&[("DISPLAY", "")]), Some(Problem::NoDisplay));
    }

    #[test]
    fn inputs_are_read_from_device_rows() {
        let list = include_str!("../tests/fixtures/devices-linux.txt");
        assert!(has_input(list, "x11grab"));
        assert!(has_input(list, "v4l2"), "an alias after a comma");
        assert!(!has_input(list, "opengl"), "an output only");
        assert!(!has_input(list, "gdigrab"));
        assert!(!has_input(" D  lavfi  x11grab mentioned here", "x11grab"));
    }

    #[test]
    fn what_each_problem_stops() {
        assert_eq!(Problem::Wayland.reach(), Reach::Recording);
        let input = Problem::NoScreenInput {
            input: "x11grab",
            custom_dir: false,
        };
        assert_eq!(input.reach(), Reach::Recording);
        assert_eq!(
            Problem::NoEncoder { custom_dir: false }.reach(),
            Reach::Encoding
        );
        let missing = Problem::MissingTool {
            name: "ffprobe",
            custom_dir: false,
        };
        assert_eq!(missing.reach(), Reach::Everything);
        assert!(Reach::Recording < Reach::Encoding && Reach::Encoding < Reach::Everything);
    }

    #[test]
    fn messages_say_what_happened_what_is_unchanged_and_what_to_do() {
        let missing = Problem::MissingTool {
            name: "ffprobe",
            custom_dir: true,
        };
        assert_eq!(
            missing.message(),
            "Floe uses FFmpeg to record, show and export takes, and could not start \
             ffprobe. Your takes are unchanged. Check that FLOE_FFMPEG_DIR names a folder \
             with a complete FFmpeg build."
        );
        for problem in [
            Problem::Wayland,
            Problem::Wsl,
            Problem::NoDisplay,
            Problem::Platform,
            missing,
            Problem::NoEncoder { custom_dir: false },
            Problem::NoScreenInput {
                input: "x11grab",
                custom_dir: false,
            },
        ] {
            let title = problem.title();
            assert!(!title.ends_with('.'), "{title}");
            assert!(problem.detail().ends_with('.') && problem.next_step().ends_with('.'));
            assert!(
                problem.detail().contains("still play") || problem.detail().contains("unchanged"),
                "{title}: says what still works"
            );
        }
    }

    /// The FFmpeg the tests run against is the one Floe uses, and complete.
    #[test]
    fn the_test_ffmpeg_has_everything() {
        assert!(
            !matches!(
                tool_problem(),
                Some(Problem::MissingTool { .. } | Problem::NoEncoder { .. })
            ),
            "{:?}",
            tool_problem()
        );
    }
}
