//! Workers own capture and encoding. A state poll is not a request to paint.
use super::*;
use floe_capture::{CaptureRate, ExportOptions, ExportProgress};
use std::{
    ops::ControlFlow,
    sync::atomic::{AtomicU8, AtomicU64, Ordering},
    time::Instant,
};

/// How often the studio repaints while exporting, to show progress.
const EXPORT_TICK: Duration = Duration::from_millis(250);

/// Cancel and publication race for the same decision, even after the last frame.
/// Only the state itself is shared through this atomic, so relaxed ordering suffices.
#[derive(Default)]
struct ExportGate(AtomicU8);

impl ExportGate {
    const OPEN: u8 = 0;
    const CANCELLED: u8 = 1;
    const PUBLISHING: u8 = 2;

    fn can_cancel(&self) -> bool {
        self.0.load(Ordering::Relaxed) == Self::OPEN
    }

    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed) == Self::CANCELLED
    }

    fn claim(&self, state: u8) -> bool {
        self.0
            .compare_exchange(Self::OPEN, state, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }

    fn cancel(&self) -> bool {
        self.claim(Self::CANCELLED)
    }

    fn before_publish(&self) -> ControlFlow<()> {
        if self.claim(Self::PUBLISHING) {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    }
}

/// A running export as the studio sees it: the exporting thread stores its progress
/// here, and the studio reads it when it repaints.
pub(super) struct ExportWatch {
    frames: Arc<AtomicU64>,
    expected: Arc<AtomicU64>,
    gate: Arc<ExportGate>,
    started: Instant,
}
impl ExportWatch {
    pub(super) fn can_cancel(&self) -> bool {
        self.gate.can_cancel()
    }
    pub(super) fn progress(&self) -> ExportProgress {
        ExportProgress {
            frames: self.frames.load(Ordering::Relaxed),
            expected: self.expected.load(Ordering::Relaxed),
        }
    }
    /// The toast while exporting: how far, and how long is left once the pace
    /// is known.
    pub(super) fn summary(&self) -> String {
        if self.gate.cancelled() {
            return "Cancelling export…".to_owned();
        }
        export_summary(
            self.progress(),
            self.progress().remaining(self.started.elapsed()),
        )
    }
}

fn export_summary(progress: ExportProgress, left: Option<Duration>) -> String {
    let done = progress.percent();
    match left {
        Some(left) => format!(
            "Exporting · {done}% · {} left",
            library::clock(left.as_secs().max(1))
        ),
        None => format!("Exporting · {done}%"),
    }
}

/// What the toast says when a take is saved: the measured rate, and a warning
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

/// The look a new recording starts with: the selected take's look without its trim
/// or per-take zoom segments. Both belong to that take's timeline.
fn recording_look(scene: Scene) -> Scene {
    let mut look = scene;
    look.trim = None;
    look.cuts.clear();
    look.zooms = None;
    look
}

impl Studio {
    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        if let Activity::Recording(r, phase) = &mut self.activity {
            r.stop();
            *phase = Phase::Saving;
            self.repaint_desk(cx);
        }
    }
    /// While recording, the desk under the top bar is cached and drawn again only
    /// when asked (see [`Desk`]): once per phase, so its hint and the take list
    /// follow Starting, Recording and Saving while the clock ticks on its own.
    pub(super) fn repaint_desk(&self, cx: &mut Context<Self>) {
        self.desk.update(cx, |_, cx| cx.notify());
    }
    pub(super) fn toggle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.recording().is_some() {
            self.stop(cx);
            cx.notify();
            return;
        }
        if self.busy() || !self.can_record() {
            return;
        }
        match Recording::start(recording_look(self.scene()), &self.settings) {
            Err(e) => self.message = Notice::error(e.to_string()),
            Ok(r) => {
                self.clear_timeline_interactions();
                self.takes_motion = None;
                self.takes_timer = None;
                self.inspector_motion = None;
                self.inspector_timer = None;
                self.page_transition = 0;
                self.clear_review(w, cx);
                self.elapsed.update(cx, |clock, cx| {
                    clock.0 = 0;
                    cx.notify()
                });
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
            State::Cancelled => {
                self.message = Notice::info("Recording cancelled.");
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
                self.repaint_desk(cx);
                cx.notify()
            }
            (_, Some(_)) => {}
            (_, None) => {
                // Saved or failed: the worker has finished, so this drop does not wait.
                self.activity = Activity::Idle;
                // A recording that failed or was cancelled leaves the take open before
                // it selected, and its still was cleared when recording began: read it
                // again, or the frame would wait on a still nobody asked for. A saved
                // take is opened by the next render instead.
                if self.opened == self.take {
                    self.show_still(cx);
                }
                cx.notify()
            }
        }
        self.recording().is_some()
    }
    /// The selected take can be exported now: nothing else runs, it has finished
    /// opening, and FFmpeg can encode.
    pub(super) fn export_ready(&self) -> bool {
        !self.busy()
            && !self.editing_scene()
            && !self.opening
            && self.take.is_some()
            && self.export_problem().is_none()
    }
    /// Export the selected take as `options` describe. False when it cannot start.
    pub(super) fn render_take(&mut self, options: ExportOptions, cx: &mut Context<Self>) -> bool {
        if !self.export_ready() {
            return false;
        }
        let Some(path) = self.take.clone() else {
            return false;
        };
        self.pause(cx);
        self.clear_timeline_interactions();
        let scene = self.scene();
        self.activity = Activity::Exporting;
        self.output = None;
        self.message = Notice::default();
        let frames = Arc::new(AtomicU64::new(0));
        let expected = Arc::new(AtomicU64::new(0));
        let gate = Arc::new(ExportGate::default());
        self.export_watch = Some(ExportWatch {
            frames: frames.clone(),
            expected: expected.clone(),
            gate: gate.clone(),
            started: Instant::now(),
        });
        let job = cx.background_executor().spawn(async move {
            floe_capture::export_as_with_publish(
                &path,
                Some(scene),
                &options,
                |p| {
                    frames.store(p.frames, Ordering::Relaxed);
                    expected.store(p.expected, Ordering::Relaxed);
                    if gate.cancelled() {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                },
                || gate.before_publish(),
            )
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
                        s.message = Notice::info(format!("{} exported.", options.format.label()))
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                        s.message = Notice::info("Export cancelled.")
                    }
                    Err(e) => s.message = Notice::error(format!("Export failed: {e}")),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
        true
    }
    /// Stop at the next frame or before publication, whichever comes first.
    pub(super) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(watch) = &self.export_watch
            && watch.gate.cancel()
        {
            cx.notify();
        }
    }
    /// Show an export of the selected take made before, instead of making it again.
    pub(super) fn show_export(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        cx.reveal_path(&file);
        self.output = Some(file);
        self.message = Notice::info("Already exported like this. Showing it in its folder.");
        cx.notify();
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
    use super::{
        CaptureRate, ExportGate, ExportProgress, Scene, export_summary, recording_look, saved,
    };
    use crate::Level;
    use floe_core::{Background, Trim, dither::Rgba8};
    use std::time::Duration;

    #[test]
    fn cancelling_first_blocks_publication() {
        let gate = ExportGate::default();
        assert!(gate.can_cancel());
        assert!(gate.cancel());
        assert!(!gate.can_cancel());
        assert!(gate.before_publish().is_break());
        assert!(gate.cancelled());
    }

    #[test]
    fn publishing_first_rejects_a_late_cancel() {
        let gate = ExportGate::default();
        assert!(gate.before_publish().is_continue());
        assert!(!gate.can_cancel());
        assert!(!gate.cancel());
        assert!(!gate.cancelled());
    }

    #[test]
    fn a_new_recording_keeps_the_look_but_not_the_trim() {
        let scene = Scene {
            background: Background::Solid {
                color: Rgba8::rgb(0x112233),
            },
            trim: Some(Trim { start: 2., end: 7. }),
            ..Scene::default()
        };
        let look = recording_look(scene);
        assert_eq!(look.trim, None);
        assert_eq!(
            look.background,
            Background::Solid {
                color: Rgba8::rgb(0x112233)
            }
        );
    }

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

    #[test]
    fn the_export_summary_adds_the_time_left_once_it_is_known() {
        let p = ExportProgress {
            frames: 62,
            expected: 100,
        };
        assert_eq!(export_summary(p, None), "Exporting · 62%");
        assert_eq!(
            export_summary(p, Some(Duration::from_secs(28))),
            "Exporting · 62% · 0:28 left"
        );
        // Under a second still reads as a second, never as nothing left.
        assert_eq!(
            export_summary(p, Some(Duration::from_millis(300))),
            "Exporting · 62% · 0:01 left"
        );
    }
}
