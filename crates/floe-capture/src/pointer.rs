//! Per-attempt native pointer state. Match the device's coordinate space before
//! scaling the video. The renderer consumes the existing version-one track.
use crate::Monitor;

#[cfg(target_os = "macos")]
mod quartz;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(windows)]
pub(crate) use crate::windows_pointer::PointerSampler as Sampler;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use native::monitors;
#[cfg(target_os = "macos")]
use quartz as native;
#[cfg(target_os = "linux")]
use x11 as native;
#[cfg(windows)]
impl Sampler {
    pub fn open(monitor: &Monitor) -> Option<Self> {
        Some(Self::new(monitor))
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl Monitor {
    /// Use normalized Quartz points or X11 root pixels. Exclude the right and
    /// bottom edges so neighbouring displays cannot inject clicks into a take.
    fn position(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        let axis = |value: f64, origin: i32, size: u32| {
            let offset = value - f64::from(origin);
            (size > 1 && (0.0..f64::from(size)).contains(&offset))
                .then(|| (offset / f64::from(size - 1)).min(1.0) as f32)
        };
        Some((
            axis(x, self.left, self.width)?,
            axis(y, self.top, self.height)?,
        ))
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
#[derive(Clone, Copy, Default)]
struct Button {
    down: bool,
    presses: u32,
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl Button {
    fn update(&mut self, next: Self) -> bool {
        let pressed = next.presses != self.presses || (next.down && !self.down);
        *self = next;
        pressed
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) struct Sampler {
    source: native::Source,
    button: Button,
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Sampler {
    pub fn open(monitor: &Monitor) -> Option<Self> {
        let mut source = native::Source::open(monitor)?;
        // A held Record button is not a click in this take.
        let (_, button) = source.read()?;
        Some(Self { source, button })
    }
    pub fn sample(&mut self) -> Option<(f32, f32, bool)> {
        let (position, button) = self.source.read()?;
        // Consume off-display presses too. Dragging in is not a new click.
        let click = self.button.update(button);
        let (x, y) = position?;
        Some((x, y, click))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) struct Sampler;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
impl Sampler {
    pub fn open(_: &Monitor) -> Option<Self> {
        None
    }
    pub fn sample(&mut self) -> Option<(f32, f32, bool)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_fractional_points_before_video_scaling() {
        let m = Monitor {
            name: "Left".into(),
            left: -1440,
            top: -100,
            width: 1440,
            height: 900,
            duplication: None,
        };
        assert_eq!(m.position(-1440., -100.), Some((0., 0.)));
        assert_eq!(m.position(-720.5, 349.5), Some((0.5, 0.5)));
        assert_eq!(m.position(-0.5, 799.5), Some((1., 1.)));
        for (x, y) in [(0., 1.), (-1440.5, 0.), (-100., 800.), (f64::NAN, 0.)] {
            assert_eq!(m.position(x, y), None);
        }
        assert_eq!(Monitor { width: 1, ..m }.position(-1440., 0.), None);
    }

    #[test]
    fn held_record_button_drag_release_and_tap() {
        let held = Button {
            down: true,
            presses: 0,
        };
        let mut state = held;
        assert!(!state.update(held));
        assert!(!state.update(Button::default()));
        assert!(state.update(held));
        assert!(!state.update(held));
        assert!(!state.update(Button::default()));
        let tap = Button {
            down: false,
            presses: 1,
        };
        assert!(state.update(tap));
        assert!(!state.update(tap));
    }
}
