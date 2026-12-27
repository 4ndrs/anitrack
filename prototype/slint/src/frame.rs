use slint::ComponentHandle;

use crate::{AppWindow, Demo};

pub fn init() -> Result<(), slint::PlatformError> {
    let backend = slint::BackendSelector::new();
    // Keep the native frame for corner clipping and resizing, like the desktop app.
    #[cfg(target_os = "macos")]
    let backend = backend.with_winit_window_attributes_hook(|attributes| {
        use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;

        attributes
            .with_titlebar_transparent(true)
            .with_title_hidden(true)
            .with_titlebar_buttons_hidden(true)
            .with_fullsize_content_view(true)
    });
    backend.select()
}

pub fn connect(ui: &AppWindow) {
    let weak = ui.as_weak();
    ui.global::<Demo>().on_zoom_window(move || {
        let ui = weak.unwrap();
        let window = ui.window();
        if !window.is_fullscreen() {
            window.set_maximized(!window.is_maximized());
        }
    });
}
