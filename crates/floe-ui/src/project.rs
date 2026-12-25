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
    /// load preferences and the latest recording from the configured folder.
    /// Only that initial scan has no previous screen to keep visible.
    pub(super) fn read_project(
        &mut self,
        dir: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.activity = if dir.is_some() {
            Activity::Opening
        } else {
            // Delay the hint, never the read. Fast local scans should not flash
            // a message; a slow drive should not leave an unexplained blank window.
            let delay = cx.background_executor().timer(Duration::from_millis(350));
            cx.spawn(async move |this, cx| {
                delay.await;
                let _ = this.update(cx, |s, cx| {
                    if let Activity::Restoring { show_status } = &mut s.activity {
                        *show_status = true;
                        cx.notify();
                    }
                });
            })
            .detach();
            Activity::Restoring { show_status: false }
        };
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
        self.page = self.page.for_project(self.has_pointer_track());
        self.page_transition = 0;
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
        let project = take.project.clone();
        let job = cx.background_executor().spawn(async move {
            let source = floe_capture::source_info(project.path()).ok();
            (project, source)
        });
        cx.spawn(async move |this, cx| {
            let (project, source) = job.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(take) = s.take.as_mut().filter(|t| t.project == project) {
                    take.source = source;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A pending or failed save belongs to this path. Never move it out from
    /// under the writer, or lose an edit still held only in memory.
    fn can_trash(&self, project: &Project) -> bool {
        !self.busy()
            && !self.editing_scene()
            && project.can_trash()
            && self.saves.latest(project.path()).is_none()
            && self.take.as_ref().is_some_and(|t| t.project == *project)
    }

    fn confirm_trash(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.take.as_ref().map(|t| t.project.clone()) else {
            return;
        };
        if !self.can_trash(&project) {
            return;
        }
        self.pause(cx);
        let studio = cx.weak_entity();
        w.open_dialog(cx, move |dialog, _, _| {
            let studio = studio.clone();
            let project = project.clone();
            let name = project.path().file_name().unwrap_or_default().to_string_lossy().into_owned();
            dialog
                .title("Move project to Floe Trash?")
                .w(px(size::DIALOG))
                .child(col().gap(px(space::S))
                    .child(text(name, Tone::Text).truncate())
                    .child(text("The entire folder, including the original recording and all exports, will move to Floe Trash beside it. To restore it, move the folder back.", Tone::TextMuted)))
                // Enter on the dialog itself must not confirm a destructive action.
                .on_ok(|_, _, _| false)
                .footer(row().w_full().justify_end().gap(px(space::S))
                    .child(Button::new("trash-cancel", Kind::Ghost, "Cancel")
                        .on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(Button::new("trash-confirm", Kind::Secondary, "Move to Floe Trash")
                        .icon(IconName::Trash)
                        .on_click(move |_, w, cx| {
                            w.close_dialog(cx);
                            let _ = studio.update(cx, |s, cx| s.trash_project(&project, w, cx));
                        })))
        });
        cx.notify();
    }

    /// The confirmation names a specific project. Keep that project intact in the
    /// editor on any failure and discard the preview and undo history on success.
    fn trash_project(&mut self, project: &Project, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_trash(project) {
            return;
        }
        self.activity = Activity::Trashing;
        self.reader.forget();
        let project = project.clone();
        let job = cx
            .background_executor()
            .spawn(async move { project.move_to_trash() });
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.activity = Activity::Idle;
                match result {
                    Ok(moved) => {
                        s.set_project(None, w, cx);
                        s.message = Notice::info("Project moved to Floe Trash.");
                        s.message.reveal = Some(moved);
                    }
                    Err(e) => {
                        s.message = Notice::error(format!(
                            "Could not move the project. No files were removed. {e}"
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
        let Some(take) = &self.take else { return left };
        let dir = take.project.path();
        let tip = if !take.project.can_trash() {
            "Only .floe projects and original take folders outside Floe Trash can be moved"
        } else if self.saves.latest(dir).is_some() {
            "Save changes before moving this project to Floe Trash"
        } else {
            "Move project to Floe Trash"
        };
        let left = left.child(
            IconButton::new("trash-project", IconName::Trash, tip)
                .disabled(!self.can_trash(&take.project))
                .on_click(cx.listener(|s, _, w, cx| s.confirm_trash(w, cx))),
        );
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
