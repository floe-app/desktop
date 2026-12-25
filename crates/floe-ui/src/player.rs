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
    /// Playback frame rate used for monotonic presentation pacing across cuts.
    fps: f64,
    /// When the first frame went on screen, and how many frames have been presented
    /// since then. Counting frames rather than source timestamps keeps playback smooth
    /// when a frame jumps across a cut-out fragment.
    clock: Option<(Instant, u64)>,
    /// A decoded frame that is not due yet.
    next: Option<ReviewImage>,
}

impl Studio {
    pub(super) fn playing(&self) -> bool {
        self.play.is_some()
    }

    /// Release any queued GPU textures owned by a finished or cancelled playback run.
    fn release_play(play: Play, cx: &mut Context<Self>) {
        if let Some(frame) = play.next {
            cx.drop_image(frame.image, None);
        }
        while let Next::Frame(frame) = play.playback.next() {
            cx.drop_image(frame.image, None);
        }
    }

    /// Space and the Play button. At the last kept frame, playing starts over.
    pub(super) fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if let Some(old) = self.play.take() {
            Self::release_play(old, cx);
        } else {
            self.exit_cut_mode(cx);
            let segments = self.kept_segments();
            if let (Some(&(first_s, _)), Some(&(_, last_e)), Some(playhead)) =
                (segments.first(), segments.last(), self.playhead.as_mut())
                && playhead.time() + 1.5 / f64::from(playhead.fps()) >= last_e
            {
                playhead.seek(first_s);
            }
            self.clamp_to_kept();
            self.play_from_playhead(cx);
        }
        cx.notify();
    }

    /// Stop playing and return any buffered frames' GPU textures; the frame on screen stays.
    pub(super) fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.play.take() {
            Self::release_play(old, cx);
        }
    }

    /// Play from the playhead with the current look and size, replacing any run.
    pub(super) fn play_from_playhead(&mut self, cx: &mut Context<Self>) {
        let (Some(dir), Some(playhead)) = (self.project_dir().map(Path::to_owned), self.playhead)
        else {
            return;
        };
        if self.busy() || playhead.last() == 0 || self.blocking_problem().is_some() {
            return;
        }
        if let Some(old) = self.play.take() {
            Self::release_play(old, cx);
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
            fps: f64::from(playhead.fps().max(1)),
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
            let (started, presented) = play.clock.get_or_insert((Instant::now(), 0));
            if *presented as f64 / play.fps > started.elapsed().as_secs_f64() {
                play.next = Some(frame);
                break;
            }
            *presented += 1;
            // Frames that fell behind are skipped rather than shown late.
            if let Some(late) = due.replace(frame) {
                cx.drop_image(late.image, None)
            }
        }
        if let Some(frame) = due {
            if let Some(playhead) = self.playhead.as_mut() {
                playhead.seek(frame.time);
            }
            self.keep_playhead_visible();
            // A still asked for before this frame is out of date, read or waiting.
            self.played += 1;
            self.reader.forget();
            if let Some(old) = self.review.replace(frame) {
                cx.drop_image(old.image, None)
            }
            cx.notify();
        }
        match ended {
            None => true,
            Some(failure) => {
                if let Some(old) = self.play.take() {
                    Self::release_play(old, cx);
                }
                if let Some(e) = failure {
                    self.message = Notice::error(format!("Playback stopped: {e}"));
                }
                cx.notify();
                false
            }
        }
    }
}
