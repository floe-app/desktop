//! The messages Floe shows without its own window: that the window could not open.
//!
//! The studio explains every other problem itself. When its window cannot open, as
//! without a working graphics driver or outside a desktop session, there is nothing
//! to draw in, so the system shows the message instead: a message box on Windows,
//! where a release build has no console; `zenity` or `kdialog` on Linux desktops that
//! have one; and `osascript` on macOS. The message also goes to standard error, for a
//! terminal or a system log.

const TITLE: &str = "Floe could not start";

/// What to do, for the platform's graphics stack.
const NEXT_STEP: &str = if cfg!(windows) {
    "Update the graphics driver, restart the computer and open Floe again."
} else if cfg!(target_os = "macos") {
    "Restart the Mac and open Floe again."
} else {
    "Floe draws its window with Vulkan or OpenGL. Install or update the graphics \
     driver (on most systems, Mesa) and open Floe again."
};

/// What happened, what is unchanged and what to do, then the error for a report.
fn message(error: &str) -> String {
    format!(
        "Floe could not open its window, so it has closed. No take was recorded or \
         changed.\n\n{NEXT_STEP}\n\nDetails: {error}"
    )
}

/// Outside a desktop session GPUI would start without a display and Floe would run
/// with no window at all.
#[cfg(all(unix, not(target_os = "macos")))]
const NO_DISPLAY: &str = "Floe needs a desktop session, and this one has no display: \
    neither DISPLAY nor WAYLAND_DISPLAY is set. No take was recorded or changed.\n\n\
    Open Floe from your desktop, not from a text console or a remote shell.";

/// Say that Floe could not open its window, and why, then end the process.
pub fn window_failed(error: impl std::fmt::Display) -> ! {
    // `{:#}` gives an error's whole chain of causes, as in "a: b: c".
    exit(&message(&format!("{error:#}")))
}

/// End the process before GPUI starts headless where there is no display to open a
/// window on.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn check_display() {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if !set("DISPLAY") && !set("WAYLAND_DISPLAY") {
        exit(NO_DISPLAY)
    }
}

fn exit(text: &str) -> ! {
    eprintln!("{TITLE}. {text}");
    show(text);
    std::process::exit(1)
}

#[cfg(windows)]
fn show(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call, and a
    // null owner window is allowed: the box stands on its own.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// The first dialog program that starts shows the message; with none installed, or
/// no display to show it on, standard error is all there is.
#[cfg(all(unix, not(target_os = "macos")))]
fn show(text: &str) {
    use std::process::{Command, Stdio};
    let dialogs: [(&str, &[&str]); 2] = [
        (
            "zenity",
            &["--error", "--no-markup", "--title", TITLE, "--text", text],
        ),
        ("kdialog", &["--title", TITLE, "--error", text]),
    ];
    for (program, args) in dialogs {
        let shown = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if shown.is_ok() {
            return;
        }
    }
}

#[cfg(target_os = "macos")]
fn show(text: &str) {
    let script = format!(
        "display alert {} message {} as critical",
        applescript(TITLE),
        applescript(text)
    );
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .status();
}

#[cfg(not(any(windows, unix)))]
fn show(_: &str) {}

/// `text` as an AppleScript string literal.
#[cfg(any(target_os = "macos", test))]
fn applescript(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::{NEXT_STEP, applescript, message};

    #[test]
    fn the_message_says_what_happened_what_is_unchanged_and_what_to_do() {
        let text = message("No GPU adapters found");
        assert!(text.starts_with("Floe could not open its window"));
        assert!(text.contains("No take was recorded or changed."));
        assert!(text.contains(NEXT_STEP));
        assert!(text.ends_with("Details: No GPU adapters found"));
    }

    #[test]
    fn applescript_strings_keep_quotes_and_backslashes() {
        assert_eq!(applescript(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    }
}
