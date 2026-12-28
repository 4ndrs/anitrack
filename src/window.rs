use crate::{PanelWindow, storage};
use slint::{
    ComponentHandle, LogicalSize, PhysicalPosition, Timer, TimerMode, Window,
    winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent},
};
use std::{cell::Cell, rc::Rc, time::Duration};

/// Restore logical dimensions across displays. The native event filter is only
/// installed on the production window, never on a demo or offscreen test.
pub fn remember(window: &Window, saved: Option<(u32, u32)>) -> Rc<Cell<Option<(u32, u32)>>> {
    if let Some((width, height)) = saved {
        window.set_size(LogicalSize::new(width as f32, height as f32));
    }
    let pending = Rc::new(Cell::new(None));
    let state = pending.clone();
    let timer = Timer::default();
    window.on_winit_window_event(move |window, event| {
        if let WindowEvent::Resized(size) = event
            // Slint hasn't processed the resize yet. The native window has
            // already changed state, including the first maximized resize.
            && let Some(scale) = window.with_winit_window(|native| {
                (native.is_minimized() != Some(true)
                    && !native.is_maximized() && native.fullscreen().is_none())
                    .then(||native.scale_factor())
            }).flatten()
        {
            let size = size.to_logical::<u32>(scale);
            if size.width > 0 && size.height > 0 {
                state.set(Some((size.width, size.height)));
                let state = state.clone();
                timer.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(350),
                    move || {
                        if let Some(size) = state.take() {
                            storage::save_window_size(size);
                        }
                    },
                );
            }
        }
        EventResult::Propagate
    });
    pending
}

pub fn focus(window: &Window) {
    window.with_winit_window(|native| {
        if native.is_minimized() == Some(true) {
            native.set_minimized(false);
        }
        native.focus_window();
    });
}

pub fn place(ui: &PanelWindow, anchor: &Window) {
    // At creation Slint can still report the unscaled minimum size. Use the
    // requested logical size on the parent display instead. Wayland handles
    // placement itself and does not provide an outer position.
    anchor.with_winit_window(|native| {
        let (Ok(origin), Some(display)) = (native.outer_position(), native.current_monitor())
        else {
            return;
        };
        let area = native.inner_size();
        let size = slint::LogicalSize::new(ui.get_initial_width(), ui.get_initial_height())
            .to_physical(anchor.scale_factor());
        let start = display.position();
        let bounds = display.size();
        let center = |parent: i32, extent: u32, length: u32, min: i32, limit: u32| {
            let centered = parent + (extent as i32 - length as i32) / 2;
            centered.clamp(min, min + limit.saturating_sub(length) as i32)
        };
        ui.window().set_position(PhysicalPosition::new(
            center(origin.x, area.width, size.width, start.x, bounds.width),
            center(origin.y, area.height, size.height, start.y, bounds.height),
        ));
    });
}
