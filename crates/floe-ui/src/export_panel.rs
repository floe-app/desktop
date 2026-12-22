//! The export dialog: a live summary of what the next export will produce, format
//! cards (MP4 or GIF), and output controls kept within what the recording holds.
//! Every change is saved immediately so the next export starts from the same choices;
//! when an identical export already exists, the primary action reveals it instead of
//! re-encoding.
use super::*;
use crate::components::{divider, segment, segmented};
use floe_capture::{
    ExportFormat, ExportOptions, Quality, Resolution, export_frame_rates_for, export_resolutions,
};
use gpui::{ObjectFit, base};

/// An export of the take like the one on screen, made before.
#[derive(Clone, Debug, PartialEq)]
enum Existing {
    /// Being looked for in the background; Export waits for the answer.
    Checking,
    None,
    Found(PathBuf),
}

/// Snapshot of the selected take's live facts read from `Studio`.
#[derive(Default)]
struct TakeSummary {
    source: Option<(u32, u32)>,
    /// The take has a microphone track; found with `source`.
    audio: bool,
    take_fps: Option<u32>,
    kept_duration: Option<f64>,
    preview: Option<Arc<RenderImage>>,
}

pub(super) struct ExportPanel {
    studio: WeakEntity<Studio>,
    /// The settings as last saved, which the next change is saved into.
    settings: Settings,
    /// The options on screen; the export uses these.
    options: ExportOptions,
    existing: Existing,
    /// Numbers the looks for an existing export, so only the newest one applies.
    checks: u64,
    /// The studio could export when last seen.
    was_ready: bool,
    error: Option<String>,
}

impl ExportPanel {
    /// The dialog for the selected take of `studio`. The studio is being updated
    /// while it opens the dialog, so it passes what the panel would read from it:
    /// whether it can export now, and the selected take with its look.
    pub(super) fn new(
        studio: &Entity<Studio>,
        settings: Settings,
        ready: bool,
        selected: Option<(PathBuf, Scene)>,
        cx: &mut Context<Self>,
    ) -> Self {
        // The take's size and frame rate are read in the background, and the take may
        // still be opening: show them, and look for an existing export, once they land.
        cx.observe(studio, |this, _, cx| {
            let ready = this.ready(cx);
            if ready && !this.was_ready {
                this.check(cx);
            }
            this.was_ready = ready;
            cx.notify()
        })
        .detach();
        let mut panel = Self {
            studio: studio.downgrade(),
            options: settings.export,
            settings,
            existing: Existing::Checking,
            checks: 0,
            was_ready: false,
            error: None,
        };
        panel.was_ready = ready;
        if ready {
            panel.look_for(selected, cx);
        }
        panel
    }

    /// Look again, for the selected take with its look as it is now.
    fn check(&mut self, cx: &mut Context<Self>) {
        let selected = self.studio.upgrade().and_then(|studio| {
            let studio = studio.read(cx);
            studio.take.clone().map(|take| (take, studio.scene()))
        });
        self.look_for(selected, cx);
    }

