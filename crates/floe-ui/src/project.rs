//! One open project. Choosing a folder never changes the destination of the next
//! recording. Only a successful read replaces the current scene and its history.
use super::*;
use floe_capture::{OpenedTake, Project, SourceInfo, TakeInfo};
use gpui::component::ThemeStyled as _;

pub(super) struct Active {
    pub project: Project,
    pub info: TakeInfo,
    pub source: Option<SourceInfo>,
}

/// Keep the real extension outside the truncating part of the title. A legacy
/// directory has no invented extension, even if its name contains other dots.
fn title_parts(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("floe") => name.split_at(stem.len()),
        _ => (name, ""),
    }
}

impl Studio {
    pub(super) fn project_dir(&self) -> Option<&Path> {
        self.take.as_ref().map(|t| t.project.path())
    }

    /// Pick one project, not the parent library. Keep the old take on screen and
    /// prevent another picker, recording or export from racing the selection.
    pub(super) fn choose_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.editing_scene() {
            return;
        }
        self.pause(cx);
        self.activity = Activity::Opening;
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open project".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = answer.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.activity = Activity::Idle;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(dir) = paths.into_iter().next() {
                            s.message = Notice::default();
                            s.read_project(Some(dir), w, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        s.message = Notice::error(
                            "Could not open the folder picker. The current project is unchanged.",
                        )
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A path comes from a completed recording or the folder picker. At startup
    /// load preferences and the latest recording from the configured folder. The
    /// Opening activity serializes these jobs, including the native picker.
    pub(super) fn read_project(
        &mut self,
        dir: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activity = Activity::Opening;
        // A queued save can finish after the read but before it reaches the window.
        let pending = dir.as_deref().and_then(|p| self.saves.latest(p)).cloned();
        let job = cx.background_executor().spawn(async move {
            if let Some(dir) = dir {
                (None, Project::open(&dir).map(Some))
            } else {
                let settings = Settings::load();
                let latest = settings.library().and_then(|root| Project::newest(&root));
                (Some(settings), latest)
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            let (settings, result) = job.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.activity = Activity::Idle;
                if let Some(settings) = settings {
                    s.settings = settings;
                }
                match result {
                    Ok(Some((project, mut opened))) => {
                        if let Some(scene) = pending {
                            opened.head.scene = scene;
                        }
                        s.set_project(Some((project, opened)), w, cx);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        s.message = Notice::error(format!(
                            "Could not open the project. No files were changed. {e}"
                        ));
                        s.show_still(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Change every part of the selection together. Invalidate an in-flight still
    /// even when the user reopened the same path after replacing the folder.
    pub(super) fn set_project(
        &mut self,
        next: Option<(Project, OpenedTake)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_review(w, cx);
        self.still_on = false;
        self.reader.forget();
        self.played += 1;
        self.output = None;
        self.selected_zoom = None;
        self.clear_timeline_interactions();
        self.reset_timeline_zoom(w, cx);
        let mut scene = Scene::default();
        self.pointer = None;
        self.take = next.map(|(project, opened)| {
            let info = opened.head.info;
            self.pointer = Some((opened.pointer, info.duration));
            scene = opened.head.scene;
            Active {
                project,
                info,
                source: None,
            }
        });
        self.apply_look(scene, w, cx);
        self.place_playhead(self.take.as_ref().map(|t| t.info), w, cx);
        self.refresh_zooms();
        self.reconcile_selected_zoom(w, cx);
        self.probe_source(cx);
        self.show_still(cx);
        cx.notify();
    }

    /// Probe the open source only. There is no thumbnail pass over the library.
    pub(super) fn probe_source(&self, cx: &mut Context<Self>) {
        let Some(take) = self.take.as_ref().filter(|t| t.source.is_none()) else {
            return;
        };
        if self.blocking_problem().is_some() {
            return;
        }
        let dir = take.project.path().to_owned();
        let job = cx.background_executor().spawn(async move {
            let source = floe_capture::source_info(&dir).ok();
            (dir, source)
        });
        cx.spawn(async move |this, cx| {
            let (dir, source) = job.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(take) = s.take.as_mut().filter(|t| t.project.path() == dir) {
                    take.source = source;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The left edge of the top bar. The title doubles as Show in folder, so the
    /// folder icon always means Open, even before the first recording.
    pub(super) fn project_controls(&self, w: &Window, cx: &Context<Self>) -> Div {
        let left = row().flex_1().min_w_0().gap(px(space::XS));
        if self.recording().is_some() {
            return left
                .pl(px(space::S))
                .gap(px(space::S))
                .child(record_mark())
                .child(self.elapsed.clone());
        }
        let left = left.child(
            IconButton::new("open-project", IconName::FolderOpen, "Open project folder")
                .keys("secondary-o")
                .disabled(self.busy() || self.editing_scene())
                .on_click(cx.listener(|s, _, w, cx| s.choose_project(w, cx))),
        );
        let Some(dir) = self.project_dir() else {
            return left;
        };
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let (stem, suffix) = title_parts(&name);
        let action = if self.output.is_some() {
            "Show the export in its folder"
        } else {
            "Show the source in its folder"
        };
        let focused = self.show_focus.is_focused(w) && w.last_input_was_keyboard();
        left.child(
            base::Button::new("show")
                .track_focus(&self.show_focus)
                .accessibility_label(format!("{name}. {action}"))
                .disabled(self.busy())
                .min_w_0()
                .h(px(size::CONTROL))
                .px(px(space::S))
                .rounded(px(radius::CONTROL))
                .hover(|s| s.bg(Tone::Hover))
                .active(|s| s.bg(Tone::Raised))
                .when(focused, |b| b.focus_ring_style(w, cx))
                .when(!self.busy(), |b| {
                    b.cursor_pointer()
                        .on_any_mouse_down(|_, w, _| w.prevent_default())
                })
                .on_click(cx.listener(|s, _, _, cx| s.reveal(cx)))
                .tooltip(tooltip(format!("{action} · {}", dir.display()), None))
                .child(text(stem.to_owned(), Tone::Text).min_w_0().truncate())
                .when(!suffix.is_empty(), |b| {
                    b.child(text(suffix.to_owned(), Tone::TextMuted).flex_none())
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::title_parts;

    #[test]
    fn only_the_stem_of_a_bundle_truncates() {
        assert_eq!(title_parts("Demo v2.1.floe"), ("Demo v2.1", ".floe"));
        assert_eq!(title_parts("Запись.FLOE"), ("Запись", ".FLOE"));
        assert_eq!(title_parts("Take-123-000"), ("Take-123-000", ""));
        assert_eq!(title_parts("Demo.floe.copy"), ("Demo.floe.copy", ""));
    }
}
