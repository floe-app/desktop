//! Workers own capture and encoding. A state poll is not a request to paint.
use super::*;

impl Studio {
    pub(super) fn stop(&mut self) {
        if let Some(r) = &self.rec {
            r.stop();
            self.phase = Some(Phase::Saving)
        }
    }
    pub(super) fn toggle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.rec.is_some() {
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
                self.rec = Some(r);
                self.phase = Some(Phase::Starting);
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
        let Some(r) = &self.rec else { return false };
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
                let message = rate.fps.map_or_else(
                    || "Take saved. Measured FPS unavailable.".to_owned(),
                    |fps| format!("Take saved. {fps:.2} fps (target {}).", rate.target),
                );
                let message = match &fallback {
                    Some(reason) => format!("{message} {reason}"),
                    None => message,
                };
                self.message = if rate.below_target() {
                    Notice::error(format!("{message} Below 95% of target."))
                } else {
                    Notice::info(message)
                };
                self.refresh_takes();
                self.rec = None;
                None
            }
            State::Error(e) => {
                self.message = Notice::error(e);
                self.rec = None;
                None
            }
        };
        if self.phase != next {
            self.phase = next;
            cx.notify()
        }
        self.rec.is_some()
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
        self.exporting = true;
        self.output = None;
        self.message = Notice::info("Exporting MP4. Your source is unchanged.");
        let job = cx
            .background_executor()
            .spawn(async move { floe_capture::export(&path, Some(scene), &settings) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                s.exporting = false;
                match result {
                    Ok(p) => {
                        s.output = Some(p);
                        s.message = Notice::info("MP4 exported. The original take is unchanged.")
                    }
                    Err(e) => s.message = Notice::error(format!("Export failed: {e}")),
                }
                cx.notify()
            });
        })
        .detach();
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
