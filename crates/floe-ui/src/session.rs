//! Workers own capture and encoding. A state poll is not a request to paint.
use super::*;
use floe_capture::{CaptureRate, ExportProgress};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

/// How often the studio repaints while exporting, to show progress.
const EXPORT_TICK: Duration = Duration::from_millis(250);

/// A running export as the studio sees it: the exporting thread stores its progress
/// here, and the studio reads it when it repaints.
pub(super) struct ExportWatch {
    frames: Arc<AtomicU64>,
    expected: Arc<AtomicU64>,
    started: Instant,
}
impl ExportWatch {
    pub(super) fn progress(&self) -> ExportProgress {
        ExportProgress {
            frames: self.frames.load(Ordering::Relaxed),
            expected: self.expected.load(Ordering::Relaxed),
        }
    }
    pub(super) fn remaining(&self) -> Option<Duration> {
        self.progress().remaining(self.started.elapsed())
    }
}

/// What the status line says when a take is saved: the measured rate, and a warning
/// with a next step when it fell below the target.
fn saved(rate: &CaptureRate, fallback: Option<&str>) -> Notice {
    let message = match rate.fps {
        None => "Take saved. Measured FPS unavailable.".to_owned(),
        Some(fps) if rate.below_target() => format!(
            "Take saved at {fps:.2} fps, below the {} fps target. \
             A lower frame rate or resolution in Settings may help.",
            rate.target
        ),
        Some(fps) => format!("Take saved at {fps:.2} fps."),
    };
    let message = match fallback {
        Some(reason) => format!("{message} {reason}"),
        None => message,
    };
    if rate.below_target() {
        Notice::warning(message)
    } else {
        Notice::info(message)
    }
}

impl Studio {
    pub(super) fn stop(&mut self) {
        if let Activity::Recording(r, phase) = &mut self.activity {
            r.stop();
            *phase = Phase::Saving
        }
    }
    pub(super) fn toggle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.recording().is_some() {
            self.stop();
            cx.notify();
            return;
        }
        if self.busy() || !self.supported {
            return;
        }
        match Recording::start(self.scene(), &self.settings) {
            Err(e) => self.message = Notice::error(e.to_string()),
            Ok(r) => {
                self.clear_review(w, cx);
                self.activity = Activity::Recording(r, Phase::Starting);
                self.output = None;
                self.message = Notice::default();
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(160))
                            .await;
                        if !this.update(cx, |s, cx| s.poll_capture(cx)).unwrap_or(false) {
                            break;
                        }
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }
    fn poll_capture(&mut self, cx: &mut Context<Self>) -> bool {
        let Activity::Recording(r, _) = &self.activity else {
            return false;
        };
        let fallback = r.fallback_reason();
        if let Some(reason) = &fallback
            && self.message.text != *reason
        {
            self.message = Notice::info(reason.clone());
            cx.notify();
        }
        let next = match r.status() {
            State::Starting => Some(Phase::Starting),
            State::Finalizing => Some(Phase::Saving),
            State::Recording(origin) => {
                let seconds = origin.elapsed().as_secs();
                if self.elapsed.read(cx).0 != seconds {
                    self.elapsed.update(cx, |clock, cx| {
                        clock.0 = seconds;
                        cx.notify()
                    })
                }
                Some(Phase::Recording)
            }
            State::Saved(dir, rate) => {
                self.take = Some(dir);
                self.message = saved(&rate, fallback.as_deref());
                self.refresh_takes(cx);
                None
            }
            State::Error(e) => {
                self.message = Notice::error(e);
                None
            }
        };
        match (&mut self.activity, next) {
            (Activity::Recording(_, phase), Some(next)) if *phase != next => {
                *phase = next;
                cx.notify()
            }
            (_, Some(_)) => {}
            (_, None) => {
                // Saved or failed: the worker has finished, so this drop does not wait.
                self.activity = Activity::Idle;
                cx.notify()
            }
        }
        self.recording().is_some()
    }
    pub(super) fn render_take(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(path) = self.take.clone() else {
            return;
        };
        let scene = self.scene();
        let settings = self.settings.clone();
        self.activity = Activity::Exporting;
        self.output = None;
        self.message = Notice::default();
        let frames = Arc::new(AtomicU64::new(0));
        let expected = Arc::new(AtomicU64::new(0));
        self.export_watch = Some(ExportWatch {
            frames: frames.clone(),
            expected: expected.clone(),
            started: Instant::now(),
        });
        let job = cx.background_executor().spawn(async move {
            floe_capture::export_with(&path, Some(scene), &settings, |p| {
                frames.store(p.frames, Ordering::Relaxed);
                expected.store(p.expected, Ordering::Relaxed);
            })
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EXPORT_TICK).await;
                let running = this.update(cx, |s, cx| {
                    cx.notify();
                    s.exporting()
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                if s.exporting() {
                    s.activity = Activity::Idle;
                }
                s.export_watch = None;
                match result {
                    Ok(p) => {
                        s.output = Some(p);
                        s.message = Notice::info("MP4 exported.")
                    }
                    Err(e) => s.message = Notice::error(format!("Export failed: {e}")),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    /// While exporting, the Export button becomes the progress: it fills from the left
    /// as frames are encoded and reads the percent and the time left. One indicator,
    /// where the export was started; nothing else in the bar moves.
    pub(super) fn export_meter(&self) -> Option<Stateful<Div>> {
        let watch = self.export_watch.as_ref()?;
        let progress = watch.progress();
        let done = (progress.fraction() * 100.).floor();
        let label = match watch.remaining() {
            Some(left) => format!("{done}% · {}", library::clock(left.as_secs().max(1))),
            None => format!("{done}%"),
        };
        Some(
            div()
                .id("export-progress")
                .role(Role::Status)
                .aria_label(format!("Exporting, {done}% done"))
                .relative()
                .flex_none()
                .overflow_hidden()
                .w(px(size::ACTION))
                .h(px(size::ACTION_BAR))
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(Tone::Border)
                .bg(Tone::Raised)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .h_full()
                        .w(relative(progress.fraction()))
                        .bg(Tone::Accent.hsla().opacity(0.35)),
                )
                .child(row().relative().size_full().justify_center().child(mono(
                    label,
                    font::SMALL,
                    Tone::Text,
                ))),
        )
    }
    pub(super) fn reveal(&self, cx: &mut Context<Self>) {
        if let Some(p) = &self.output {
            cx.reveal_path(p)
        } else if let Some(p) = &self.take {
            cx.reveal_path(&p.join("source.mkv"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureRate, saved};
    use crate::Level;

    #[test]
    fn a_slow_take_is_a_warning_with_a_next_step() {
        let rate = |fps| CaptureRate { fps, target: 60 };
        let n = saved(&rate(Some(59.71)), None);
        assert!(n.level == Level::Info);
        assert_eq!(n.text, "Take saved at 59.71 fps.");
        let n = saved(&rate(Some(41.3)), None);
        assert!(n.level == Level::Warning);
        assert_eq!(
            n.text,
            "Take saved at 41.30 fps, below the 60 fps target. \
             A lower frame rate or resolution in Settings may help."
        );
        let n = saved(&rate(None), Some("Fell back to GDI."));
        assert_eq!(
            n.text,
            "Take saved. Measured FPS unavailable. Fell back to GDI."
        );
    }
}
