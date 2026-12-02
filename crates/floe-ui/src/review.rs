//! One user-requested still, never a live view. While the decoder owns a take,
//! capture, export, selection and motion edits cannot start.
use super::*;

pub(super) struct ReviewImage {
    pub time: f64,
    pub image: Arc<RenderImage>,
}
/// RenderImage expects BGRA bytes in an RgbaImage container.
fn from_rgba(mut pixels: Vec<u8>, w: u32, h: u32) -> Arc<RenderImage> {
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    Arc::new(RenderImage::new([image::Frame::new(
        image::RgbaImage::from_raw(w, h, pixels).expect("complete image"),
    )]))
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
        let Some(dir) = self.take.clone() else { return };
        let scene = self.scene();
        self.activity = Activity::Reading;
        let decode = cx.background_executor().spawn(async move {
            floe_capture::preview(&dir, &scene).map(|frame| ReviewImage {
                time: frame.time,
                image: from_rgba(frame.rgba, frame.width, frame.height),
            })
        });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                if s.reading() {
                    s.activity = Activity::Idle;
                }
                match result {
                    Ok(frame) => s.review = Some(frame),
                    Err(e) => s.message = Notice::error(format!("Preview unavailable: {e}")),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}
