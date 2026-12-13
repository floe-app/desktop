//! The frame and the bar under it. The frame holds one decoded still or a hint for
//! the next step; it is never a fabricated desktop.
use super::*;
use floe_core::Scene;
use gpui::{Animation, AnimationExt as _, ObjectFit, RenderImage};

impl Studio {
    pub(super) fn canvas(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        // Reports the well's laid-out size, so the still is composed for exactly the
        // room it is drawn in.
        let this = cx.entity().downgrade();
        let probe = gpui::canvas(
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let (w, h): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
                this.update(cx, |s, cx| s.fit_still(w, h, scale, cx)).ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let well = col()
            .relative()
            .child(probe)
            .w_full()
            .items_center()
            .justify_center()
            // The composed frame brings its own backdrop; the well only shows behind
            // hints, so a frame never sits in black bars.
            .when(self.take.is_none(), |el| el.bg(Tone::Canvas))
            .rounded(px(radius::LARGE))
            .overflow_hidden()
            .map(|el| {
                if l.wide {
                    el.flex_1().min_h(px(size::CANVAS_MIN))
                } else {
                    el.h(px(l.canvas_h)).flex_none()
                }
            });
        // While recording, the well says how to stop and what is being recorded. No
        // frame of the take open before stays: it would read as the one recording.
        if let Some(phase) = self.phase() {
            return well.child(self.recording_hint(phase));
        }
        // A missing requirement is explained where its absence shows: in place of a
        // frame that cannot be read, or of the hint to record.
        if let Some(problem) = self.problem_in_frame() {
            return well.child(self.problem_view(problem, cx));
        }
        if self.take.is_some() {
            return well.child(self.frame_view(cx));
        }
        // Without a take, the well says how to start, once FFmpeg is known to work.
        well.when(
            !self.busy() && self.tools_checked && !self.unreadable,
            |el| el.child(key_hint("r", "to record")),
        )
    }

    /// The selected take's frame is on screen, so messages sit inside it.
    pub(super) fn shows_frame(&self) -> bool {
        self.take.is_some() && self.phase().is_none() && self.problem_in_frame().is_none()
    }

    /// The well while recording: the key that ends it, and under it what the take
    /// will hold. Drawn once per phase and never animated, so the window keeps still
    /// in the recording. Saving keeps the key line's room, so the facts don't move
    /// when the key no longer applies.
    fn recording_hint(&self, phase: Phase) -> Div {
        let key = match phase {
            Phase::Starting => key_hint("r", "to cancel"),
            Phase::Recording | Phase::Saving => key_hint("r", "to stop"),
        };
        col()
            .items_center()
            .gap(px(space::S))
            .child(key.when(phase == Phase::Saving, |el| el.invisible()))
            .child(small(recording_facts(&self.settings), Tone::TextMuted))
    }

    /// The selected take's frame. Until its still is read, a placeholder drawn at once
    /// stands in: the look's backdrop with a softly pulsing panel where the screen
    /// will be, placed by the export's own padding and corner rules, so the still
    /// lands on it without a jump and fades in over it. The placeholder shows no
    /// picture: a thumbnail would show the wrong moment and no zoom, and the still
    /// would then replace one picture with another. The still is drawn one image pixel
    /// per screen pixel: it is composed for the frame area, and scaling it again on
    /// screen, even by a percent, blurs text. Only while the area changes, as when the
    /// take list opens, does the last still stretch to the new frame until its
    /// successor lands; see [`frame_size`].
    fn frame_view(&self, cx: &Context<Self>) -> Stateful<Div> {
        let scale = self.still_scale.max(0.5);
        let take = self.selected();
        let thumb = take.and_then(|t| t.thumb.clone());
        // Animations restart for another take, not for every still of the same one.
        let key = self.take.as_ref().map_or(0, |p| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(p, &mut h);
            std::hash::Hasher::finish(&h) as usize
        });
        let pixels = |i: &RenderImage| {
            let p = i.size(0);
            (p.width.0.max(1) as u32, p.height.0.max(1) as u32)
        };
        let source = take.and_then(|t| t.size);
        // Until the source's size is known, the thumbnail lends the frame its shape.
        let aspect = thumb.as_deref().map(|i| {
            let (w, h) = pixels(i);
            w as f32 / h as f32
        });
        let shown = self
            .review
            .as_ref()
            .map(|frame| (pixels(&frame.image), frame.area));
        let (w, h) = frame_size(self.still_size, scale, source, aspect, shown);
        // The export's FrameLayout: padding as a share of the short side, the inner
        // frame fitted to the output's shape and centred, corners as a share of the
        // inner frame's short side.
        let scene = self.scene();
        let pad = (scene.padding.clamp(0., Scene::MAX_PADDING) * w.min(h)).round();
        let (aw, ah) = ((w - 2. * pad).max(1.), (h - 2. * pad).max(1.));
        let (iw, ih) = if aw / ah > w / h {
            (ah * w / h, ah)
        } else {
            (aw, aw * h / w)
        };
        let corner = scene.corner_radius.clamp(0., Scene::MAX_CORNER_RADIUS) * iw.min(ih);
        let placeholder = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .map(|el| match look::fill_of(&scene.background) {
                Some(fill) => el.bg(fill),
                None => el.bg(Tone::Canvas),
            })
            .child(
                div()
                    .absolute()
                    .left(px((w - iw) / 2.))
                    .top(px((h - ih) / 2.))
                    .w(px(iw))
                    .h(px(ih))
                    .rounded(px(corner))
                    .bg(Tone::Raised)
                    // A slow pulse says the frame is on its way without anything
                    // that moves across it.
                    .with_animation(
                        ("still-wait", key),
                        Animation::new(std::time::Duration::from_millis(1400)).repeat(),
                        |el, t| el.opacity(0.45 + 0.55 * (1. - (2. * t - 1.).abs())),
                    ),
            );
        let still = self.review.as_ref().map(|frame| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                // Fill, not the default Contain: a still read for the area before a
                // layout change has the frame's shape, and must not leave a sliver of
                // placeholder showing beside it while it stands in.
                .child(
                    img(frame.image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
                .with_animation(
                    ("still-in", key),
                    Animation::new(std::time::Duration::from_millis(150)),
                    |el, t| el.opacity(t),
                )
        });
        let label = match &self.review {
            Some(frame) => format!("Frame at {}", playhead::timecode(frame.time)),
            None => "Reading the frame".to_string(),
        };
        div()
            .id("frame")
            .role(Role::Image)
            .aria_label(label)
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .max_w_full()
            .max_h_full()
            .child(placeholder)
            .children(still)
            // Messages sit inside the frame, clear of its bottom edge.
            .children(self.toast_layer(space::L, cx))
    }

    /// Show the MP4 in its folder, or the take's source before any export. Beside the
    /// take's name in the top bar.
    pub(super) fn show_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        self.selected()?;
        if self.recording().is_some() {
            return None;
        }
        let (tip, label) = if self.output.is_some() {
            ("Show the MP4 in its folder", "Show MP4")
        } else {
            ("Show the source in its folder", "Show source")
        };
        Some(shortcut(
            "show-tip",
            tip,
            None,
            Button::new("show")
                .ghost()
                .icon(IconName::FolderOpen)
                .accessibility_label(label)
                .track_focus(&self.show_focus)
                .disabled(self.busy())
                .on_click(cx.listener(|s, _, _, cx| s.reveal(cx))),
        ))
    }

