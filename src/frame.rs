use slint::ComponentHandle;

use crate::{App, AppWindow};

pub fn init() -> Result<(), slint::PlatformError> {
    let backend = slint::BackendSelector::new();
    // AppKit still owns corner clipping and resizing under the hidden title bar.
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
    ui.global::<App>().on_zoom_window(move || {
        let ui = weak.unwrap();
        let window = ui.window();
        if !window.is_fullscreen() {
            window.set_maximized(!window.is_maximized());
        }
    });
}
