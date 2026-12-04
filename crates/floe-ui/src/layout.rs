//! From `size::WIDE` up, the take list sits beside the frame and only the list
//! scrolls. Narrower windows stack frame, actions and takes in one scrolling column.
//! From `size::FULL` up, the inspector gets its own column on the right; below that it
//! sits under the take list (wide) or under the actions (stacked).
use crate::design::{size, space};

#[derive(Debug, Clone, Copy)]
pub(super) struct Layout {
    pub wide: bool,
    /// The inspector has its own column beside the frame.
    pub beside: bool,
    /// Frame height in the stacked layout. The wide layout gives the frame what the
    /// window leaves after the action bar.
    pub canvas_h: f32,
}
impl Layout {
    pub fn new(width: f32, height: f32) -> Self {
        let body = height - size::TOP_BAR;
        // 16:9 across the column, but short enough to leave the actions in view.
        let fit = (width - 2. * space::L) * 9. / 16.;
        // The transport row and the timeline stay in view under the frame.
        let room = body - size::ACTION_BAR - size::TIMELINE - 2. * space::M - 2. * space::L;
        Self {
            wide: width >= size::WIDE,
            beside: width >= size::FULL,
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
    fn the_inspector_gets_its_own_column_on_full_windows() {
        assert!(!Layout::new(size::FULL - 1., 710.).beside);
        let full = Layout::new(size::FULL, 710.);
        assert!(full.wide && full.beside);
    }

    #[test]
    fn stacked_frame_keeps_16_9_and_leaves_transport_and_timeline_in_view() {
        // The smallest window Floe opens is 550 × 430.
        for (w, h) in [(550., 430.), (600., 900.), (819., 710.)] {
            let l = Layout::new(w, h);
            assert!(l.canvas_h >= size::CANVAS_MIN);
            assert!(l.canvas_h <= (w - 2. * space::L) * 9. / 16.);
            let below = h - size::TOP_BAR - l.canvas_h;
            assert!(
                below >= size::ACTION_BAR + size::TIMELINE + 2. * space::M,
                "{w}×{h}"
            );
        }
        assert!(Layout::new(550., 430.).canvas_h < Layout::new(550., 900.).canvas_h);
    }
}