    /// Export, at the right end of the top bar while a take is selected. It opens the
    /// export dialog. While exporting, the same button keeps its place, size and look
    /// and becomes Cancel; progress is in a toast over the frame.
    pub(super) fn export_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        self.selected()?;
        let exporting = self.export_watch.is_some();
        Some(shortcut(
            "export-tip",
            if exporting {
                "Stop the export. Nothing is saved."
            } else {
                "Export a new video. The take is not changed."
            },
            Some(if exporting { "escape" } else { "e" }),
            Button::new("export")
                .primary()
                .when(!exporting, |b| b.icon(IconName::Upload))
                .label(if exporting { "Cancel" } else { "Export" })
                .accessibility_label(if exporting {
                    "Cancel the export"
                } else {
                    "Export…"
                })
                .w(px(size::ACTION))
                .track_focus(&self.export_focus)
                .disabled(
                    self.recording().is_some()
                        || self.export_problem().is_some()
                        || self.export_watch.as_ref().is_some_and(|w| w.cancelling()),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    if s.exporting() {
                        s.cancel_export(cx)
                    } else {
                        s.open_export(w, cx)
                    }
                })),
        ))
    }
}

/// What a recording under way will hold, from the settings it started with: its size
/// limit, frame rate and whether the microphone is in it. Nothing else in the window
/// says so while it runs, and Settings stays closed until it ends.
pub(super) fn recording_facts(settings: &Settings) -> String {
    let size = match settings.resolution {
        floe_capture::Resolution::Native => "Native resolution",
        other => other.label(),
    };
    let microphone = if settings.microphone {
        "Microphone on"
    } else {
        "Microphone off"
    };
    format!("{size} \u{00b7} {} fps \u{00b7} {microphone}", settings.fps)
}