    /// Look in the background for an export of `selected`, a take and its look, that
    /// the options on screen would make again.
    fn look_for(&mut self, selected: Option<(PathBuf, Scene)>, cx: &mut Context<Self>) {
        let Some((take, scene)) = selected else {
            self.existing = Existing::None;
            return;
        };
        self.checks += 1;
        let check = self.checks;
        self.existing = Existing::Checking;
        let options = self.options;
        let job = cx
            .background_executor()
            .spawn(async move { floe_capture::existing_export(&take, &scene, &options) });
        cx.spawn(async move |this, cx| {
            // A take that cannot be read has no export to show; the export reports why.
            let found = job.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                if this.checks == check {
                    this.existing = found.map_or(Existing::None, Existing::Found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut ExportOptions)) {
        let mut options = self.options;
        edit(&mut options);
        if options == self.options {
            return;
        }
        self.options = options;
        self.check(cx);
        let next = Settings {
            export: options,
            ..self.settings.clone()
        };
        match next.save() {
            Ok(()) => {
                self.error = None;
                self.settings = next.clone();
                let _ = self
                    .studio
                    .update(cx, |studio, cx| studio.apply_settings(next, cx));
            }
            Err(e) => self.error = Some(format!("Not kept for the next export: {e}")),
        }
        cx.notify();
    }

    /// The studio can start this export now.
    pub(super) fn ready(&self, cx: &App) -> bool {
        self.studio
            .upgrade()
            .is_some_and(|studio| studio.read(cx).export_ready())
    }

    /// Still looking for an export like this one.
    pub(super) fn checking(&self) -> bool {
        self.existing == Existing::Checking
    }

    /// The take already has an export like this one.
    pub(super) fn found(&self) -> bool {
        matches!(self.existing, Existing::Found(_))
    }

    /// The format selected on screen.
    pub(super) fn format(&self) -> ExportFormat {
        self.options.format
    }

    /// What Enter and the dialog's main button do: show the export made before, or
    /// start a new one with the options on screen. False when neither can happen
    /// now, so the dialog stays open.
    pub(super) fn confirm(&self, cx: &mut App) -> bool {
        match &self.existing {
            Existing::Checking => false,
            Existing::Found(file) => {
                let file = file.clone();
                self.studio
                    .update(cx, |studio, cx| studio.show_export(file, cx))
                    .is_ok()
            }
            Existing::None => {
                let options = self.options;
                self.studio
                    .update(cx, |studio, cx| studio.render_take(options, cx))
                    .unwrap_or(false)
            }
        }
    }

    fn take_summary(&self, cx: &App) -> TakeSummary {
        let Some(studio) = self.studio.upgrade() else {
            return TakeSummary::default();
        };
        let studio = studio.read(cx);
        let Some(take) = studio.selected() else {
            return TakeSummary::default();
        };
        let kept_duration = take
            .info
            .map(|info| studio.scene.kept_duration(info.duration));
        let preview = studio
            .review
            .as_ref()
            .map(|r| r.image.clone())
            .or_else(|| take.thumb.clone());
        TakeSummary {
            source: take.size,
            audio: take.audio,
            take_fps: take.info.map(|info| info.fps),
            kept_duration,
            preview,
        }
    }

    /// Top summary card: mini-preview frame, filename, live spec badges and size estimate.
    fn preview_card(&self, summary: &TakeSummary) -> Div {
        let o = self.options;
        let plan = summary
            .source
            .map(|src| o.plan(src, summary.take_fps.unwrap_or(30)));
        let dims = match plan {
            Some(plan) => format!("{} \u{00d7} {}", plan.width, plan.height),
            None => size_note(&o, None),
        };
        let fps_badge = summary
            .take_fps
            .map(|take| format!("{} fps", o.frame_rate(take)))
            .unwrap_or_else(|| "Take fps".to_owned());
        let duration_badge = summary.kept_duration.map(library::duration);
        let estimate = estimated_size(&o, summary).map(format_bytes);

        let thumb = div()
            .relative()
            .flex_none()
            .w(px(size::EXPORT_PREVIEW_W))
            .h(px(size::EXPORT_PREVIEW_H))
            .rounded(px(radius::CONTROL))
            .overflow_hidden()
            .border_1()
            .border_color(Tone::Border)
            .bg(Tone::Surface)
            .when_some(summary.preview.clone(), |el, image| {
                el.child(img(image).size_full().object_fit(ObjectFit::Cover))
            })
            .child(
                div()
                    .absolute()
                    .top(px(space::XS))
                    .left(px(space::XS))
                    .px(px(space::XS))
                    .py(px(space::XXS))
                    .rounded(px(radius::THUMB))
                    .bg(Tone::Overlay)
                    .border_1()
                    .border_color(Tone::Border)
                    .child(mono(o.format.label(), font::SMALL, Tone::Text)),
            );

        let badge = |value: String| {
            div()
                .px(px(space::S))
                .py(px(space::XXS))
                .rounded(px(radius::THUMB))
                .bg(Tone::Surface)
                .border_1()
                .border_color(Tone::Border)
                .child(mono(value, font::SMALL, Tone::TextMuted))
        };

        let status_line = if self.found() {
            small(
                "Identical export exists \u{00b7} opens file directly",
                Tone::Accent,
            )
        } else {
            small(format_note(o.format, summary), Tone::TextMuted)
        };

        row()
            .w_full()
            .p(px(space::M))
            .gap(px(space::L))
            .rounded(px(radius::LARGE))
            .bg(Tone::Canvas)
            .border_1()
            .border_color(Tone::Border)
            .child(thumb)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(space::S))
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .gap(px(space::S))
                            .child(strong(o.format.file_name()))
                            .children(
                                estimate
                                    .map(|est| mono(est, font::SMALL, Tone::Accent).flex_none()),
                            ),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap(px(space::XS))
                            .child(badge(dims))
                            .child(badge(fps_badge))
                            .children(duration_badge.map(badge)),
                    )
                    .child(status_line),
            )
    }

