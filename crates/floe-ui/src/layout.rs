//! From `size::WIDE` up, the take list sits beside the frame and only the list
//! scrolls. Narrower windows stack frame, actions and takes in one scrolling column.
use crate::design::{size, space};

#[derive(Debug, Clone, Copy)]
pub(super) struct Layout {
    pub wide: bool,
    /// Frame height in the stacked layout. The wide layout gives the frame what the
    /// window leaves after the action bar.
    pub canvas_h: f32,
}
impl Layout {
    pub fn new(width: f32, height: f32) -> Self {
        let body = height - size::TOP_BAR - size::STATUS;
        // 16:9 across the column, but short enough to leave the actions in view.
        let fit = (width - 2. * space::L) * 9. / 16.;
        let room = body - size::ACTION_BAR - space::M - 2. * space::L;
        Self {
            wide: width >= size::WIDE,
            canvas_h: fit.min(room).max(size::CANVAS_MIN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_move_beside_the_frame_on_wide_windows() {
        assert!(!Layout::new(size::WIDE - 1., 710.).wide);
        assert!(Layout::new(size::WIDE, 710.).wide);
    }

    #[test]
    fn stacked_frame_keeps_16_9_and_leaves_the_actions_in_view() {
        // The smallest window Floe opens is 550 × 430.
        for (w, h) in [(550., 430.), (600., 900.), (819., 710.)] {
            let l = Layout::new(w, h);
            assert!(l.canvas_h >= size::CANVAS_MIN);
            assert!(l.canvas_h <= (w - 2. * space::L) * 9. / 16.);
            let below = h - size::TOP_BAR - size::STATUS - l.canvas_h;
            assert!(below >= size::ACTION_BAR + space::M, "{w}×{h}");
        }
        assert!(Layout::new(550., 430.).canvas_h < Layout::new(550., 900.).canvas_h);
    }
}
