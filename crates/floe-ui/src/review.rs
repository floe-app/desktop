//! The still: one composed frame of the selected take at the playhead, never a live
//! view. It is read when a take opens, when the playhead moves and when the look
//! changes, by one decoder that keeps only the newest ask waiting. Reading never blocks
//! recording, export or selection: a frame that lands for a take no longer selected,
//! once recording starts, or after playback has shown a frame of its own, is dropped.
use super::*;

/// Only the first read needs a loading placeholder. A replacement can keep the
/// last good frame on screen, but an error must not look like a successful edit.
#[derive(Default)]
pub(super) enum Review {
    #[default]
    Waiting,
    Frame(ReviewImage),
    Failed(String),
}

impl Review {
    pub fn frame(&self) -> Option<&ReviewImage> {
        match self {
            Self::Frame(frame) => Some(frame),
            _ => None,
        }
    }

    fn begin_read(&mut self) {
        if matches!(self, Self::Failed(_)) {
            *self = Self::Waiting;
        }
    }
}

pub(super) struct ReviewImage {
    pub time: f64,
    pub image: Arc<RenderImage>,
    /// The frame area it was composed for, in physical pixels. Only a still composed
    /// for the area on screen is drawn at its own size; see `stage::frame_size`.
    pub area: (u32, u32),
}
/// One frame to read: which take, where, and with which look.
#[derive(Clone, PartialEq)]
pub(super) struct Ask {
    dir: PathBuf,
    at: f64,
    scene: Scene,
    /// Physical pixels the frame is shown at.
    size: (u32, u32),
    /// How many frames playback had shown when this one was asked for.
    played: u64,
}
impl Ask {
    /// Whether the frame still belongs on screen once it is read: the take is the one
    /// open, and playback, which moves the playhead, has shown nothing since.
    fn is_current(&self, open: Option<&Path>, played: u64) -> bool {
        open == Some(&self.dir) && self.played == played
    }
}
/// RenderImage expects BGRA bytes in an RgbaImage container. A buffer that does not
/// hold `w` x `h` pixels is reported as an error rather than a panic.
pub(super) fn from_rgba(mut pixels: Vec<u8>, w: u32, h: u32) -> std::io::Result<Arc<RenderImage>> {
    let len = pixels.len();
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    let image = image::RgbaImage::from_raw(w, h, pixels).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{w}x{h} frame came with {len} bytes"),
        )
    })?;
    Ok(Arc::new(RenderImage::new([image::Frame::new(image)])))
}
impl Studio {
    pub(super) fn clear_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pause(cx);
        self.set_review(Review::Waiting, Some(w), cx);
    }

    pub(super) fn set_review(
        &mut self,
        review: Review,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Review::Frame(old) = std::mem::replace(&mut self.review, review) {
            cx.drop_image(old.image, window)
        }
    }
    /// Size the still for the frame area as laid out, in physical pixels. The frame
    /// reports its bounds after every layout, so the still is read again whenever the
    /// window, its scale or the layout around the frame changes; nothing here mirrors
    /// the layout. Sizes snap down to 16 px, so a resize asks for a handful of frames
    /// and the still never exceeds the area: it is drawn one image pixel per screen
    /// pixel, since any scaling on screen softens text. The reader keeps only the
    /// newest ask.
    pub(super) fn fit_still(&mut self, w: f32, h: f32, scale: f32, cx: &mut Context<Self>) {
        let snap = |v: f32| ((v * scale).max(64.) as u32) / 16 * 16;
        let fit = (snap(w), snap(h));
        if fit != self.still_size || scale != self.still_scale {
            self.still_size = fit;
            self.still_scale = scale;
            // While the inspector is mid-fold, let the existing still scale smoothly
            // with the frame and decode one crisp still once the panel settles.
            if self.still_on && self.inspector_motion.is_none() {
                self.show_still(cx);
            }
        }
    }
    /// Keep the current project visible even as a picker or export runs. The
    /// project and look switch together; a recording or removal hides the old project.
    pub(super) fn show_still(&mut self, cx: &mut Context<Self>) {
        let (Some(dir), Some(playhead)) = (self.project_dir().map(Path::to_owned), self.playhead)
        else {
            return;
        };
        if matches!(self.activity, Activity::Recording(..) | Activity::Trashing)
            || self.blocking_problem().is_some()
        {
            return;
        }
        self.still_on = true;
        // While playing, the new position, look or size carries on playing.
        if self.playing() {
            self.play_from_playhead(cx);
            cx.notify();
            return;
        }
        let ask = Ask {
            dir,
            at: playhead.time(),
            scene: self.scene(),
            size: self.still_size,
            played: self.played,
        };
        if let Some(ask) = self.reader.ask(ask) {
            self.read(ask, cx);
        }
        cx.notify();
    }
    fn read(&mut self, ask: Ask, cx: &mut Context<Self>) {
        self.review.begin_read();
        let job = ask.clone();
        let decode = cx.background_executor().spawn(async move {
            floe_capture::preview(&job.dir, &job.scene, job.at, job.size).and_then(|frame| {
                Ok(ReviewImage {
                    time: frame.time,
                    image: from_rgba(frame.rgba, frame.width, frame.height)?,
                    area: job.size,
                })
            })
        });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                let wanted = s.still_on
                    && !matches!(s.activity, Activity::Recording(..) | Activity::Trashing)
                    && ask.is_current(s.project_dir(), s.played);
                let next = s.reader.done();
                match result {
                    Ok(frame) if wanted => s.set_review(Review::Frame(frame), None, cx),
                    Err(e) if wanted && next.is_none() => {
                        s.set_review(Review::Failed(e.to_string()), None, cx)
                    }
                    _ => {}
                }
                if let Some(next) = next {
                    s.read(next, cx);
                }
                cx.notify()
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, Path, Review, ReviewImage, Scene, from_rgba};
    use crate::still::Latest;

    #[test]
    fn a_still_read_across_playback_is_late() {
        let ask = |at, played| Ask {
            dir: "a".into(),
            at,
            scene: Scene::default(),
            size: (64, 36),
            played,
        };
        let open = Some(Path::new("a"));
        // The still a second in is slow. Playback starts and stops before showing
        // anything, so that still is the frame at the playhead.
        let first = ask(1., 0);
        assert!(first.is_current(open, 0));
        assert!(!first.is_current(Some(Path::new("b")), 0));
        assert!(!first.is_current(None, 0));
        // Playback shows 40 frames: neither its frame nor its error may land now.
        assert!(!first.is_current(open, 40));
        // Going back to the same frame asks again rather than waiting for the late one.
        let mut reader = Latest::default();
        assert!(reader.ask(first).is_some());
        assert!(reader.ask(ask(1., 40)).is_none());
        assert!(reader.done().is_some_and(|next| next.is_current(open, 40)));
    }

    #[test]
    fn retry_clears_the_failure_but_seeking_keeps_a_visible_frame() {
        let mut view = Review::Failed("Could not read the recording".into());
        view.begin_read();
        assert!(matches!(view, Review::Waiting));
        view = Review::Frame(ReviewImage {
            image: from_rgba(vec![0; 8], 1, 2).unwrap(),
            time: 1.,
            area: (1, 2),
        });
        view.begin_read();
        assert_eq!(view.frame().unwrap().time, 1.);
    }

    #[test]
    fn a_short_frame_is_an_error() {
        assert!(from_rgba(vec![0; 8], 1, 2).is_ok());
        let e = from_rgba(vec![0; 7], 1, 2).err().unwrap();
        assert_eq!(e.to_string(), "1x2 frame came with 7 bytes");
    }
}