    /// Interactive MP4 and GIF format cards.
    fn format_cards(&self, cx: &Context<Self>) -> Stateful<Div> {
        let current = self.options.format;
        row()
            .id("export-format")
            .role(Role::RadioGroup)
            .aria_label("Format")
            .w_full()
            .gap(px(space::S))
            .children(ExportFormat::ALL.map(|format| {
                let selected = current == format;
                let (icon, title, subtitle) = match format {
                    ExportFormat::Mp4 => {
                        (IconName::Film, "MP4 Video", "H.264 · Crisp text & audio")
                    }
                    ExportFormat::Gif => {
                        (IconName::Image, "Animated GIF", "Looping · Share anywhere")
                    }
                };
                base::Button::new(("export-format", format as usize))
                    .role(Role::RadioButton)
                    .aria_toggled(selected.into())
                    .accessibility_label(title)
                    .flex_1()
                    .min_w_0()
                    .p(px(space::M))
                    .rounded(px(radius::LARGE))
                    .border_1()
                    .cursor_pointer()
                    .on_any_mouse_down(|_, w, _| w.prevent_default())
                    .focus_visible(|s| s.border_color(Tone::Accent))
                    .map(|el| {
                        if selected {
                            el.bg(Tone::Selected).border_color(Tone::Accent)
                        } else {
                            el.bg(Tone::Canvas)
                                .border_color(Tone::Border)
                                .hover(|s| s.bg(Tone::Hover).border_color(Tone::BorderStrong))
                        }
                    })
                    .child(
                        row()
                            .w_full()
                            .gap(px(space::M))
                            .child(
                                svg()
                                    .path(icon.path())
                                    .flex_none()
                                    .size(px(size::ICON))
                                    .text_color(if selected {
                                        Tone::Accent
                                    } else {
                                        Tone::TextMuted
                                    }),
                            )
                            .child(
                                col()
                                    .min_w_0()
                                    .flex_1()
                                    .gap(px(space::XXS))
                                    .child(strong(title))
                                    .child(small(subtitle, Tone::TextMuted).truncate()),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(cx, |o| {
                            if o.format != format {
                                o.format = format;
                                // Reset explicit frame rate so each format starts at its
                                // sensible default (take rate for MP4, 15 fps for GIF).
                                o.fps = None;
                            }
                        });
                    }))
            }))
    }
}

/// One setting row inside the export options card.
fn choice_row(name: &'static str, note: impl Into<SharedString>, control: impl IntoElement) -> Div {
    let note_lines = 2. * (font::SMALL * font::LEADING).round();
    row()
        .w_full()
        .gap(px(space::L))
        .justify_between()
        .child(
            col()
                .min_w_0()
                .flex_1()
                .gap(px(space::XXS))
                .child(strong(name))
                .child(small(note.into(), Tone::TextMuted).min_h(px(note_lines))),
        )
        .child(div().w(px(size::EXPORT_CHOICES)).flex_none().child(control))
}

/// What the file will hold. Until the source is probed it is not known whether a
/// microphone was recorded.
fn format_note(format: ExportFormat, take: &TakeSummary) -> &'static str {
    match (format.supports_audio(), take.source, take.audio) {
        (false, ..) => "Looping GIF \u{00b7} silent (no audio track)",
        (true, None, _) => "H.264 video \u{00b7} AAC audio if recorded",
        (true, Some(_), true) => "H.264 video \u{00b7} AAC audio",
        (true, Some(_), false) => "H.264 video \u{00b7} no audio recorded",
    }
}

/// Approximate bytes of the export, once the take's size and length are known. Sound
/// counts only when the format holds it and the take has it.
fn estimated_size(options: &ExportOptions, take: &TakeSummary) -> Option<u64> {
    let plan = options.plan(take.source?, take.take_fps.unwrap_or(30));
    let audio = options.format.supports_audio() && take.audio;
    Some(plan.estimated_bytes(take.kept_duration?, audio))
}

