//! Capture bounds are in the native pointer coordinate system of each display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub duplication: Option<(u32, u32)>, // adapter, output; None for rotated or GDI-only displays
}
#[cfg(windows)]
pub fn monitors() -> Vec<Monitor> {
    use windows::Win32::Graphics::{
        Dxgi::{Common::DXGI_MODE_ROTATION_IDENTITY, CreateDXGIFactory1, IDXGIFactory1},
        Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW},
    };
    let _dpi = crate::windows_pointer::PhysicalCoordinates::enter();
    let mut list = Vec::new();
    // SAFETY: COM wrappers own interface lifetimes. Only attached DXGI output descriptors
    // are used; enumeration indices are not Win32 display numbers.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for a in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(a) else {
                    break;
                };
                for i in 0.. {
                    let Ok(output) = adapter.EnumOutputs(i) else {
                        break;
                    };
                    let Ok(d) = output.GetDesc() else { continue };
                    let r = d.DesktopCoordinates;
                    if !d.AttachedToDesktop.as_bool() || r.right <= r.left || r.bottom <= r.top {
                        continue;
                    }
                    let n = d
                        .DeviceName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(d.DeviceName.len());
                    list.push(Monitor {
                        name: String::from_utf16_lossy(&d.DeviceName[..n]),
                        left: r.left,
                        top: r.top,
                        width: r.right.abs_diff(r.left),
                        height: r.bottom.abs_diff(r.top),
                        duplication: (d.Rotation == DXGI_MODE_ROTATION_IDENTITY).then_some((a, i)),
                    });
                }
            }
        }
        // Remote sessions may have no DXGI outputs. Never replace a chosen screen by
        // the entire desktop: offer only the physically sized primary GDI region.
        if list.is_empty() {
            let mut mode = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode).as_bool()
                && mode.dmPelsWidth > 0
                && mode.dmPelsHeight > 0
            {
                list.push(Monitor {
                    name: "Primary (GDI)".into(),
                    left: 0,
                    top: 0,
                    width: mode.dmPelsWidth,
                    height: mode.dmPelsHeight,
                    duplication: None,
                });
            }
        }
    }
    list.sort_by_key(|m| (m.left != 0 || m.top != 0, m.name.clone()));
    list
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn monitors() -> Vec<Monitor> {
    crate::pointer::monitors()
}
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn monitors() -> Vec<Monitor> {
    Vec::new()
}
