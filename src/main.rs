mod calendar;
mod catalog;
mod controller;
mod covers;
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
#[cfg(feature = "demo")]
mod window_prototype;
mod worker;

use controller::Session;
use slint::{CloseRequestResponse, ComponentHandle};
use std::{cell::RefCell, rc::Rc};
use worker::Job;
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
    let ui = create_app()?;
    let size = live.then(|| window::remember(ui.window(), saved));
    ui.run()?;
    if let Some(size) = size.and_then(|s| s.take()) {
        storage::save_window_size(size);
    }
    Ok(())
}

fn create_app() -> Result<AppWindow, slint::PlatformError> {
    #[cfg(any(test, feature = "demo"))]
    if cfg!(any(test, feature = "demo")) {
        return create_with_fixtures(fixtures::library());
    }

    let (send, mut events) = worker::start()
        .map_err(|_| slint::PlatformError::Other("Could not start sync worker".into()))?;
    let (ui, session) = build(Session::live(send))?;
    let weak = ui.as_weak();
    let state = Rc::downgrade(&session);
    slint::spawn_local(async move {
        while let Some(event) = events.recv().await {
            let (Some(ui), Some(state)) = (weak.upgrade(), state.upgrade()) else {
                break;
            };
            state.borrow_mut().receive(&ui.global::<App>(), event);
        }
    })
    .map_err(|_| slint::PlatformError::Other("Could not start sync updates".into()))?;
    Ok(ui)
}

#[cfg(any(test, feature = "demo"))]
fn create_with_fixtures(
    entries: Vec<(storage::Entry, serde_json::Value)>,
) -> Result<AppWindow, slint::PlatformError> {
    let demo = Session::demo(entries)
        .map_err(|_| slint::PlatformError::Other("Invalid demo library".into()))?;
    let (ui, _session) = build(demo)?;
    #[cfg(all(feature = "demo", not(test)))]
    window_prototype::attach(&ui, _session);
    Ok(ui)
}

fn build(
    mut controller: Session,
) -> Result<(AppWindow, Rc<RefCell<Session>>), slint::PlatformError> {
    let ui = AppWindow::new()?;
    frame::connect(&ui);
    calendar::connect(ui.global::<Calendar>());
    let app = ui.global::<App>();
    app.set_version(VERSION.into());
    app.on_valid_number(|text, decimal| editor::valid_number(&text, decimal));
    app.set_tabs(TABS.map(|t| t.1.into()).into());
    controller.init(&app);
    let session = Rc::new(RefCell::new(controller));

    // Callbacks share one controller. Only the Slint component owns a strong
    // reference, so closing the window releases the session and work queue.
    macro_rules! connect {
        ($name:ident, |$s:ident, $d:ident $(, $arg:ident)*| $body:block) => {{
            let window = ui.as_weak();
            let state = session.clone();
            app.$name(move |$($arg),*| {
                let ui = window.unwrap();
                let $d = &ui.global::<App>();
                let $s = &mut *state.borrow_mut();
                $body
            });
        }};
    }

    connect!(on_filter, |s, d| {
        s.library.refresh(d);
    });
    connect!(on_select_tab, |s, d, tab| {
        if TABS.get(tab as usize).is_some() && d.get_panel().is_empty() {
            d.set_tab(tab);
            s.library.refresh(d);
        }
    });
    connect!(on_step, |s, d, id, delta| {
        s.step(d, id, delta);
    });
    connect!(on_open, |s, d, panel, id| {
        s.open(d, panel, id);
    });
    connect!(on_close, |s, d| {
        s.close(d, editor::Intent::Close);
    });
    connect!(on_retry_fields, |s, d| {
        s.load_fields(d);
    });
    connect!(on_touch, |s, _d, field| {
        if let Some(editor) = &mut s.editor {
            editor.touch(&field);
        }
    });
    connect!(on_save, |s, d| {
        s.save(d);
    });
    connect!(on_remove, |s, d| {
        s.close(d, editor::Intent::Delete);
    });
    connect!(on_answer, |s, d, yes| {
        s.answer(d, yes);
    });
    connect!(on_sync_list, |s, d| {
        s.sync(d);
    });
    connect!(on_connect_account, |s, d| {
        s.connect(d);
    });
    connect!(on_authorize, |s, d| {
        s.authorize(d);
    });
    connect!(on_developer_settings, |s, d| {
        if d.get_panel() == "account" {
            s.send(
                d,
                Job::Browser("https://anilist.co/settings/developer".into()),
            );
        }
    });
    connect!(on_search_catalog, |s, d| {
        s.search(d, 0);
    });
    connect!(on_previous, |s, d| {
        s.search(d, -1);
    });
    connect!(on_more, |s, d| {
        s.search(d, 1);
    });
    connect!(on_preview, |s, d, id| {
        s.preview(d, id);
    });
    connect!(on_add, |s, d, id| {
        s.add(d, id);
    });
    connect!(on_view, |s, d, id| {
        s.view(d, id);
    });
    connect!(on_visit, |s, d, id| {
        if d.get_panel() == "catalog" && s.catalog.hit(id).is_some() {
            s.send(d, Job::Browser(format!("https://anilist.co/anime/{id}")));
        }
    });

    let weak = ui.as_weak();
    let state = session.clone();
    ui.window().on_close_requested(move || {
        let ui = weak.unwrap();
        if state
            .borrow_mut()
            .close(&ui.global::<App>(), editor::Intent::Quit)
        {
            CloseRequestResponse::HideWindow
        } else {
            CloseRequestResponse::KeepWindowShown
        }
    });
    Ok((ui, session))
}
