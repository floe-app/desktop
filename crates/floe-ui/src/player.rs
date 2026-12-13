//! Playback: Space or the Play button plays the take from the playhead, each frame
//! composed as export composes it at the size the frame is shown. The playhead
//! follows the frame on screen. Moving the playhead, changing the look or resizing
//! the window while playing carries on from there; recording, export and choosing
//! another take stop it, and the last frame shown stays as the still.
use super::review::{ReviewImage, from_rgba};
use super::*;
use floe_capture::{Next, Playback};
use std::time::{Duration, Instant};

/// How often playback looks for a frame that is due: well under a frame at 60 fps.
const TICK: Duration = Duration::from_millis(4);

pub(super) struct Play {
    /// Tells this run's ticks from those of a run it replaced.
    id: u64,
    playback: Playback<ReviewImage>,
    /// When the first frame went on screen, and its time in the take. Every later
    /// frame is due as far after that instant as it is after that frame.
    clock: Option<(Instant, f64)>,
    /// A decoded frame that is not due yet.
    next: Option<ReviewImage>,
}

impl Studio {
    pub(super) fn playing(&self) -> bool {
        self.play.is_some()
    }

    /// Space and the Play button. At the last frame, playing starts over.
    pub(super) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.opening {
            return;
        }
        if self.play.take().is_none() {
            // At the end of the kept span, play from its start again.
            if let (Some((from, to)), Some(playhead)) = (self.kept(), self.playhead.as_mut())
                && playhead.time() + 1.5 / f64::from(playhead.fps()) >= to
            {
                playhead.seek(from);
            }
            self.clamp_to_kept();
            self.play_from_playhead(cx);
        }
        cx.notify();
    }

    /// Stop playing; the frame on screen stays.
    pub(super) fn pause(&mut self) {
        self.play = None;
    }

    /// Play from the playhead with the current look and size, replacing any run.
    pub(super) fn play_from_playhead(&mut self, cx: &mut Context<Self>) {
        let (Some(dir), Some(playhead)) = (self.take.clone(), self.playhead) else {
            return;
        };
        if self.busy() || self.opening || playhead.last() == 0 || self.blocking_problem().is_some()
        {
            return;
        }
        let area = self.still_size;
        let playback = Playback::start(&dir, &self.scene(), playhead.time(), area, move |frame| {
            Ok(ReviewImage {
                time: frame.time,
                image: from_rgba(frame.rgba, frame.width, frame.height)?,
                area,
            })
        });
        self.plays += 1;
        let id = self.plays;
        self.play = Some(Play {
            id,
            playback,
            clock: None,
            next: None,
        });
        let timer = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                timer.timer(TICK).await;
                if !matches!(this.update(cx, |s, cx| s.tick(id, cx)), Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Put the newest due frame on screen. Returns `false` once run `id` is over.
    fn tick(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let Some(play) = self.play.as_mut().filter(|p| p.id == id) else {
            return false;
        };
        let mut due = None;
        let mut ended = None;
        loop {
            if play.next.is_none() {
                match play.playback.next() {
                    Next::Frame(frame) => play.next = Some(frame),
                    Next::Pending => break,
                    Next::Ended => {
                        ended = Some(None);
                        break;
                    }
                    Next::Failed(e) => {
                        ended = Some(Some(e));
                        break;
                    }
                }
            }
            let Some(frame) = play.next.take() else {
                break;
            };
            let (started, from) = *play.clock.get_or_insert((Instant::now(), frame.time));
            if frame.time - from > started.elapsed().as_secs_f64() {
                play.next = Some(frame);
                break;
            }
            // Frames that fell behind are skipped rather than shown late.
            if let Some(late) = due.replace(frame) {
                cx.drop_image(late.image, None)
            }
        }
        if let Some(frame) = due {
            if let Some(playhead) = self.playhead.as_mut() {
                playhead.seek(frame.time);
            }
            if let Some(old) = self.review.replace(frame) {
                cx.drop_image(old.image, None)
            }
            cx.notify();
        }
        match ended {
            None => true,
            Some(failure) => {
                self.play = None;
                if let Some(e) = failure {
                    self.message = Notice::error(format!("Playback stopped: {e}"));
                }
                cx.notify();
                false
            }
        }
    }
}