/// The size the export will have: in pixels once the take's size is known, and
/// whether that is the size it was recorded at, since exports are never upscaled.
fn size_note(options: &ExportOptions, source: Option<(u32, u32)>) -> String {
    match source {
        Some(source) => {
            let plan = options.plan(source, 1);
            let pixels = format!("{} \u{00d7} {} px", plan.width, plan.height);
            if (plan.width, plan.height) == source {
                format!("{pixels} \u{00b7} as recorded")
            } else {
                format!("{pixels} \u{00b7} downscaled")
            }
        }
        None => match options.size.bounds() {
            Some((w, h)) => format!("Up to {w} \u{00d7} {h} px"),
            None => "As recorded".to_owned(),
        },
    }
}

/// `take` is the take's frame rate when known.
fn rate_note(options: &ExportOptions, take: Option<u32>) -> &'static str {
    match options.format {
        ExportFormat::Gif => match take.map(|t| options.frame_rate(t)) {
            Some(fps) if fps >= 24 => "Smoother GIF with a noticeably larger file.",
            Some(fps) if fps <= 10 => "Smallest GIF file with lighter motion.",
            _ => "Balanced motion and file size for GIF.",
        },
        ExportFormat::Mp4 => match take {
            Some(take) if options.frame_rate(take) < take => "Fewer frames and a smaller file.",
            _ => "As recorded.",
        },
    }
}

fn quality_note(format: ExportFormat, quality: Quality) -> &'static str {
    match (format, quality) {
        (ExportFormat::Mp4, Quality::Standard) => "Smallest file. Fine text may look soft.",
        (ExportFormat::Mp4, Quality::High) => "Sharp text at a moderate file size.",
        (ExportFormat::Mp4, Quality::Maximum) => "Most detail, largest file, slower export.",
        (ExportFormat::Gif, Quality::Standard) => "128 colours, ordered dither. Smallest GIF.",
        (ExportFormat::Gif, Quality::High) => "256 colours, ordered dither. Crisp UI text.",
        (ExportFormat::Gif, Quality::Maximum) => "256 colours, Floyd-Steinberg. Best gradients.",
    }
}

/// Human-readable approximate file size, e.g. `~840 KB` or `~4.2 MB`.
fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("~{:.1} GB", b / GB)
    } else if b >= MB {
        format!("~{:.1} MB", b / MB)
    } else {
        format!("~{} KB", (b / KB).round().max(1.0) as u64)
    }
}

impl Render for ExportPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let summary = self.take_summary(cx);
        let o = self.options;

        // Only offer resolutions that fit the source without upscaling or duplicating Native.
        let size_control: AnyElement = match summary.source {
            Some(src) => {
                let choices = export_resolutions(src);
                if choices.len() <= 1 {
                    row()
                        .w_full()
                        .h(px(size::SEGMENT + 2. * space::XXS))
                        .px(px(space::M))
                        .justify_center()
                        .rounded(px(radius::CONTROL))
                        .bg(Tone::Surface)
                        .border_1()
                        .border_color(Tone::Border)
                        .child(small("Native only (no upscaling)", Tone::TextMuted))
                        .into_any_element()
                } else {
                    let active = o.effective_size(src);
                    segmented("export-size", "Size")
                        .children(choices.into_iter().map(|r| {
                            segment(("export-size", r as usize), r.label(), active == r).on_click(
                                cx.listener(move |this, _, _, cx| this.change(cx, |o| o.size = r)),
                            )
                        }))
                        .into_any_element()
                }
            }
            None => segmented("export-size", "Size")
                .children(Resolution::ALL.map(|r| {
                    segment(("export-size", r as usize), r.label(), o.size == r).on_click(
                        cx.listener(move |this, _, _, cx| this.change(cx, |o| o.size = r)),
                    )
                }))
                .into_any_element(),
        };

        let rates = segmented("export-rate", "Frame rate").map(|el| match summary.take_fps {
            Some(take) => {
                let active_fps = o.frame_rate(take);
                el.children(export_frame_rates_for(o.format, take).into_iter().map(|f| {
                    segment(
                        ("export-rate", f as usize),
                        format!("{f} fps"),
                        active_fps == f,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(cx, |o| {
                            o.fps = match o.format {
                                ExportFormat::Mp4 => (f < take).then_some(f),
                                ExportFormat::Gif => Some(f),
                            };
                        });
                    }))
                }))
            }
            None => el.child(segment("export-rate-take", "As recorded", true)),
        });

        let quality = segmented("export-quality", "Quality").children(Quality::ALL.map(|q| {
            segment(("export-quality", q as usize), q.label(), o.quality == q)
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |o| o.quality = q)))
        }));

        let controls_card = col()
            .w_full()
            .p(px(space::M))
            .gap(px(space::M))
            .rounded(px(radius::LARGE))
            .bg(Tone::Surface)
            .border_1()
            .border_color(Tone::Border)
            .child(choice_row(
                "Size",
                size_note(&o, summary.source),
                size_control,
            ))
            .child(divider())
            .child(choice_row(
                "Frame rate",
                rate_note(&o, summary.take_fps),
                rates,
            ))
            .child(divider())
            .child(choice_row(
                "Quality",
                quality_note(o.format, o.quality),
                quality,
            ));

        col()
            .w_full()
            .gap(px(space::M))
            .text_color(Tone::Text)
            .child(self.preview_card(&summary))
            .child(self.format_cards(cx))
            .child(controls_card)
            .when_some(self.error.clone(), |el, e| el.child(small(e, Tone::Danger)))
    }
}

