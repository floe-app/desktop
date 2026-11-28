//! All dimensions are logical pixels. A short viewport scrolls the work area,
//! never the record command. Center the work area on an ultrawide display.
#[derive(Debug, Clone, Copy)]
pub(super) struct Layout {
    pub pad: f32,
    pub content: f32,
    pub main: f32,
    pub inspector: f32,
    pub gap: f32,
    pub stacked: bool,
    pub stage_h: f32,
}
impl Layout {
    pub fn new(width: f32, height: f32) -> Self {
        let stacked = width < 856.;
        let pad = if stacked { 16. } else { 24. };
        let content = (width - 2. * pad).clamp(1., 1480.);
        let gap = if stacked { 18. } else { 24. };
        let inspector = if stacked {
            content
        } else {
            (content * 0.29).clamp(256., 336.)
        };
        let main = if stacked {
            content
        } else {
            content - inspector - gap
        };
        let stage_h = ((main - 28.) * 9. / 16. + 28.).min((height - 348.).clamp(210., 540.));
        Self {
            pad,
            content,
            main,
            inspector,
            gap,
            stacked,
            stage_h,
        }
    }
}
/// Choose a useful row count, then distribute the tiles evenly. Round down so
/// accumulated subpixel rounding can never push the last card onto a new row.
pub(super) fn tile_width(width: f32, count: usize, gap: f32) -> f32 {
    let capacity = ((width + gap) / (76. + gap)).floor().max(1.) as usize;
    let rows = count.max(1).div_ceil(capacity);
    let columns = count.max(1).div_ceil(rows) as f32;
    ((width - (columns - 1.) * gap) / columns).floor().max(1.)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_respects_viewport_and_never_squeezes_the_inspector() {
        for w in [550., 855., 856., 1050., 1920.] {
            let l = Layout::new(w, 710.);
            assert!(l.content + 2. * l.pad <= w);
            if l.stacked {
                assert_eq!(l.main, l.inspector);
            } else {
                assert!((l.main + l.inspector + l.gap - l.content).abs() < 0.01);
                assert!(l.inspector >= 256.);
            }
        }
        assert!(Layout::new(1050., 430.).stage_h < Layout::new(1050., 900.).stage_h);
        assert_eq!(tile_width(600., 8, 6.), 145.);
        assert_eq!(tile_width(700., 8, 6.), 82.);
    }
}
