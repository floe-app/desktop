//! A real scene backdrop around a clearly labeled sample card. A take preview
//! replaces the entire sample, including the illustration, with decoded pixels.
use super::*;

/// A small original piece of scale-reference artwork: two separated ice plates.
/// Painted in logical coordinates rather than rasterizing a second UI texture.
fn specimen() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, (), window, _| {
            let mut facet = |color, points: &[(f32, f32)]| {
                let mut b = PathBuilder::fill();
                for (i, &(x, y)) in points.iter().enumerate() {
                    let p = bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
                    if i == 0 { b.move_to(p) } else { b.line_to(p) }
                }
                b.close();
                if let Ok(p) = b.build() {
                    window.paint_path(p, rgb(color));
                }
            };
            // Bottom plate, its long shoreline in shade.
            facet(
                0x23404c,
                &[
                    (0.03, 0.67),
                    (0.46, 0.37),
                    (0.86, 0.46),
                    (0.99, 0.57),
                    (0.57, 0.88),
                    (0.26, 0.83),
                ],
            );
            facet(
                0x456777,
                &[
                    (0.03, 0.67),
                    (0.26, 0.74),
                    (0.56, 0.80),
                    (0.57, 0.88),
                    (0.26, 0.83),
                    (0.03, 0.72),
                ],
            );
            facet(
                0x577d88,
                &[
                    (0.03, 0.67),
                    (0.46, 0.37),
                    (0.86, 0.46),
                    (0.99, 0.51),
                    (0.56, 0.80),
                    (0.26, 0.74),
                ],
            );
            // Middle plate with a narrow lit edge facing the viewer.
            facet(
                0x426671,
                &[
                    (0.06, 0.56),
                    (0.52, 0.29),
                    (0.95, 0.41),
                    (0.93, 0.49),
                    (0.54, 0.74),
                    (0.14, 0.65),
                ],
            );
            facet(
                0x829fa7,
                &[
                    (0.06, 0.56),
                    (0.52, 0.25),
                    (0.82, 0.31),
                    (0.95, 0.37),
                    (0.94, 0.43),
                    (0.53, 0.67),
                    (0.14, 0.60),
                ],
            );
            // Top plate: asymmetric footprint and two folds, not a stock cube.
            facet(
                0x53808a,
                &[
                    (0.10, 0.40),
                    (0.51, 0.11),
                    (0.93, 0.27),
                    (0.90, 0.38),
                    (0.54, 0.61),
                    (0.21, 0.53),
                ],
            );
            facet(
                0x9bbabf,
                &[
                    (0.10, 0.40),
                    (0.23, 0.46),
                    (0.53, 0.52),
                    (0.54, 0.61),
                    (0.21, 0.53),
                ],
            );
            facet(
                0xc2dcd9,
                &[
                    (0.10, 0.40),
                    (0.24, 0.27),
                    (0.49, 0.10),
                    (0.80, 0.17),
                    (0.93, 0.24),
                    (0.90, 0.30),
                    (0.53, 0.52),
                    (0.23, 0.46),
                ],
            );
            facet(
                0xe2ede6,
                &[
                    (0.10, 0.40),
                    (0.24, 0.27),
                    (0.49, 0.10),
                    (0.48, 0.26),
                    (0.23, 0.46),
                ],
            );
            facet(
                0xafd1cf,
                &[
                    (0.48, 0.26),
                    (0.49, 0.10),
                    (0.80, 0.17),
                    (0.93, 0.24),
                    (0.90, 0.30),
                    (0.53, 0.52),
                ],
            );
        },
    )
    .size_full()
}

