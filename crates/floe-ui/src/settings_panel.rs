//! The one settings screen. Every change is saved at once and applies to the next
//! recording; there is no separate apply step. Exports have their own options, in the
//! export dialog.
use super::*;
use crate::components::{Button, Kind, Switch};
use floe_capture::{FRAME_RATES, Quality, Resolution};
use gpui::component::{
    IndexPath,
    select::{Select, SelectEvent, SelectState},
};

type Choice = Entity<SelectState<Vec<&'static str>>>;

const AUTOMATIC: &str = if cfg!(target_os = "linux") {
    "Entire desktop (automatic)"
} else {
    "Primary (automatic)"
};

const FPS_LABELS: [&str; 4] = ["15 fps", "24 fps", "30 fps", "60 fps"];
const RESOLUTION_LABELS: [&str; 4] = ["Up to 720p", "Up to 1080p", "Up to 1440p", "Native size"];
const QUALITY_LABELS: [&str; 3] = ["Standard", "High", "Maximum"];

pub(super) struct SettingsPanel {
    studio: WeakEntity<Studio>,
    settings: Settings,
    monitor: Entity<SelectState<Vec<String>>>,
    resolution: Choice,
    fps: Choice,
    quality: Choice,
    encoder: Choice,
}

fn position<T: PartialEq>(all: &[T], value: &T) -> Option<IndexPath> {
    all.iter().position(|v| v == value).map(IndexPath::new)
}

