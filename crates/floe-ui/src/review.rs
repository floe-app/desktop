//! The still: one composed frame of the selected take at the playhead, never a live
//! view. It is read when a take opens, when the playhead moves and when the look
//! changes, by one decoder that keeps only the newest ask waiting. Reading never blocks
//! recording, export or selection: a frame that lands for a take no longer selected,
//! or after the still was hidden, is dropped.
use super::*;

pub(super) struct ReviewImage {
    pub time: f64,
    pub image: Arc<RenderImage>,
}
/// One frame to read: which take, where, and with which look.
#[derive(Clone, PartialEq)]
pub(super) struct Ask {
    dir: PathBuf,
    at: f64,
    scene: Scene,
    /// Physical pixels the frame is shown at.
    size: (u32, u32),
}
/// RenderImage expects BGRA bytes in an RgbaImage container. A buffer that does not
/// hold `w` x `h` pixels is reported as an error rather than a panic.
fn from_rgba(mut pixels: Vec<u8>, w: u32, h: u32) -> std::io::Result<Arc<RenderImage>> {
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
        if let Some(old) = self.review.take() {
            cx.drop_image(old.image, Some(w))
        }
    }
    /// Size the still for the frame area in physical pixels, read again when the
    /// window or the layout around the frame changes. Sizes snap to 32 px, so a
    /// resize asks for a handful of frames, and the reader keeps only the newest.
    pub(super) fn fit_still(
        &mut self,
        l: layout::Layout,
        width: f32,
        height: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) {
        let (w, h) = if l.wide {
            let sidebar = if self.takes_open || !l.beside {
                size::SIDEBAR
            } else {
                0.
            };
            let inspector = if l.beside { size::INSPECTOR } else { 0. };
            (
                width - sidebar - inspector - 2. * space::L,
                height - size::TOP_BAR - size::STATUS - size::BOTTOM - 2. * space::L,
            )
        } else {
            (width - 2. * space::L, l.canvas_h)
        };
        let snap = |v: f32| ((v * scale).max(64.) as u32).div_ceil(32) * 32;
        let fit = (snap(w), snap(h));
        if fit != self.still_size {
            self.still_size = fit;
            if self.still_on && self.review.is_some() {
                self.show_still(cx);
            }
        }
    }
    /// P: hide the still, or show it at the playhead.
    pub(super) fn request_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.review.is_some() {
            self.still_on = false;
            self.reader.forget();
            self.clear_review(w, cx);
            cx.notify();
            return;
        }
        self.show_still(cx);
    }
    /// Read the still at the playhead with the current look; it replaces the one on
    /// screen when it lands.
    pub(super) fn show_still(&mut self, cx: &mut Context<Self>) {
        let (Some(dir), Some(playhead)) = (self.take.clone(), self.playhead) else {
            return;
        };
        if self.recording().is_some() {
            return;
        }
        self.still_on = true;
        let ask = Ask {
            dir,
            at: playhead.time(),
            scene: self.scene(),
            size: self.still_size,
        };
        if let Some(ask) = self.reader.ask(ask) {
            self.read(ask, cx);
        }
        cx.notify();
    }
    fn read(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let job = ask.clone();
        let decode = cx.background_executor().spawn(async move {
            floe_capture::preview(&job.dir, &job.scene, job.at, job.size).and_then(|frame| {
                Ok(ReviewImage {
                    time: frame.time,
                    image: from_rgba(frame.rgba, frame.width, frame.height)?,
                })
            })
        });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                let wanted =
                    s.still_on && s.recording().is_none() && s.take.as_ref() == Some(&ask.dir);
                match result {
                    Ok(frame) if wanted => {
                        if let Some(old) = s.review.replace(frame) {
                            cx.drop_image(old.image, None)
                        }
                    }
                    Err(e) if wanted => {
                        s.message = Notice::error(format!("Preview unavailable: {e}"))
                    }
                    _ => {}
                }
                if let Some(next) = s.reader.done() {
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
    use super::from_rgba;

    #[test]
    fn a_short_frame_is_an_error() {
        assert!(from_rgba(vec![0; 8], 1, 2).is_ok());
        let e = from_rgba(vec![0; 7], 1, 2).err().unwrap();
        assert_eq!(e.to_string(), "1x2 frame came with 7 bytes");
    }
}
