//! Use a private XCB connection to the same X screen as x11grab. A failed
//! query must never trigger Xlib's default fatal I/O handler in the studio.
use super::{Button, Monitor};
use std::{ffi::c_void, process::Command, ptr};

// Prefixes of xcb_screen_t and xcb_query_pointer_reply_t from xproto.h. Neither
// is passed by value. The iterator and request cookie are the complete C types.
#[repr(C)]
struct Screen {
    root: u32,
    _colors_and_masks: [u32; 4],
    width: u16,
    height: u16,
}
#[repr(C)]
struct Screens {
    data: *const Screen,
    rem: i32,
    index: i32,
}
#[repr(C)]
struct Reply {
    _response: u8,
    same_screen: u8,
    _sequence: u16,
    _length: u32,
    _root: u32,
    _child: u32,
    root_x: i16,
    root_y: i16,
    _win_x: i16,
    _win_y: i16,
    mask: u16,
}
#[repr(C)]
struct Cookie {
    sequence: u32,
}
#[link(name = "xcb")]
unsafe extern "C" {
    fn xcb_connect(display: *const std::ffi::c_char, screen: *mut i32) -> *mut c_void;
    fn xcb_connection_has_error(c: *mut c_void) -> i32;
    fn xcb_disconnect(c: *mut c_void);
    fn xcb_get_setup(c: *mut c_void) -> *const c_void;
    fn xcb_setup_roots_iterator(setup: *const c_void) -> Screens;
    fn xcb_screen_next(iter: *mut Screens);
    fn xcb_query_pointer(c: *mut c_void, root: u32) -> Cookie;
    fn xcb_query_pointer_reply(
        c: *mut c_void,
        cookie: Cookie,
        error: *mut *mut c_void,
    ) -> *mut Reply;
    fn free(p: *mut c_void);
}
struct Connection(*mut c_void);
impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: sole owner of this non-null connection, including error states.
        unsafe { xcb_disconnect(self.0) }
    }
}
impl Connection {
    fn open() -> Option<(Self, u32, Monitor)> {
        let mut index = 0;
        // SAFETY: null selects DISPLAY. The iterator borrows the connection.
        // Validate the screen number and copy the fields before closing it.
        unsafe {
            let raw = xcb_connect(ptr::null(), &mut index);
            if raw.is_null() {
                return None;
            }
            let c = Self(raw);
            if xcb_connection_has_error(raw) != 0 {
                return None;
            }
            let mut screens = xcb_setup_roots_iterator(xcb_get_setup(raw));
            if !(0..screens.rem).contains(&index) {
                return None;
            }
            for _ in 0..index {
                xcb_screen_next(&mut screens);
            }
            let screen = screens.data.as_ref()?;
            Some((
                c,
                screen.root,
                Monitor {
                    name: "Entire desktop".into(),
                    left: 0,
                    top: 0,
                    width: screen.width.into(),
                    height: screen.height.into(),
                    duplication: None,
                },
            ))
        }
    }
}

/// Extract root pixels, not millimetres, from an active RandR monitor row.
fn region(row: &str, desktop: &Monitor) -> Option<Monitor> {
    let mut fields = row.split_whitespace();
    fields.next()?.strip_suffix(':')?.parse::<u32>().ok()?;
    let name = fields.next()?.trim_start_matches(['+', '*']);
    let mut dims = fields.next()?.split('+');
    let (w, h) = dims.next()?.split_once('x')?;
    let width = w.split('/').next()?.parse::<u32>().ok()?;
    let height = h.split('/').next()?.parse::<u32>().ok()?;
    let left = dims.next()?.parse::<u32>().ok()?;
    let top = dims.next()?.parse::<u32>().ok()?;
    if name.is_empty()
        || width < 2
        || height < 2
        || dims.next().is_some()
        || left.checked_add(width)? > desktop.width
        || top.checked_add(height)? > desktop.height
    {
        return None;
    }
    Some(Monitor {
        name: name.into(),
        left: left as i32,
        top: top as i32,
        width,
        height,
        duplication: None,
    })
}

pub(crate) fn monitors() -> Vec<Monitor> {
    let Some((_, _, desktop)) = Connection::open() else {
        return vec![];
    };
    let mut list = vec![desktop.clone()];
    // A system without xrandr can still capture the entire X screen as before.
    if let Ok(out) = Command::new("xrandr").arg("--listactivemonitors").output()
        && out.status.success()
    {
        list.extend(
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|s| region(s, &desktop)),
        );
    }
    list
}

pub(super) struct Source {
    connection: Connection,
    root: u32,
    monitor: Monitor,
}
impl Source {
    pub(super) fn open(monitor: &Monitor) -> Option<Self> {
        let (connection, root, _) = Connection::open()?;
        Some(Self {
            connection,
            root,
            monitor: monitor.clone(),
        })
    }
    pub(super) fn read(&mut self) -> Option<(Option<(f32, f32)>, Button)> {
        // XCB_BUTTON_MASK_1 is the logical primary button after server mapping.
        const PRIMARY: u16 = 1 << 8;
        let c = self.connection.0;
        // SAFETY: matching request and reply. Copy all fields before freeing
        // the allocated reply. Null means no reply was returned.
        unsafe {
            let reply =
                xcb_query_pointer_reply(c, xcb_query_pointer(c, self.root), ptr::null_mut());
            let r = reply.as_ref()?;
            let pos = if r.same_screen != 0 {
                self.monitor.position(r.root_x.into(), r.root_y.into())
            } else {
                None
            };
            let button = Button {
                down: r.mask & PRIMARY != 0,
                presses: 0,
            };
            free(reply.cast());
            Some((pos, button))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn randr_geometry_is_in_root_pixels() {
        let root = Monitor {
            name: "Desktop".into(),
            left: 0,
            top: 0,
            width: 3840,
            height: 1200,
            duplication: None,
        };
        let m = region(" 1: +*DP-1 1920/510x1080/290+1920+120 DP-1", &root).unwrap();
        assert_eq!(m.name, "DP-1");
        assert_eq!(m.position(1920., 120.), Some((0., 0.)));
        assert_eq!(m.position(3839., 1199.), Some((1., 1.)));
        for bad in [
            "Monitors: 2",
            "0: +HDMI 1920x1080+1921+0",
            "0: +DP 0x0+0+0",
            "1: DP 12x12+4294967295+0",
        ] {
            assert!(region(bad, &root).is_none());
        }
    }
}
