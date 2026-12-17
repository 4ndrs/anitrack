use dioxus::desktop::{
    self, Config, DesktopContext, LogicalSize, WindowBuilder, WindowCloseBehaviour,
    tao::dpi::{PhysicalPosition, PhysicalSize},
};
use dioxus::prelude::*;

pub fn transient(
    parent: &DesktopContext,
    title: &str,
    size: LogicalSize<u32>,
    minimum: LogicalSize<u32>,
) -> Config {
    let builder = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(size)
        .with_min_inner_size(minimum)
        .with_resizable(true)
        .with_minimizable(false);
    #[cfg(target_os = "macos")]
    let builder = {
        use desktop::tao::platform::macos::{WindowBuilderExtMacOS, WindowExtMacOS};
        // Keep AppKit's resize edges and corner clipping, as in the main window.
        builder
            .with_parent_window(parent.ns_window())
            .with_titlebar_transparent(true)
            .with_title_hidden(true)
            .with_titlebar_buttons_hidden(true)
            .with_fullsize_content_view(true)
    };
    #[cfg(target_os = "linux")]
    let builder = {
        use desktop::tao::platform::unix::{WindowBuilderExtUnix, WindowExtUnix};
        builder
            .with_decorations(false)
            .with_skip_taskbar(true)
            .with_transient_for(parent.gtk_window())
    };
    let builder = match center(parent, size.to_physical(parent.scale_factor())) {
        Some(pos) => builder.with_position(pos),
        None => builder,
    };
    Config::new()
        .with_window(builder)
        .with_close_behaviour(WindowCloseBehaviour::WindowHides)
}

fn center(parent: &DesktopContext, size: PhysicalSize<u32>) -> Option<PhysicalPosition<i32>> {
    let origin = parent.outer_position().ok()?;
    let bounds = parent.outer_size();
    let monitor = parent.current_monitor()?;
    let start = monitor.position();
    let screen = monitor.size();
    let axis = |p: i32, span: u32, length: u32, min: i32, available: u32| {
        (p + (span as i32 - length as i32) / 2)
            .clamp(min, min + available.saturating_sub(length) as i32)
    };
    Some(PhysicalPosition::new(
        axis(origin.x, bounds.width, size.width, start.x, screen.width),
        axis(origin.y, bounds.height, size.height, start.y, screen.height),
    ))
}

pub fn present(parent: &DesktopContext, child: &DesktopContext) {
    if child.current_monitor().is_none() {
        if let Some(pos) = center(parent, child.outer_size()) {
            child.set_outer_position(pos);
        }
    }
    child.set_visible(true);
    child.set_focus();
}

pub fn drag(event: MouseEvent) {
    if event.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
        desktop::window().drag();
    }
}

#[cfg(target_os = "linux")]
pub fn resize_edges() -> Element {
    use desktop::tao::window::ResizeDirection::*;
    rsx! {
        for (edge, direction) in [("n",North),("s",South),("w",West),("e",East),
            ("nw",NorthWest),("ne",NorthEast),("sw",SouthWest),("se",SouthEast)] {
            div { class:"resize-edge {edge}", onmousedown:move |event| {
                if event.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                    let _ = desktop::window().drag_resize_window(direction);
                }
            }}
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn resize_edges() -> Element {
    rsx! {}
}
