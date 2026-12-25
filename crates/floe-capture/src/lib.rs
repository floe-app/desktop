//! Explicit, local-only full-desktop capture. Each take has an exclusive directory.
mod atomic;
mod capabilities;
mod capture_command;
mod capture_progress;
mod export;
mod monitor;
mod pointer;
mod project;
mod recording;
mod requirements;
#[cfg(test)]
mod scratch;
pub mod settings;
mod take;
mod tools;
#[cfg(any(windows, test))]
mod windows_pointer;
#[cfg(windows)]
mod windows_timing;

pub use export::{
    ExportFormat, ExportOptions, ExportPlan, ExportProgress, GIF_FRAME_RATES, Next, Playback,
    PreviewFrame, SourceInfo, existing_export, export, export_as, export_as_with_publish,
    export_frame_rates, export_frame_rates_for, export_resolutions, export_with, preview,
    source_info, source_size, thumbnail, zoom_segments,
};
pub use monitor::{Monitor, monitors};
pub use project::{Project, take_started};
pub use recording::{CaptureRate, Recording, State};
pub use requirements::{Problem, Reach, session_problem, tool_problem};
pub use settings::{FRAME_RATES, Quality, Resolution, Settings};
pub use take::{
    OpenedTake, Take, TakeHead, TakeInfo, default_library, open_take, read_head, save_scene,
    take_info,
};

use std::io;

fn err(text: impl ToString) -> io::Error {
    io::Error::other(text.to_string())
}