#[cfg(test)]
mod tests {
    // Named imports: the parent's glob brings GPUI's own `test` attribute.
    use super::{
        TakeSummary, estimated_size, format_bytes, format_note, quality_note, rate_note, size_note,
    };
    use floe_capture::{ExportFormat, ExportOptions, Quality, Resolution};

    #[test]
    fn the_size_note_gives_pixels_once_the_take_size_is_known() {
        let options = |size| ExportOptions {
            size,
            ..ExportOptions::default()
        };
        let p1080 = options(Resolution::P1080);
        assert_eq!(size_note(&p1080, None), "Up to 1920 \u{00d7} 1080 px");
        assert_eq!(
            size_note(&p1080, Some((2560, 1440))),
            "1920 \u{00d7} 1080 px \u{00b7} downscaled"
        );
        // Never upscaled: a larger box keeps the take's own size.
        assert_eq!(
            size_note(&options(Resolution::P1440), Some((1920, 1080))),
            "1920 \u{00d7} 1080 px \u{00b7} as recorded"
        );
        assert_eq!(size_note(&options(Resolution::Native), None), "As recorded");
    }

    #[test]
    fn only_recorded_sound_counts_towards_the_size() {
        let take = |audio| TakeSummary {
            source: Some((1920, 1080)),
            audio,
            take_fps: Some(30),
            kept_duration: Some(10.),
            preview: None,
        };
        let mp4 = ExportOptions::default();
        let size = |o, audio| estimated_size(o, &take(audio)).unwrap();
        // 160 kbit/s for ten seconds.
        assert_eq!(size(&mp4, true) - size(&mp4, false), 200_000);
        let gif = ExportOptions {
            format: ExportFormat::Gif,
            ..mp4
        };
        assert_eq!(size(&gif, true), size(&gif, false));
        assert_eq!(estimated_size(&mp4, &TakeSummary::default()), None);

        let note = |take| format_note(ExportFormat::Mp4, &take);
        assert!(note(TakeSummary::default()).contains("if recorded"));
        assert!(note(take(true)).ends_with("AAC audio"));
        assert!(note(take(false)).ends_with("no audio recorded"));
    }

    #[test]
    fn only_a_rate_below_the_take_says_it_drops_frames() {
        let at = |fps| ExportOptions {
            fps,
            ..ExportOptions::default()
        };
        assert_eq!(rate_note(&at(None), Some(60)), "As recorded.");
        assert_eq!(rate_note(&at(Some(60)), Some(30)), "As recorded.");
        assert_eq!(rate_note(&at(Some(24)), None), "As recorded.");
        assert_eq!(
            rate_note(&at(Some(30)), Some(60)),
            "Fewer frames and a smaller file."
        );
        let gif = ExportOptions {
            format: ExportFormat::Gif,
            fps: Some(15),
            ..ExportOptions::default()
        };
        assert!(rate_note(&gif, Some(60)).contains("GIF"));
    }

    #[test]
    fn every_quality_says_what_it_trades_for_each_format() {
        for format in ExportFormat::ALL {
            let notes: Vec<_> = Quality::ALL
                .into_iter()
                .map(|q| quality_note(format, q))
                .collect();
            assert!(notes.iter().all(|n| n.ends_with('.')));
            assert_eq!(
                notes.len(),
                notes
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            );
        }
    }

    #[test]
    fn format_bytes_scales_units_cleanly() {
        assert_eq!(format_bytes(512), "~1 KB");
        assert_eq!(format_bytes(500 * 1024), "~500 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024 + 512 * 1024), "~3.5 MB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "~2.0 GB");
    }
}