impl SettingsPanel {
    pub(super) fn new(
        studio: WeakEntity<Studio>,
        settings: Settings,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(entity) = studio.upgrade() {
            cx.observe(&entity, |_, _, cx| cx.notify()).detach();
        }
        let choice = |labels: &[&'static str], selected, w: &mut Window, cx: &mut Context<Self>| {
            let labels = labels.to_vec();
            cx.new(|cx| SelectState::new(labels, selected, w, cx))
        };
        let monitor = cx.new(|cx| SelectState::new(vec![AUTOMATIC.to_owned()], None, w, cx));
        // Enumerating displays may contact the X server. Never block the window.
        let list = cx
            .background_executor()
            .spawn(async { floe_capture::monitors() });
        cx.spawn_in(w, async move |this, cx| {
            let mut names = vec![AUTOMATIC.to_owned()];
            names.extend(
                list.await
                    .into_iter()
                    .map(|m| m.name)
                    .filter(|name| !cfg!(target_os = "linux") || name != "Entire desktop"),
            );
            let _ = this.update_in(cx, |this, w, cx| {
                let selected = this
                    .settings
                    .monitor
                    .as_ref()
                    .map_or(Some(0), |name| names.iter().position(|n| n == name));
                this.monitor.update(cx, |state, cx| {
                    state.set_items(names, w, cx);
                    state.set_selected_index(selected.map(IndexPath::new), w, cx);
                });
            });
        })
        .detach();
        cx.subscribe_in(
            &monitor,
            w,
            |this, _, e: &SelectEvent<Vec<String>>, _, cx| {
                let SelectEvent::Confirm(Some(name)) = e else {
                    return;
                };
                this.change(cx, |s| {
                    s.monitor = (name != AUTOMATIC).then(|| name.clone())
                });
            },
        )
        .detach();
        let resolution = choice(
            &RESOLUTION_LABELS,
            position(&Resolution::ALL, &settings.resolution),
            w,
            cx,
        );
        let fps = choice(&FPS_LABELS, position(&FRAME_RATES, &settings.fps), w, cx);
        let quality = choice(
            &QUALITY_LABELS,
            position(&Quality::ALL, &settings.quality),
            w,
            cx,
        );
        let encoder = choice(
            &["Auto", "CPU"],
            Some(IndexPath::new(usize::from(settings.cpu_encoder))),
            w,
            cx,
        );
        cx.subscribe_in(&encoder, w, |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(Some(label)) = e else {
                return;
            };
            this.change(cx, |s| s.cpu_encoder = *label == "CPU");
        })
        .detach();
        let pick = |labels: &'static [&'static str], value: &Option<&'static str>| {
            value.and_then(|v| labels.iter().position(|l| *l == v))
        };
        cx.subscribe_in(&resolution, w, move |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(value) = e;
            if let Some(i) = pick(&RESOLUTION_LABELS, value) {
                this.change(cx, |s| s.resolution = Resolution::ALL[i]);
            }
        })
        .detach();
        cx.subscribe_in(&fps, w, move |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(value) = e;
            if let Some(i) = pick(&FPS_LABELS, value) {
                this.change(cx, |s| s.fps = FRAME_RATES[i]);
            }
        })
        .detach();
        cx.subscribe_in(&quality, w, move |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(value) = e;
            if let Some(i) = pick(&QUALITY_LABELS, value) {
                this.change(cx, |s| s.quality = Quality::ALL[i]);
            }
        })
        .detach();
        Self {
            studio,
            monitor,
            settings,
            resolution,
            fps,
            quality,
            encoder,
        }
    }

    /// Apply changes immediately; the studio owns the write even after dismissal.
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Settings)) {
        let mut next = self.settings.clone();
        edit(&mut next);
        if next == self.settings {
            return;
        }
        self.settings = next.clone();
        let _ = self
            .studio
            .update(cx, |studio, cx| studio.apply_settings(next, cx));
        cx.notify();
    }

    fn choose_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use folder".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |s| s.library = Some(folder));
                });
            }
        })
        .detach();
    }

    fn folder_label(&self) -> String {
        match self.settings.library() {
            Ok(p) => p.display().to_string(),
            Err(e) => e.to_string(),
        }
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env_library = std::env::var_os("FLOE_LIBRARY").is_some();
        let folder = col()
            .w_full()
            .gap(px(space::S))
            .child(strong("Folder for new projects"))
            .child(mono(self.folder_label(), font::SMALL, Tone::TextMuted).truncate())
            .child(if env_library {
                small(
                    "Set by the FLOE_LIBRARY environment variable.",
                    Tone::TextMuted,
                )
            } else {
                row()
                    .gap(px(space::S))
                    .child(
                        Button::new("choose-folder", Kind::Secondary, "Choose…")
                            .on_click(cx.listener(|this, _, w, cx| this.choose_folder(w, cx))),
                    )
                    .child(
                        Button::new("default-folder", Kind::Ghost, "Use default")
                            .disabled(self.settings.library.is_none())
                            .on_click(
                                cx.listener(|this, _, _, cx| this.change(cx, |s| s.library = None)),
                            ),
                    )
            });
        col()
            .w_full()
            .gap(px(space::L))
            .text_color(Tone::Text)
            .child(setting_row(
                "Resolution",
                Some("For recording. Exports choose their own."),
                Select::new(&self.resolution)
                    .id("resolution")
                    .accessibility_label("Resolution"),
            ))
            .child(setting_row(
                "Frame rate",
                Some("For recording. Exports can use fewer."),
                Select::new(&self.fps)
                    .id("fps")
                    .accessibility_label("Frame rate"),
            ))
            .child(setting_row(
                "Quality",
                Some("For recording. Exports choose their own."),
                Select::new(&self.quality)
                    .id("quality")
                    .accessibility_label("Quality"),
            ))
            .child(setting_row(
                    "Encoder",
                    Some(
                        "For recording. Auto uses the GPU when it works; CPU uses x264. Exports always use x264.",
                    ),
                    Select::new(&self.encoder)
                        .id("encoder")
                        .accessibility_label("Encoder"),
                ))
                .child(setting_row(
                    "Monitor",
                    None,
                    Select::new(&self.monitor)
                        .id("monitor")
                        .accessibility_label("Capture monitor"),
                ))
            .when(cfg!(windows), |el| {
                el.child(setting_row(
                    "Use GDI capture",
                    Some("Skip Desktop Duplication for this display."),
                    end(
                        Switch::new("force-gdi", "Use GDI capture", self.settings.force_gdi)
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                this.change(cx, |s| s.force_gdi = *on)
                            })),
                    ),
                ))
            })
            .child(setting_row(
                "Microphone",
                Some("Record the default microphone with the screen."),
                end(
                    Switch::new("microphone", "Record microphone", self.settings.microphone)
                        .on_change(cx.listener(|this, on: &bool, _, cx| {
                            let on = *on;
                            this.change(cx, |s| s.microphone = on)
                        })),
                ),
            ))
            .child(folder)
            .when_some(self.studio.upgrade().and_then(|s| s.read(cx).settings_error.clone()), |el, e| el.child(small(e, Tone::Danger)))
    }
}
