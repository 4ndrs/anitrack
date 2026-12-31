use crate::{App, AppWindow, LibraryState, PanelWindow, storage};
use slint::{
    ComponentHandle, LogicalSize, PhysicalPosition, Timer, TimerMode, Window,
    winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent},
};
use std::{cell::Cell, rc::Rc, time::Duration};

pub type PendingSize = Rc<Cell<Option<(u32, u32)>>>;

pub fn save_pending(ui: &AppWindow, state: &PendingSize) {
    // A long startup SELECT can still hold SQLite's read lock when the
    // resize timer fires. Keep that size pending for the next resize or exit.
    if ui.global::<App>().get_library_state() != LibraryState::Loading
        && let Some(size) = state.take()
    {
        storage::save_window_size(size);
    }
}

/// Start saving resizes only after the worker finishes opening the database.
pub fn remember(ui: &AppWindow, saved: Option<(u32, u32)>, state: PendingSize) {
    let window = ui.window();
    let initial = LogicalSize::new(ui.get_initial_width(), ui.get_initial_height());
    if !window.is_maximized() && !window.is_fullscreen() && !window.is_minimized() {
        if window.is_visible() && window.size() != initial.to_physical(window.scale_factor()) {
            // The user or window manager already changed the size while SQLite opened.
            let size = window.size().to_logical(window.scale_factor());
            state.set(Some((
                size.width.round() as u32,
                size.height.round() as u32,
            )));
        } else if let Some((width, height)) = saved {
            window.set_size(LogicalSize::new(width as f32, height as f32));
        }
    }
    if ui.get_offscreen() {
        return;
    }
    let weak = ui.as_weak();
    let timer = Timer::default();
    window.on_winit_window_event(move |window, event| {
        if let WindowEvent::Occluded(hidden) = event
            && let Some(ui) = weak.upgrade()
        {
            ui.global::<App>().set_occluded(*hidden);
        }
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
                let weak = weak.clone();
                timer.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(350),
                    move || {
                        if let Some(ui) = weak.upgrade() {
                            save_pending(&ui, &state);
                        }
                    },
                );
            }
        }
        EventResult::Propagate
    });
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
