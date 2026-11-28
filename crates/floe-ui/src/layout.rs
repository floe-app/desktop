//! Only the desk scrolls: the capture command and session status are outside it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Layout {
    pub pad: f32,
    pub content: f32,
    pub main: f32,
    pub rail: f32,
    pub gap: f32,
    pub stacked: bool,
    pub compact: bool,
    pub stage_h: f32,
}
impl Layout {
    pub fn new(width: f32, height: f32) -> Self {
        let stacked = width < 820.;
        let compact = width < 560.;
        let pad = if compact {
            14.
        } else if stacked {
            20.
        } else {
            28.
        };
        let content = (width - 2. * pad).clamp(1., 1440.);
        let gap = 24.;
        let rail = if stacked {
            content
        } else {
            (content * 0.29).clamp(250., 320.)
        };
        let main = if stacked {
            content
        } else {
            content - rail - gap
        };
        let stage_h = (main * 9. / 16.)
            .min((height - 390.).clamp(190., 550.))
            .max(156.);
        Self {
            pad,
            content,
            main,
            rail,
            gap,
            stacked,
            compact,
            stage_h,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_columns_collapse_on_narrow_desktops() {
        for w in [320., 550., 819., 820., 1050., 2560.] {
            let l = Layout::new(w, 710.);
            assert!(l.content + 2. * l.pad <= w);
            if l.stacked {
                assert_eq!(l.main, l.rail)
            } else {
                assert_eq!(l.main + l.gap + l.rail, l.content);
                assert!(l.rail >= 250.)
            }
        }
        assert!(Layout::new(1050., 430.).stage_h < Layout::new(1050., 900.).stage_h);
    }
}