impl Studio {
    fn guide(&mut self, width: f32, height: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = &self.presets[self.selected];
        if self.poster.as_ref().map(|(scene, _)| *scene) != Some(self.selected) {
            if let Some((_, old)) = self.poster.take() {
                cx.drop_image(old, Some(w));
            }
            // The sample is always 16:9. Resizing a window scales the cached
            // artwork; it does not generate a new backdrop for each drag event.
            self.poster = Some((self.selected, design::image(&p.scene, 960, 540)));
        }
        let backdrop = self.poster.as_ref().unwrap().1.clone();
        let pad_y = p.scene.padding.clamp(0., Scene::MAX_PADDING) * height;
        let card_h = (height - 2. * pad_y).max(1.);
        let card_w = width * card_h / height;
        let inner = (card_w * 0.065).clamp(12., 36.);
        let piece_w = card_w * 0.43;
        let piece_h = (piece_w * 0.85).min(card_h * 0.85);
        let card = div()
            .relative()
            .flex()
            .flex_col()
            .justify_center()
            .w(px(card_w))
            .h(px(card_h))
            .rounded(px(card_h * p.scene.corner_radius))
            .bg(rgb(0x192630))
            .when(p.scene.shadow > 0., |el| el.shadow_md())
            .child(
                div()
                    .absolute()
                    .right(px(inner * 0.72))
                    .top(px((card_h - piece_h) * 0.5))
                    .w(px(piece_w))
                    .h(px(piece_h))
                    .child(specimen()),
            )
            .child(
                col()
                    .pl(px(inner))
                    .w(px(card_w * 0.53))
                    .gap(px(7.))
                    .child(
                        row()
                            .gap(px(7.))
                            .child(div().w(px(16.)).h(px(1.)).bg(rgb(ACCENT)))
                            .child(mono(
                                format!("SCENE  {:02}", self.selected + 1),
                                10.,
                                ACCENT,
                            )),
                    )
                    .child(text(
                        p.name,
                        (card_w * 0.071).clamp(23., 43.),
                        0xf0f2eb,
                        FontWeight::MEDIUM,
                    )),
            );
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .child(img(backdrop).absolute().inset_0().size_full())
            .child(card)
    }
    fn monitor(&mut self, l: layout::Layout, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let well = row()
            .justify_center()
            .w_full()
            .h(px(l.stage_h))
            .bg(rgb(WELL));
        let (surface, mode, datum) = if let Some(frame) = self.current_review() {
            (
                well.child(
                    img(frame.image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
                "Recorded frame",
                format!("{:.2} s", frame.time),
            )
        } else {
            let height = (l.stage_h - 26.).min((l.main - 28.) * 9. / 16.).max(1.);
            (
                well.child(self.guide(height * 16. / 9., height, w, cx)),
                "Framing guide",
                "16:9 sample".into(),
            )
        };
        panel().child(surface).child(rule()).child(
            row()
                .h(px(32.))
                .px(px(12.))
                .justify_between()
                .child(
                    row()
                        .gap(px(7.))
                        .child(icon(Icon::Frame, 14., QUIET))
                        .child(text(mode, 12., MUTED, FontWeight::MEDIUM)),
                )
                .child(mono(datum, 10., MUTED)),
        )
    }
    fn scene_picker(&self, width: f32, cx: &Context<Self>) -> Div {
        let locked = self.busy();
        let gap = 6.;
        let tw = layout::tile_width(width, self.presets.len(), gap);
        let mut wrap = row().w_full().flex_wrap().gap(px(gap));
        for (i, p) in self.presets.iter().enumerate() {
            let active = self.selected == i;
            let art = div()
                .relative()
                .w_full()
                .h(px(32.))
                .overflow_hidden()
                .child(
                    img(self.thumbs[i].clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                .when(active, |a| {
                    a.child(
                        row()
                            .absolute()
                            .right(px(3.))
                            .top(px(3.))
                            .size(px(16.))
                            .rounded_full()
                            .justify_center()
                            .bg(rgb(ACCENT))
                            .child(icon(Icon::Check, 11., ON_ACCENT)),
                    )
                });
            let tile = col()
                .w(px(tw))
                .flex_none()
                .rounded(px(6.))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(if active { ACCENT } else { LINE }))
                .bg(rgb(if active { TINT } else { PANEL }))
                .child(art)
                .child(row().w_full().h(px(25.)).justify_center().child(text(
                    p.name,
                    11.,
                    if active { ACCENT } else { TEXT },
                    FontWeight::MEDIUM,
                )));
            let el = if locked {
                tile.into_any_element()
            } else {
                tile.id(("scene", i))
                    .focusable()
                    .tab_stop(true)
                    .role(Role::RadioButton)
                    .aria_label(format!("{} scene", p.name))
                    .aria_toggled(if active {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgb(MUTED)))
                    .active(|s| s.bg(rgb(WELL)))
                    .focus_visible(|s| s.border_color(rgb(TEXT)))
                    .on_click(cx.listener(move |s, _, _, cx| s.select(i, cx)))
                    .into_any_element()
            };
            wrap = wrap.child(el);
        }
        col()
            .gap(px(9.))
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap(px(7.))
                            .child(icon(Icon::Layers, 16., MUTED))
                            .child(label("Scene collection")),
                    )
                    .child(mono(
                        format!("{:02} PRESETS", self.presets.len()),
                        10.,
                        MUTED,
                    )),
            )
            .child(wrap)
    }
    pub(super) fn studio_view(
        &mut self,
        l: layout::Layout,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        col()
            .gap(px(14.))
            .w(px(l.main))
            .flex_none()
            .child(
                row()
                    .justify_between()
                    .child(title("Scene preview"))
                    .child(self.review_button(cx)),
            )
            .child(self.monitor(l, w, cx))
            .child(self.scene_picker(l.main, cx))
    }
}
