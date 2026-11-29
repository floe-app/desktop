//! One user-requested still, never a live view. While the decoder owns a take,
//! capture, export, selection and motion edits cannot start.
use super::*;

pub(super) struct ReviewImage {
    pub time: f64,
    pub image: Arc<RenderImage>,
}
impl Studio {
    pub(super) fn clear_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.review.take() {
            cx.drop_image(old.image, Some(w))
        }
    }
    pub(super) fn review_button(&self, cx: &Context<Self>) -> AnyElement {
        if self.busy() || self.take.is_none() {
            return inactive(if self.reading {
                "Reading…"
            } else {
                "Preview frame"
            })
            .into_any_element();
        }
        self.desk_control(
            button(
                "review",
                if self.review.is_some() {
                    "Reset preview"
                } else {
                    "Preview frame"
                },
            )
            .aria_keyshortcuts("P")
            .on_click(cx.listener(|s, _, w, cx| s.request_review(w, cx))),
        )
        .into_any_element()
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
        self.reading = true;
        let decode = cx.background_executor().spawn(async move {
            floe_capture::preview(&dir, &scene).map(|frame| ReviewImage {
                time: frame.time,
                image: from_rgba(frame.rgba, frame.width, frame.height),
            })
        });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                s.reading = false;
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
