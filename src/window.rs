use crate::storage;
use slint::{
    LogicalSize, Timer, TimerMode, Window,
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
