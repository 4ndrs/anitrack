mod calendar;
mod catalog;
mod controller;
mod covers;
mod desktop;
mod details;
mod dialog;
mod editor;
#[cfg(any(test, feature = "demo"))]
mod fixtures;
mod frame;
#[cfg(test)]
mod headless;
mod library;
mod progress;
mod storage;
mod sync;
mod window;
mod worker;

use controller::Session;
use desktop::Desktop;
use slint::ComponentHandle;
use std::rc::Rc;
slint::include_modules!();

const TABS: [(&str, &str); 6] = [
    ("CURRENT", "Watching"),
    ("COMPLETED", "Completed"),
    ("PAUSED", "On hold"),
    ("DROPPED", "Dropped"),
    ("PLANNING", "Planning"),
    ("REPEATING", "Rewatching"),
];

const VERSION: &str = concat!("AniTrack ", env!("CARGO_PKG_VERSION"));

fn tab_index(status: &str) -> i32 {
    TABS.iter().position(|t| t.0 == status).unwrap_or_default() as i32
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os()
        .skip(1)
        .any(|arg| arg == "-v" || arg == "--version")
    {
        println!("{VERSION}");
        return Ok(());
    }
    frame::init()?;
    // Finish any first-run migrations before starting the background loader.
    let live = !cfg!(any(test, feature = "demo"));
    let saved = live.then(storage::window_size).flatten();
    let (ui, _desktop) = create_app()?;
    let size = live.then(|| window::remember(ui.window(), saved));
    ui.run()?;
    if let Some(size) = size.and_then(|s| s.take()) {
        storage::save_window_size(size);
    }
    Ok(())
}

type DesktopApp = (AppWindow, Rc<Desktop>);

fn create_app() -> Result<DesktopApp, slint::PlatformError> {
    #[cfg(any(test, feature = "demo"))]
    if cfg!(any(test, feature = "demo")) {
        return create_with_fixtures(fixtures::library());
    }

    let (send, mut events) = worker::start()
        .map_err(|_| slint::PlatformError::Other("Could not start sync worker".into()))?;
    let app = Desktop::build(Session::live(send))?;
    let weak = Rc::downgrade(&app.1);
    slint::spawn_local(async move {
        while let Some(event) = events.recv().await {
            let Some(desktop) = weak.upgrade() else { break };
            desktop.receive(event);
        }
    })
    .map_err(|_| slint::PlatformError::Other("Could not start sync updates".into()))?;
    Ok(app)
}

#[cfg(any(test, feature = "demo"))]
fn create_with_fixtures(
    entries: Vec<(storage::Entry, serde_json::Value)>,
) -> Result<DesktopApp, slint::PlatformError> {
    let demo = Session::demo(entries)
        .map_err(|_| slint::PlatformError::Other("Invalid demo library".into()))?;
    Desktop::build(demo)
}
