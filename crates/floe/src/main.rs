#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1050.), px(710.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(550.), px(430.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Floe | Capture studio".into()),
                    ..Default::default()
                }),
                app_id: Some("app.floe.desktop".into()),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| floe_ui::Studio::new(window, cx)),
        )
        .expect("open the native Floe window");
        cx.activate(true);
    });
}
