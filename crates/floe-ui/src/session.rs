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
            Err(e) => self.message = e.to_string(),
            Ok(r) => {
                self.rec = Some(r);
                self.message.clear();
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
                                        s.take = Some(dir.clone());
                                        s.takes = takes();
                                        s.message =
                                            "Take saved. Export an MP4 with the current scene."
                                                .into();
                                        s.rec = None;
                                    }
                                    State::Error(e) => {
                                        s.message = e;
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
            self.message = "Record a take before exporting.".into();
            cx.notify();
            return;
        };
        let scene = self.scene();
        self.exporting = true;
        self.message = "Rendering your MP4. The source stays untouched.".into();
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
                        s.message = "MP4 exported. Use Show export to find it.".into();
                        s.output = Some(path);
                    }
                    Err(e) => s.message = format!("Export failed: {e}"),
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
            self.message = "Your library is empty. Record your first take here.".into();
        }
        cx.notify()
    }
}
