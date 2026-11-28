//! Take previews decode off the UI thread. The key guards against a late result
//! being shown over a different scene or a different recording.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct ReviewKey {
    take: PathBuf,
    scene: usize,
    zoom: bool,
    smooth: bool,
}
pub(super) struct ReviewImage {
    pub key: ReviewKey,
    pub time: f64,
    pub image: Arc<RenderImage>,
}
impl Studio {
    fn review_key(&self) -> Option<ReviewKey> {
        Some(ReviewKey {
            take: self.take.clone()?,
            scene: self.selected,
            zoom: self.zoom,
            smooth: self.smooth,
        })
    }
    pub(super) fn current_review(&self) -> Option<&ReviewImage> {
        self.review
            .as_ref()
            .filter(|r| Some(&r.key) == self.review_key().as_ref())
    }
    pub(super) fn review_button(&self, cx: &Context<Self>) -> AnyElement {
        if self.loading_review {
            return inactive("Reading frame…").into_any_element();
        }
        if self.take.is_none() || self.busy() {
            return inactive("Preview take").into_any_element();
        }
        let label = if self.current_review().is_some() {
            "Show backdrop"
        } else {
            "Preview take"
        };
        button("review", label, PANEL, PAPER)
            .aria_keyshortcuts("P")
            .on_click(cx.listener(|s, _, w, cx| s.request_review(w, cx)))
            .into_any_element()
    }
    pub(super) fn request_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.loading_review {
            return;
        }
        if let Some(old) = self.review.take() {
            let reset = Some(&old.key) == self.review_key().as_ref();
            cx.drop_image(old.image, Some(window));
            if reset {
                cx.notify();
                return;
            }
        }
        let Some(key) = self.review_key() else {
            return;
        };
        let scene = self.scene();
        let dir = key.take.clone();
        self.loading_review = true;
        let decode = cx
            .background_executor()
            .spawn(async move { floe_capture::preview(&dir, &scene) });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                s.loading_review = false;
                if s.review_key().as_ref() == Some(&key) {
                    match result {
                        Ok(frame) => {
                            s.review = Some(ReviewImage {
                                key,
                                time: frame.time,
                                image: design::from_rgba(frame.rgba, frame.width, frame.height),
                            });
                        }
                        Err(e) => {
                            s.message = format!("Preview unavailable: {e}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
