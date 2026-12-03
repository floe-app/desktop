//! One still of the selected take, never a live view. It is read when asked for and
//! again whenever the look changes. While the decoder owns a take, capture, export and
//! selection cannot start; a look changed meanwhile is read again once it lands.
use super::*;

pub(super) struct ReviewImage {
    pub time: f64,
    pub image: Arc<RenderImage>,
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
    pub(super) fn request_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if self.review.is_some() {
            self.clear_review(w, cx);
            cx.notify();
            return;
        }
        self.read_frame(cx);
    }
    /// Read the still again with the current look, replacing the one on screen.
    pub(super) fn refresh_frame(&mut self, cx: &mut Context<Self>) {
        if self.reading() {
            self.restyle = true;
            return;
        }
        if self.busy() {
            return;
        }
        self.read_frame(cx);
    }
    fn read_frame(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.take.clone() else { return };
        let scene = self.scene();
        self.activity = Activity::Reading;
        let decode = cx.background_executor().spawn(async move {
            floe_capture::preview(&dir, &scene).and_then(|frame| {
                Ok(ReviewImage {
                    time: frame.time,
                    image: from_rgba(frame.rgba, frame.width, frame.height)?,
                })
            })
        });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                if s.reading() {
                    s.activity = Activity::Idle;
                }
                match result {
                    Ok(frame) => {
                        if let Some(old) = s.review.replace(frame) {
                            cx.drop_image(old.image, None)
                        }
                    }
                    Err(e) => s.message = Notice::error(format!("Preview unavailable: {e}")),
                }
                if std::mem::take(&mut s.restyle) {
                    s.refresh_frame(cx);
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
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
