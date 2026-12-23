//! FFmpeg indexes CGGetActiveDisplayList. Bounds and event locations are in
//! global top-left Quartz points, even across displays with different scales.
use super::{Button, Monitor};
use std::{ffi::c_void, ptr};

#[repr(C)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
struct Size {
    width: f64,
    height: f64,
}
#[repr(C)]
struct Rect {
    origin: Point,
    size: Size,
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> Rect;
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventGetLocation(event: *const c_void) -> Point;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: *const c_void);
}

pub(crate) fn monitors() -> Vec<Monitor> {
    let mut count = 0;
    // SAFETY: first ask for a count, then supply that much initialized space.
    // Do not sort or filter: changing indices would record another screen.
    unsafe {
        if CGGetActiveDisplayList(0, ptr::null_mut(), &mut count) != 0 || count == 0 {
            return vec![];
        }
        let mut ids = vec![0; count as usize];
        if CGGetActiveDisplayList(count, ids.as_mut_ptr(), &mut count) != 0 {
            return vec![];
        }
        ids.into_iter()
            .take(count as usize)
            .map(|id| {
                let r = CGDisplayBounds(id);
                Monitor {
                    name: format!("Display {id}"),
                    left: r.origin.x as i32,
                    top: r.origin.y as i32,
                    width: r.size.width as u32,
                    height: r.size.height as u32,
                    duplication: None,
                }
            })
            .collect()
    }
}

pub(super) struct Source(Monitor);
impl Source {
    pub(super) fn open(monitor: &Monitor) -> Option<Self> {
        (monitor.width > 1 && monitor.height > 1).then(|| Self(monitor.clone()))
    }
    pub(super) fn read(&mut self) -> Option<(Option<(f32, f32)>, Button)> {
        // Combined session state, left mouse button and left mouse down event.
        // A change in the counter catches a tap between two polls.
        const SESSION: i32 = 0;
        const LEFT: u32 = 0;
        const LEFT_DOWN: u32 = 1;
        // SAFETY: null requests current state. Balance each successful Create
        // before any early return. No event tap or interception is needed.
        unsafe {
            let event = CGEventCreate(ptr::null());
            if event.is_null() {
                return None;
            }
            let p = CGEventGetLocation(event);
            CFRelease(event);
            let button = Button {
                down: CGEventSourceButtonState(SESSION, LEFT),
                presses: CGEventSourceCounterForEventType(SESSION, LEFT_DOWN),
            };
            Some((self.0.position(p.x, p.y), button))
        }
    }
}
