//! Commands that cross the UI/worker boundary. Rendering never waits for an encoder.
use super::*;

impl Studio {
    pub(super) fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        if let Some(r) = &self.rec {
            r.stop();
            cx.notify();
            return;
        }
        match Recording::start(self.scene()) {
            Err(e) => self.message = Notice::error(e.to_string()),
            Ok(r) => {
                self.rec = Some(r);
                self.message = Notice::default();
                self.output = None;
                // Poll only during recording. An idle studio schedules no periodic redraws.
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(160))
                            .await;
                        let active = this
                            .update(cx, |s, cx| {
                                let Some(r) = &s.rec else { return false };
                                match r.status() {
                                    State::Saved(dir) => {
                                        s.take = Some(dir);
                                        s.message = Notice::info(
                                            "Take saved. Preview the frame or export an MP4.",
                                        );
                                        s.refresh_takes();
                                        s.rec = None;
                                    }
                                    State::Error(e) => {
                                        s.message = Notice::error(e);
                                        s.rec = None;
                                    }
                                    _ => {}
                                }
                                cx.notify();
                                s.rec.is_some()
                            })
                            .unwrap_or(false);
                        if !active {
                            break;
                        }
                    }
                })
                .detach();
            }
        }
        cx.notify()
    }
    pub(super) fn render_take(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(path) = self.take.clone() else {
            self.message = Notice::info("Record a take before exporting.");
            cx.notify();
            return;
        };
        let scene = self.scene();
        self.exporting = true;
        self.message = Notice::info("Rendering your MP4. The source stays untouched.");
        self.output = None;
        let job = cx
            .background_executor()
            .spawn(async move { floe_capture::export(&path, Some(scene)) });
        cx.spawn(async move |this, cx| {
            let res = job.await;
            let _ = this.update(cx, |s, cx| {
                s.exporting = false;
                match res {
                    Ok(path) => {
                        s.message = Notice::info("MP4 exported. Use Show export to find it.");
                        s.output = Some(path);
                    }
                    Err(e) => s.message = Notice::error(format!("Export failed: {e}")),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn reveal(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.output {
            cx.reveal_path(p)
        } else if let Some(p) = &self.take {
            cx.reveal_path(&p.join("source.mkv"))
        } else {
            self.message = Notice::info("Record a take to reveal its source file.");
        }
        cx.notify()
    }
}
