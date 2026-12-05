//! The frame and the bar under it. The frame holds one decoded still or a hint for
//! the next step; it is never a fabricated desktop.
use super::*;
use floe_core::Scene;
use gpui::{Animation, AnimationExt as _};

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
        if self.take.is_some() && self.recording().is_none() {
            return well.child(self.frame_view(cx));
        }
        // Without a take, the well says how to start.
        well.when(
            !self.busy() && self.take.is_none() && self.supported && !self.unreadable,
            |el| el.child(key_hint("r", "to record")),
        )
    }

    /// The selected take's frame. Until its still is read, a placeholder drawn at once
    /// stands in: the look's backdrop with a softly pulsing panel where the screen
    /// will be, placed by the export's own padding and corner rules, so the still
    /// lands on it without a jump and fades in over it. The placeholder shows no
    /// picture: a thumbnail would show the wrong moment and no zoom, and the still
    /// would then replace one picture with another. The still is drawn one image pixel
    /// per screen pixel: it is composed for the frame area, and scaling it again on
    /// screen, even by a percent, blurs text.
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
        let (w, h) = match &self.review {
            Some(frame) => {
                let p = frame.image.size(0);
                (p.width.0 as f32 / scale, p.height.0 as f32 / scale)
            }
            None => {
                let aspect = take
                    .and_then(|t| t.size)
                    .map(|(w, h)| w as f32 / h.max(1) as f32)
                    .or_else(|| {
                        thumb.as_ref().map(|i| {
                            let p = i.size(0);
                            p.width.0 as f32 / p.height.0.max(1) as f32
                        })
                    })
                    .unwrap_or(16. / 9.);
                let area = (
                    self.still_size.0 as f32 / scale,
                    self.still_size.1 as f32 / scale,
                );
                let w = area.0.min(area.1 * aspect);
                (w, w / aspect)
            }
        };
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
                .child(img(frame.image.clone()).size_full())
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

    /// Export, at the right end of the top bar while a take is selected. While
    /// exporting, the button keeps its place, size and corners and fills with
    /// progress like a bar, with a quiet Cancel beside it.
    pub(super) fn export_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        self.selected()?;
        if let Some(watch) = &self.export_watch {
            let fraction = watch.progress().fraction().clamp(0., 1.);
            let label = watch.short();
            let meter = div()
                .id("export-progress")
                .role(Role::ProgressIndicator)
                .aria_label(watch.summary())
                .relative()
                .w(px(size::ACTION))
                .h(px(size::ACTION_BAR))
                .flex_none()
                .rounded(px(radius::CONTROL))
                .bg(Tone::AccentSubtle)
                .child(row().relative().size_full().justify_center().child(mono(
                    label.clone(),
                    font::SMALL,
                    Tone::Text,
                )))
                .child(progress_fill(fraction, label));
            let cancel = shortcut(
                "export-cancel-tip",
                "Stop the export. Nothing is saved.",
                Some("escape"),
                Button::new("export-cancel")
                    .ghost()
                    .label("Cancel")
                    .track_focus(&self.export_focus)
                    .disabled(watch.cancelling())
                    .on_click(cx.listener(|s, _, _, cx| s.cancel_export(cx))),
            );
            return Some(
                row()
                    .id("export")
                    .gap(px(space::XS))
                    .child(meter)
                    .child(cancel),
            );
        }
        Some(shortcut(
            "export-tip",
            "Export a new MP4. The take is not changed.",
            Some("e"),
            Button::new("export")
                .primary()
                .label("Export MP4")
                .w(px(size::ACTION))
                .track_focus(&self.export_focus)
                .disabled(self.recording().is_some())
                .on_click(cx.listener(|s, _, _, cx| s.render_take(cx))),
        ))
    }
}

/// The done part of the Export button: a solid accent fill from the left edge,
/// shaped by the button's own corners, with the label redrawn on it in the
/// on-accent colour. The fill clips that copy of the label, so each half of the
/// text stays readable on its own background.
fn progress_fill(fraction: f32, label: String) -> Div {
    let full = size::ACTION;
    let r = radius::CONTROL;
    let (width, left, right) = fill_shape(fraction, full, r);
    div()
        .absolute()
        .top_0()
        .left_0()
        .bottom_0()
        .w(px(width))
        .overflow_hidden()
        .bg(Tone::Accent)
        .rounded_tl(px(left))
        .rounded_bl(px(left))
        .rounded_tr(px(right))
        .rounded_br(px(right))
        .child(
            row()
                .absolute()
                .top_0()
                .left_0()
                .w(px(full))
                .h_full()
                .justify_center()
                .child(mono(label, font::SMALL, Tone::OnAccent)),
        )
}

/// Width and corner radii of a fill that is `fraction` of a `full`-wide button
/// with corner radius `r`. The left corners follow the button's; the right
/// corners stay square until the fill reaches the button's own right corners,
/// then round with them, so the full fill is exactly the button's shape.
fn fill_shape(fraction: f32, full: f32, r: f32) -> (f32, f32, f32) {
    let width = (fraction.clamp(0., 1.) * full).round();
    let half = width / 2.;
    let left = r.min(half);
    let right = (r - (full - width)).clamp(0., r).min(half);
    (width, left, right)
}

#[cfg(test)]
mod fill_tests {
    use super::fill_shape;

    #[test]
    fn empty_fill_has_no_width() {
        assert_eq!(fill_shape(0., 112., 6.), (0., 0., 0.));
    }

    #[test]
    fn a_partial_fill_rounds_only_its_left_corners() {
        assert_eq!(fill_shape(0.5, 112., 6.), (56., 6., 0.));
    }

    #[test]
    fn a_full_fill_is_the_button_shape() {
        assert_eq!(fill_shape(1., 112., 6.), (112., 6., 6.));
    }

    #[test]
    fn the_right_corners_round_in_the_last_radius() {
        let (_, _, right) = fill_shape(109. / 112., 112., 6.);
        assert_eq!(right, 3.);
    }

    #[test]
    fn a_tiny_fill_never_has_corners_wider_than_itself() {
        let (width, left, right) = fill_shape(4. / 112., 112., 6.);
        assert_eq!((width, left, right), (4., 2., 0.));
    }
}
