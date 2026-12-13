//! What this system lacks for the studio to work, and how the window says so. The
//! session is judged from its environment when the studio opens; FFmpeg is checked
//! in the background then, and again on request. A missing requirement disables the
//! controls it stops, and where the frame would otherwise be empty, or would wait on
//! a still that cannot come, the frame area explains it: what happened, what still
//! works and what to do.
use super::*;
use floe_capture::{Problem, Reach};

impl Studio {
    /// Why Record is disabled, if it is. FFmpeg's problem comes first: it holds
    /// whatever the session's does.
    pub(super) fn recording_problem(&self) -> Option<&Problem> {
        self.tool_problem.as_ref().or(self.session_problem.as_ref())
    }

    pub(super) fn can_record(&self) -> bool {
        self.recording_problem().is_none()
    }

    /// Why Export is disabled, if it is.
    pub(super) fn export_problem(&self) -> Option<&Problem> {
        self.tool_problem
            .as_ref()
            .filter(|p| p.reach() >= Reach::Encoding)
    }

    /// A problem that stops every read of a take: the still, playback and export.
    pub(super) fn blocking_problem(&self) -> Option<&Problem> {
        self.tool_problem
            .as_ref()
            .filter(|p| p.reach() == Reach::Everything)
    }

    /// The problem the frame area explains instead of a frame or a hint: one that
    /// stops everything, or without a take open the one that stops recording.
    pub(super) fn problem_in_frame(&self) -> Option<&Problem> {
        // Nothing can be missing while recording or exporting: neither starts then.
        if self.busy() {
            return None;
        }
        self.recording_problem()
            .filter(|p| in_frame(p, self.take.is_some()))
    }

    /// Check FFmpeg in the background. The checks start processes, so they never run
    /// on the UI thread; until the first one lands, the empty frame shows no hint
    /// that might be taken back.
    pub(super) fn check_tools(&mut self, cx: &mut Context<Self>) {
        if self.checking_tools {
            return;
        }
        self.checking_tools = true;
        let job = cx
            .background_executor()
            .spawn(async { floe_capture::tool_problem() });
        cx.spawn(async move |this, cx| {
            let problem = job.await;
            let _ = this.update(cx, |s, cx| {
                let was_blocked = s.blocking_problem().is_some();
                s.tool_problem = problem;
                s.checking_tools = false;
                s.tools_checked = true;
                // Reads that failed while FFmpeg was missing are asked again.
                if was_blocked && s.blocking_problem().is_none() {
                    s.retry_reads(cx);
                    s.show_still(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The frame area's explanation of `problem`: its title, what happened and what
    /// still works, what to do, and for FFmpeg a way to check again once it is fixed.
    /// It scrolls on its own when a short window leaves the frame area too little
    /// room for it.
    pub(super) fn problem_view(&self, problem: &Problem, cx: &Context<Self>) -> Stateful<Div> {
        let retry = from_ffmpeg(problem);
        div()
            .id("requirement-scroll")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .child(
                col()
                    .id("requirement")
                    .role(Role::Group)
                    .aria_label(problem.title())
                    .m_auto()
                    .p(px(space::L))
                    .w_full()
                    .max_w(px(size::NOTICE))
                    .gap(px(space::S))
                    .child(text(problem.title(), Tone::Text))
                    .child(text(problem.detail(), Tone::TextMuted))
                    .child(text(problem.next_step(), Tone::TextMuted))
                    .when(retry, |el| {
                        el.child(
                            row().pt(px(space::S)).child(
                                Button::new("check-again")
                                    .label("Check again")
                                    .accessibility_label("Check FFmpeg again")
                                    .loading(self.checking_tools)
                                    .disabled(self.checking_tools)
                                    .on_click(cx.listener(|s, _, _, cx| s.check_tools(cx))),
                            ),
                        )
                    }),
            )
    }
}

/// Whether the frame area explains `problem`: always when no take can be read, and
/// otherwise only while no take is open, since an open take's frame is worth more
/// than the explanation and the reason beside Record says enough.
fn in_frame(problem: &Problem, take_open: bool) -> bool {
    problem.reach() == Reach::Everything || !take_open
}

/// A problem with FFmpeg, which can be fixed while Floe runs and checked again. A
/// session's problem lasts as long as the session.
fn from_ffmpeg(problem: &Problem) -> bool {
    matches!(
        problem,
        Problem::MissingTool { .. } | Problem::NoEncoder { .. } | Problem::NoScreenInput { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::{Problem, from_ffmpeg, in_frame};

    const MISSING: Problem = Problem::MissingTool {
        name: "ffmpeg",
        custom_dir: false,
    };
    const NO_ENCODER: Problem = Problem::NoEncoder { custom_dir: false };

    #[test]
    fn an_open_take_keeps_its_frame_unless_it_cannot_be_read() {
        assert!(in_frame(&Problem::Wayland, false));
        assert!(!in_frame(&Problem::Wayland, true));
        assert!(
            !in_frame(&NO_ENCODER, true),
            "the still reads without an encoder"
        );
        assert!(in_frame(&MISSING, true));
        assert!(in_frame(&MISSING, false));
    }

    #[test]
    fn only_ffmpeg_is_checked_again() {
        assert!(from_ffmpeg(&MISSING) && from_ffmpeg(&NO_ENCODER));
        assert!(from_ffmpeg(&Problem::NoScreenInput {
            input: "x11grab",
            custom_dir: false,
        }));
        for session in [
            Problem::Wayland,
            Problem::Wsl,
            Problem::NoDisplay,
            Problem::Platform,
        ] {
            assert!(!from_ffmpeg(&session), "{session:?}");
        }
    }
}