/// The frame's size in logical pixels, for a frame area of `area` physical pixels at
/// `scale`. `source` is the take's size in pixels once probed, `aspect` a stand-in for
/// its shape until then (the thumbnail's), and `still` the still on screen with its
/// size and the area it was composed for, both in physical pixels.
///
/// A still composed for this very area keeps its own size, one image pixel per screen
/// pixel. Anything else gets the box export's `output_size` would give the source in
/// this area: the largest of the source's shape that fits, never larger than the
/// source. That covers the placeholder, and a still read for the area before the
/// layout changed, as when the take list opens: sized by its own pixels it would sit
/// in a box of the old area's size, cut by the frame and showing the placeholder
/// around it, until the still for the new area lands.
pub(super) fn frame_size(
    area: (u32, u32),
    scale: f32,
    source: Option<(u32, u32)>,
    aspect: Option<f32>,
    still: Option<((u32, u32), (u32, u32))>,
) -> (f32, f32) {
    let (area_w, area_h) = (area.0 as f32, area.1 as f32);
    let (w, h) = match (still, source) {
        (Some((size, composed_for)), _) if composed_for == area => (size.0 as f32, size.1 as f32),
        (_, Some((w, h))) => {
            let (w, h) = (w.max(1) as f32, h.max(1) as f32);
            let ratio = (area_w / w).min(area_h / h).min(1.);
            (w * ratio, h * ratio)
        }
        // The source's size is not known: only its shape is, from the still on
        // screen or the thumbnail, else 16:9 is assumed.
        (still, None) => {
            let aspect = still
                .map(|((w, h), _)| w.max(1) as f32 / h.max(1) as f32)
                .or(aspect)
                .filter(|a| a.is_finite() && *a > 0.)
                .unwrap_or(16. / 9.);
            let w = area_w.min(area_h * aspect);
            (w, w / aspect)
        }
    };
    (w / scale, h / scale)
}

#[cfg(test)]
mod tests {
    use super::{frame_size, recording_facts};
    use floe_capture::{Resolution, Settings};

    #[test]
    fn a_recording_names_its_size_rate_and_microphone() {
        let mut settings = Settings::default();
        assert_eq!(
            recording_facts(&settings),
            "1080p \u{00b7} 30 fps \u{00b7} Microphone off"
        );
        settings.resolution = Resolution::Native;
        settings.fps = 60;
        settings.microphone = true;
        assert_eq!(
            recording_facts(&settings),
            "Native resolution \u{00b7} 60 fps \u{00b7} Microphone on"
        );
    }

    #[test]
    fn a_still_composed_for_the_area_keeps_its_own_size() {
        let area = (1520, 960);
        assert_eq!(
            frame_size(
                area,
                2.,
                Some((2560, 1600)),
                None,
                Some(((1520, 950), area))
            ),
            (760., 475.)
        );
    }

    #[test]
    fn a_still_for_an_earlier_area_takes_the_new_area_s_box() {
        // The take list opens: the still on screen was composed for the wider area
        // the frame had without it, and the new one is not read yet.
        let (before, after) = ((1008, 528), (752, 528));
        let source = (1920, 1200);
        let stale = Some(((844, 528), before));
        let (w, h) = frame_size(after, 1., Some(source), None, stale);
        assert!(w <= after.0 as f32 && h <= after.1 as f32, "{w}×{h}");
        assert_eq!((w, h), frame_size(after, 1., Some(source), None, None));
        assert!((w / h - 1.6).abs() < 1e-4, "keeps the source's shape");
    }

    #[test]
    fn without_the_source_size_a_still_lends_its_shape() {
        let (w, h) = frame_size(
            (752, 528),
            1.,
            None,
            Some(2.),
            Some(((844, 528), (1008, 528))),
        );
        assert!((w / h - 844. / 528.).abs() < 1e-4 && w <= 752.);
    }

    #[test]
    fn the_frame_never_grows_past_the_source() {
        assert_eq!(
            frame_size((1520, 960), 1., Some((640, 400)), None, None),
            (640., 400.)
        );
        // At 2× the source's pixels are half as many points.
        assert_eq!(
            frame_size((1520, 960), 2., Some((640, 400)), None, None),
            (320., 200.)
        );
    }

    #[test]
    fn a_thumbnail_lends_its_shape_but_not_its_size() {
        let (w, h) = frame_size((1520, 960), 1., None, Some(1.6), None);
        assert_eq!((w, h), (1520., 950.));
    }

    #[test]
    fn with_nothing_known_the_frame_is_16_9() {
        assert_eq!(frame_size((1600, 1600), 2., None, None, None), (800., 450.));
    }
}
