//! Offscreen interaction tests and optional captures of the fictional demo library.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Clipboard, Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelExt, PhysicalSize, Rgb8Pixel, SharedString,
    Window,
};

use crate::desktop::{Desktop, View};
use crate::worker::{Event, Job, Link, Snapshot};
use crate::{App, AppWindow, PanelWindow, create_with_fixtures, fixtures};

const DESKTOP: PhysicalSize = PhysicalSize::new(1280, 800);
const NARROW: PhysicalSize = PhysicalSize::new(560, 800);
const LONG_TITLE: &str = "Paper Train 0001 and the Station Beyond the Mountain Where Every Letter Finds Its Way Home Before the First Snow";
// Library targets are relative to its 1280 × 800 content area.
const WATCHING: (f32, f32) = (80., 220.);
const COMPLETED: (f32, f32) = (194., 220.);
const SEARCH: (f32, f32) = (140., 343.);
const CLEAR_SEARCH: (f32, f32) = (326., 343.);
const COVER: (f32, f32) = (135., 521.);
const EDIT: (f32, f32) = (75., 437.);
const DECREMENT: (f32, f32) = (111., 607.);
const INCREMENT: (f32, f32) = (159., 607.);
const SCROLL_AREA: (f32, f32) = (740., 650.);
const SCROLLBAR_END: (f32, f32) = (
    if cfg!(target_os = "linux") {
        1269.
    } else {
        1275.
    },
    793.,
);
const PINNED_WATCHING: (f32, f32) = (WATCHING.0, 100.);
const PINNED_COMPLETED: (f32, f32) = (COMPLETED.0, 100.);
const PINNED_FIND: (f32, f32) = (1210., 100.);
const FIND: (f32, f32) = (1160., 135.);
const ACCOUNT: (f32, f32) = (1062., 36.);
const REFRESH_DETAILS: (f32, f32) = (40., 348.);
const SWITCH_ACCOUNT: (f32, f32) = (210., 225.);
const PRIVACY_AT_MIN_SIZE: (f32, f32) = (380., 453.);
// Child window targets use the sizes selected in OffscreenApp::panel.
const EDITOR_STATUS: (f32, f32) = (100., 217.);
const EDITOR_NOTES: (f32, f32) = (100., 435.);
const EDITOR_CLOSE: (f32, f32) = (730., 28.);
const EDITOR_SCORE: (f32, f32) = (370., 217.);
const START_DATE: (f32, f32) = (100., 309.);
const FINISH_DATE: (f32, f32) = (370., 309.);
const SAVE: (f32, f32) = (684., 603.);
const DELETE: (f32, f32) = (55., 602.);
const CATALOG_FIRST_RESULT: (f32, f32) = (116., 202.);
const CATALOG_ADD: (f32, f32) = (850., 446.);
const CONFIRM_ACTION: (f32, f32) = (399., 174.);

struct OffscreenPlatform {
    main_window: RefCell<Option<Rc<MinimalSoftwareWindow>>>,
    clock: Rc<Cell<Duration>>,
    clipboard: RefCell<Option<String>>,
}

impl Platform for OffscreenPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self
            .main_window
            .take()
            .unwrap_or_else(|| MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer)))
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }

    fn set_clipboard_text(&self, text: &str, clipboard: Clipboard) {
        if matches!(clipboard, Clipboard::DefaultClipboard) {
            self.clipboard.replace(Some(text.to_owned()));
        }
    }

    fn clipboard_text(&self, clipboard: Clipboard) -> Option<String> {
        match clipboard {
            Clipboard::DefaultClipboard => self.clipboard.borrow().clone(),
            _ => None,
        }
    }
}

pub(crate) fn setup_controller_test() -> (Rc<MinimalSoftwareWindow>, Rc<Cell<Duration>>) {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(OffscreenPlatform {
        main_window: RefCell::new(Some(window.clone())),
        clock: clock.clone(),
        clipboard: RefCell::default(),
    }))
    .expect("install offscreen Slint platform");

    (window, clock)
}

struct OffscreenApp {
    ui: AppWindow,
    desktop: Rc<Desktop>,
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
    size: PhysicalSize,
    pixels: Vec<Rgb8Pixel>,
    output: Option<PathBuf>,
}

impl OffscreenApp {
    fn new() -> Self {
        Self::build(|| create_with_fixtures(fixtures::library()))
    }

    fn build(build_ui: impl FnOnce() -> Result<crate::DesktopApp, slint::PlatformError>) -> Self {
        Self::render(|| {
            let (ui, desktop) = build_ui()?;
            // Keep the in-memory controller and render controls as they appear in production.
            let state = ui.global::<App>();
            assert!(state.get_demo(), "Expected an isolated demo session");
            state.set_demo(false);
            state.set_message("Sync complete".into());
            state.set_account_name("Evening Post".into());
            Ok((ui, desktop))
        })
    }

    fn starting() -> (Self, tokio::sync::mpsc::UnboundedReceiver<Job>) {
        // Drive startup events directly, without a worker, credential store or live database.
        let (send, jobs) = tokio::sync::mpsc::unbounded_channel();
        let app = Self::render(|| Desktop::build(crate::Session::live(send)));
        (app, jobs)
    }

    fn render(build_ui: impl FnOnce() -> Result<crate::DesktopApp, slint::PlatformError>) -> Self {
        let (window, clock) = setup_controller_test();
        let (ui, desktop) = build_ui().expect("build test component");
        ui.set_offscreen(true);
        ui.show().expect("initialize component in memory");
        ui.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        let output = std::env::var_os("ANITRACK_SLINT_SCREENSHOTS").map(PathBuf::from);
        if let Some(output) = &output {
            std::fs::create_dir_all(output).expect("create screenshot directory");
        }
        let mut app = Self {
            ui,
            desktop,
            window,
            clock,
            size: DESKTOP,
            pixels: Vec::new(),
            output,
        };
        app.resize(DESKTOP);
        app
    }

    fn first_entry(&self) -> crate::Anime {
        self.app()
            .get_rows()
            .row_data(0)
            .expect("first library entry")
    }

    fn focus_first_decrement(&self) {
        self.shortcut("f");
        self.key(Key::Tab); // Details
        self.key(Key::Tab); // Edit
        self.key(Key::Tab); // Decrease
    }

    fn app(&self) -> App<'_> {
        self.ui.global::<App>()
    }

    fn resize(&mut self, size: PhysicalSize) {
        self.size = size;
        self.pixels = vec![Rgb8Pixel::default(); (size.width * size.height) as usize];
        self.window.set_size(size);
        self.frame(0);
    }

    fn frame(&mut self, milliseconds: u64) {
        self.clock
            .set(self.clock.get() + Duration::from_millis(milliseconds));
        slint::platform::update_timers_and_animations();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.pixels, self.size.width as usize);
        });
    }

    fn settle(&mut self) {
        self.frame(0);
        self.frame(400);
    }

    fn panel(&self, view: View) -> PanelWindow {
        let panel = self.desktop.child(view).expect("open child window");
        let size = match view {
            View::Find => PhysicalSize::new(940, 710),
            View::Editor => PhysicalSize::new(760, 650),
            View::Prompt => PhysicalSize::new(460, 218),
        };
        panel.window().set_size(size);
        panel
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        panel
    }

    fn assert_closed(&self, view: View, panel: &PanelWindow) {
        assert!(!panel.window().is_visible());
        assert!(self.desktop.child(view).is_none());
    }

    fn region(&self, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> Vec<Rgb8Pixel> {
        let stride = self.size.width as usize;
        self.pixels
            .chunks_exact(stride)
            .skip(y.start)
            .take(y.len())
            .flat_map(|row| row[x.clone()].iter().copied())
            .collect()
    }

    // A horizontal slice through the tab labels catches the solid count bars
    // without depending on the platform font or each label's exact width.
    fn tab_placeholders(&self) -> usize {
        let width = self.size.width as usize;
        let background = self.pixels[221 * width + 24];
        self.region(48..width - 48, 221..222)
            .chunk_by(|a, b| a == b)
            .filter(|run| run.len() >= 10 && run[0] != background)
            .count()
    }

    fn assert_library_panel(&self, title: &str, hint: &str) {
        assert_eq!(self.app().get_empty_title(), title);
        assert_eq!(self.app().get_empty_hint(), hint);
        let background = self.pixels[500 * DESKTOP.width as usize + 24];
        let panel = self.pixels[500 * DESKTOP.width as usize + 90];
        assert_ne!(panel, background);
        assert!(
            self.region(480..800, 454..540)
                .iter()
                .any(|pixel| *pixel != panel)
        );
        assert_eq!(self.pixels[620 * DESKTOP.width as usize + 90], background);
    }

    fn capture(&self, name: &str) {
        let Some(output) = &self.output else { return };
        let rgb: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
            .collect();
        let path = output.join(name).with_extension("png");
        image::save_buffer(
            &path,
            &rgb,
            self.size.width,
            self.size.height,
            image::ColorType::Rgb8,
        )
        .expect("save rendered Slint window");
        eprintln!("{}", path.display());
    }

    fn capture_panel(&self, panel: &PanelWindow, name: &str) {
        let image = panel.window().take_snapshot().expect("render child window");
        assert_eq!(
            PhysicalSize::new(image.width(), image.height()),
            panel.window().size(),
        );
        if let Some(output) = &self.output {
            let path = output.join(name).with_extension("png");
            image::save_buffer(
                &path,
                image.as_bytes(),
                image.width(),
                image.height(),
                image::ColorType::Rgba8,
            )
            .expect("save rendered Slint window");
            eprintln!("{}", path.display());
        }
    }
}

trait WindowInput {
    fn input_window(&self) -> &Window;

    fn move_to(&self, (x, y): (f32, f32)) {
        self.input_window()
            .dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, y),
            });
    }

    fn click(&self, (x, y): (f32, f32)) {
        self.move_to((x, y));
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.input_window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        self.input_window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    fn scroll(&self, (x, y): (f32, f32), delta_y: f32) {
        self.input_window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(x, y),
                delta_x: 0.,
                delta_y,
            });
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.input_window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.input_window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    fn reactivate(&self) {
        for active in [false, true] {
            self.input_window()
                .dispatch_event(WindowEvent::WindowActiveChanged(active));
        }
    }

    fn shortcut(&self, key: &str) {
        self.input_window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        self.key(key);
        self.input_window()
            .dispatch_event(WindowEvent::KeyReleased {
                text: Key::Control.into(),
            });
    }

    fn type_text(&self, text: &str) {
        for key in text.chars() {
            self.key(key.to_string());
        }
    }
}

impl WindowInput for OffscreenApp {
    fn input_window(&self) -> &Window {
        self.ui.window()
    }
}

impl WindowInput for PanelWindow {
    fn input_window(&self) -> &Window {
        self.window()
    }
}

#[test]
fn startup_restores_the_saved_size_when_it_arrives() {
    let (app, _jobs) = OffscreenApp::starting();
    app.desktop.receive(Event::WindowSize(Some((900, 600))));
    assert_eq!(app.ui.window().size(), PhysicalSize::new(900, 600));
}

#[test]
fn startup_keeps_a_resize_made_before_the_saved_size_arrives() {
    let (mut app, _jobs) = OffscreenApp::starting();
    app.resize(NARROW);
    app.desktop.receive(Event::WindowSize(Some((900, 600))));
    assert_eq!(app.ui.window().size(), NARROW);
    crate::window::save_pending(&app.ui, &app.desktop.pending_size);
    assert_eq!(app.desktop.pending_size.get(), Some((560, 800)));
    app.desktop.receive(Event::LibraryLoaded(Ok(cached_list())));
    crate::window::save_pending(&app.ui, &app.desktop.pending_size);
    assert_eq!(app.desktop.pending_size.get(), None);
}

#[test]
fn startup_does_not_report_an_empty_or_disconnected_library() {
    let (mut app, _jobs) = OffscreenApp::starting();
    app.frame(80);
    app.capture("startup");
    let background = app.pixels[420 * DESKTOP.width as usize + 24];
    for (area, x, y) in [
        ("connection hint", 48..600, 162..188),
        ("title count", 1110..1232, 348..370),
        ("empty list", 48..1232, 420..550),
    ] {
        assert!(
            app.region(x, y).iter().all(|pixel| *pixel == background),
            "unexpected {area} before loading the library"
        );
    }
    // Compare the entire strip so the check also works with wider system fonts.
    let tabs = app.region(48..950, 192..251);
    app.app().set_counts([99; 6].into());
    app.frame(20);
    assert!(tabs == app.region(48..950, 192..251));
    app.click(COMPLETED);
    app.click(SEARCH);
    app.type_text("morning");
    assert_eq!(app.app().get_tab(), 1);
    assert_eq!(app.app().get_query(), "morning");
}

#[test]
fn startup_placeholders_wait_for_a_slow_read_and_make_way_for_a_real_empty_list() {
    let (mut app, _jobs) = OffscreenApp::starting();
    let background = app.pixels[500 * DESKTOP.width as usize + 24];
    app.frame(149);
    assert_eq!(app.tab_placeholders(), 0);
    assert_eq!(app.pixels[500 * DESKTOP.width as usize + 90], background);
    app.frame(1);
    app.capture("startup-loading");
    assert_eq!(app.tab_placeholders(), crate::TABS.len());
    let poster = app.pixels[500 * DESKTOP.width as usize + 90];
    assert_ne!(poster, background, "the slow read still has a blank grid");
    assert_eq!(app.pixels[500 * DESKTOP.width as usize + 235], background);
    let placeholders = app.region(48..1232, 192..780);
    app.frame(500);
    assert!(placeholders == app.region(48..1232, 192..780));
    app.resize(NARROW);
    app.capture("startup-narrow");
    assert_ne!(app.pixels[470 * NARROW.width as usize + 40], background);
    app.resize(DESKTOP);
    app.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
        entries: vec![],
        owner: None,
        pending: vec![],
        last_sync: None,
    })));
    assert!(app.app().get_empty_hint().is_empty());
    app.frame(0);
    assert_eq!(app.tab_placeholders(), 0);
    app.desktop.receive(Event::AccountRestored(None));
    app.settle();
    app.capture("startup-empty");
    app.assert_library_panel(
        "Nothing here yet",
        "Connect your AniList account and sync your list.",
    );
}

#[test]
fn startup_read_failure_replaces_placeholders_with_a_storage_error() {
    let (mut app, _jobs) = OffscreenApp::starting();
    app.frame(180);
    app.desktop
        .receive(Event::LibraryLoaded(Err("read failed".into())));
    app.desktop.receive(Event::AccountRestored(None));
    app.settle();
    app.capture("startup-failed");
    assert_eq!(app.tab_placeholders(), 0);
    assert!(!app.app().get_can_edit());
    app.assert_library_panel(
        "Could not read your saved list",
        "Check local storage, then reopen AniTrack.",
    );
    // The settings table can still be writable when the entries query fails.
    app.desktop.pending_size.set(Some((900, 600)));
    crate::window::save_pending(&app.ui, &app.desktop.pending_size);
    assert_eq!(app.desktop.pending_size.get(), None);
}

fn cached_list() -> Snapshot {
    Snapshot {
        entries: fixtures::library()
            .into_iter()
            .map(|(entry, _)| entry)
            .filter(|entry| entry.status != "UNLISTED")
            .collect(),
        owner: Some(7),
        pending: vec![],
        last_sync: Some("Last synced 2026-01-01 10:00:00 UTC".into()),
    }
}

#[test]
fn startup_allows_local_browsing_while_the_account_is_pending() {
    let (mut app, mut jobs) = OffscreenApp::starting();
    let cache = cached_list();
    let title = cache
        .entries
        .iter()
        .find(|entry| entry.status == "COMPLETED")
        .unwrap()
        .title
        .clone();
    app.click(COMPLETED);
    app.app().set_query(title.clone().into());
    app.desktop.receive(Event::LibraryLoaded(Ok(cache)));
    app.frame(20);
    assert_eq!(app.app().get_rows().row_count(), 1);
    assert_eq!(app.app().get_query(), title);
    assert!(!app.app().get_can_edit(), "the account is still unknown");
    app.click(EDIT);
    assert!(app.desktop.child(View::Editor).is_none());
    app.app().invoke_sync_list();
    assert!(jobs.try_recv().is_err());
    app.click(COVER);
    assert_eq!(app.app().get_panel(), "details");
    app.key(Key::Escape);
    assert!(app.app().get_panel().is_empty());
    app.desktop.receive(Event::AccountRestored(None));
    assert!(app.app().get_can_edit());
    assert!(!app.app().get_can_add());
}

#[test]
fn startup_only_offers_to_retry_pending_edits_for_the_matching_account() {
    let (app, _jobs) = OffscreenApp::starting();
    let mut list = cached_list();
    list.pending.push(crate::storage::Edit {
        user_id: 7,
        id: list.entries[0].id,
        progress: 5,
        patch: None,
    });
    app.desktop.receive(Event::LibraryLoaded(Ok(list)));
    assert_eq!(app.app().get_library_notice(), "Saved locally · 1 pending.");
    let mut profile = crate::sync::Profile {
        id: Some(8),
        name: None,
        avatar_url: None,
    };
    app.desktop
        .receive(Event::AccountRestored(Some(profile.clone())));
    assert!(!app.app().get_can_edit());
    assert_eq!(app.app().get_library_notice(), "Saved locally · 1 pending.");
    profile.id = Some(7);
    app.desktop.receive(Event::Connected(Ok(profile)));
    assert!(
        app.app()
            .get_library_notice()
            .contains("Select Sync list to retry")
    );
}

#[test]
fn first_sync_replaces_the_empty_state_until_failure_or_success() {
    let (mut app, mut jobs) = OffscreenApp::starting();
    let empty = || Snapshot {
        entries: vec![],
        owner: Some(7),
        pending: vec![],
        last_sync: None,
    };
    let profile = crate::sync::Profile {
        id: Some(7),
        name: Some("Evening Post".into()),
        avatar_url: None,
    };
    app.desktop.receive(Event::LibraryLoaded(Ok(empty())));
    let profiles = |last_sync| {
        Event::Profiles(vec![crate::storage::SavedProfile {
            user_id: 7,
            name: profile.name.clone(),
            last_sync,
            titles: 0,
            pending: 0,
        }])
    };
    app.desktop.receive(profiles(None));
    app.desktop
        .receive(Event::AccountRestored(Some(profile.clone())));
    app.app().invoke_select_tab(1);
    app.app().invoke_sync_list();
    assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
    use crate::sync::Status;
    app.desktop
        .receive(Event::Status(Status::Message("Fetching details…".into())));
    app.desktop.receive(Event::Status(Status::Progress {
        done: 100,
        total: 250,
        unit: "title",
    }));
    app.settle();
    assert!(
        app.app().get_empty_title().is_empty(),
        "first sync still says nothing here"
    );
    assert_eq!(app.app().get_sync_count(), "100 of 250 titles");
    assert_eq!(app.app().get_sync_fraction(), 0.4);
    app.capture("first-sync");
    assert_eq!(app.app().get_tab(), 1);
    assert_eq!(app.tab_placeholders(), crate::TABS.len());
    // Restrict the comparison to the train, outside the sky and reflections.
    let before = app.region(300..980, 530..549);
    app.frame(550);
    assert!(
        before != app.region(300..980, 530..549),
        "train should move"
    );
    app.app().invoke_select_tab(0);
    assert_eq!(app.app().get_tab(), 0);
    app.app().set_occluded(true);
    app.settle();
    let still = app.region(200..1080, 325..690);
    app.frame(550);
    assert!(still == app.region(200..1080, 325..690));
    app.app().set_occluded(false);
    app.desktop
        .receive(Event::Status(Status::Message("Loading covers…".into())));
    app.desktop.receive(Event::Status(Status::Progress {
        done: 2,
        total: 20,
        unit: "cover",
    }));
    app.resize(PhysicalSize::new(480, 480));
    app.settle();
    app.capture("first-sync-small");
    assert_eq!(app.app().get_sync_count(), "2 of 20 covers");
    assert_eq!(app.app().get_sync_fraction(), 0.1);
    app.desktop.receive(Event::Synced(
        Err("offline".into()),
        Ok(empty()),
        Some(profile.clone()),
    ));
    app.settle();
    assert!(!app.app().get_empty_title().is_empty());
    assert!(app.app().get_sync_count().is_empty());
    assert!(!app.app().get_show_train());
    assert!(app.app().get_can_sync());
    app.app().invoke_sync_list();
    assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
    assert!(app.app().get_show_train());
    // The worker publishes profile metadata before the new snapshot.
    app.desktop.receive(profiles(cached_list().last_sync));
    assert!(
        app.app().get_show_train(),
        "waiting for the synced snapshot"
    );
    app.desktop
        .receive(Event::Synced(Ok(true), Ok(cached_list()), Some(profile)));
    assert!(!app.app().get_show_train());
    app.settle();
    assert!(app.app().get_rows().row_count() > 0);
}

#[test]
fn startup_fast_cache_stays_visible_through_account_restore_and_failed_sync() {
    let (mut app, mut jobs) = OffscreenApp::starting();
    let profile = crate::sync::Profile {
        id: Some(7),
        name: None,
        avatar_url: None,
    };
    let tabs = app.region(48..760, 248..251);
    app.desktop.receive(Event::LibraryLoaded(Ok(cached_list())));
    app.frame(20);
    assert!(app.app().get_rows().row_count() > 0);
    app.capture("startup-cached");
    assert_eq!(app.tab_placeholders(), 0);
    let library = app.region(48..1232, 192..780);
    app.frame(400);
    assert!(
        tabs == app.region(48..760, 248..251),
        "counts moved the tab underline"
    );
    assert!(library == app.region(48..1232, 192..780));
    app.desktop
        .receive(Event::AccountRestored(Some(profile.clone())));
    app.settle();
    app.capture("startup-ready");
    assert!(app.app().get_can_edit() && app.app().get_can_add());
    assert!(jobs.try_recv().is_err(), "startup must not trigger a sync");
    app.app().invoke_sync_list();
    assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
    app.settle();
    assert!(library == app.region(48..1232, 192..780));
    assert!(!app.app().get_show_train());
    app.desktop
        .receive(Event::Status(crate::sync::Status::Progress {
            done: 50,
            total: 80,
            unit: "title",
        }));
    assert!(app.app().get_status_text().contains("50 of 80 titles"));
    assert!(app.app().get_rows().row_count() > 0);
    app.desktop.receive(Event::Synced(
        Err("offline".into()),
        Err("read failed".into()),
        Some(profile),
    ));
    app.settle();
    assert!(app.app().get_message().starts_with("Sync failed"));
    assert!(app.app().get_library_ready());
    assert!(library == app.region(48..1232, 192..780));
}

#[test]
fn library_notices_keep_the_tabs_and_cards_in_place() {
    let mut app = OffscreenApp::new();
    app.settle();
    let idle = app.region(48..600, 162..188);
    assert!(idle.iter().all(|pixel| *pixel == idle[0]));
    let library = app.region(48..760, 192..640);

    app.app().set_sending(true);
    app.settle();
    let saving = app.region(48..600, 162..188);
    assert!(idle != saving);
    assert!(library == app.region(48..760, 192..640));

    app.app().set_sending(false);
    app.app().set_pending(1);
    app.settle();
    let pending = app.region(48..600, 162..188);
    assert!(pending != idle && pending != saving);
    assert!(library == app.region(48..760, 192..640));
}

#[test]
fn status_tab_focus_outline_is_visible_inside_the_strip() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.settle();
    let above_label = app.region(53..128, 192..209);
    app.key(Key::Backtab);
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    // Watching is focused at the left edge. Its label and the selected
    // tab's underline are both outside this slice above the label.
    assert!(above_label != app.region(53..128, 192..209));
    app.key(Key::Return);
    assert_eq!(app.app().get_tab(), 0);
}

#[test]
fn pinned_tabs_keep_library_scroll_depth() {
    let mut app = OffscreenApp::new();
    // Both Watching and Completed have multiple rows at this width.
    app.resize(PhysicalSize::new(900, 800));
    let cards = |app: &OffscreenApp| app.region(48..440, 260..600);
    app.scroll(SCROLL_AREA, -200.);
    app.settle();
    app.click(PINNED_COMPLETED);
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    let switched = cards(&app);

    // Compare with scrolling Completed to the same depth from the top.
    app.scroll(SCROLL_AREA, 2000.);
    app.settle();
    let top = cards(&app);
    app.scroll(SCROLL_AREA, -200.);
    app.settle();
    let scrolled = cards(&app);
    assert!(top != scrolled, "Completed must be scrollable");
    assert!(
        switched == scrolled,
        "switching should show the same cards as scrolling 200px"
    );
    app.click(PINNED_COMPLETED);
    app.settle();
    assert!(
        cards(&app) == scrolled,
        "reselecting leaves the cards in place"
    );
    app.scroll(SCROLL_AREA, -100.);
    app.settle();
    assert!(
        cards(&app) != scrolled,
        "Completed still has room to scroll"
    );
}

#[test]
fn pinned_tabs_carry_the_clamped_depth_back_to_the_longer_list() {
    let mut app = OffscreenApp::new();
    // Watching has three rows and Completed has two.
    app.resize(PhysicalSize::new(900, 940));
    app.settle();
    // At the end of Completed, the search field is still visible below the tabs.
    let search = |app: &OffscreenApp| app.region(48..348, 135..240);
    app.click(WATCHING); // Compare the same focused tab before and after scrolling.
    app.settle();
    let watching_top = app.region(48..440, 72..400);
    app.scroll(SCROLL_AREA, -2000.);
    app.settle();

    app.click(PINNED_COMPLETED);
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    let clamped = search(&app);
    app.scroll(SCROLL_AREA, -2000.);
    app.settle();
    assert!(search(&app) == clamped, "Completed is already at the end");

    app.click(PINNED_WATCHING);
    app.settle();
    assert_eq!(app.app().get_tab(), 0);
    assert!(search(&app) == clamped, "search should stay in place");

    // Make Completed fit while Watching still has room for the carried offset.
    app.resize(PhysicalSize::new(900, 1200));
    app.settle();
    assert!(search(&app) == clamped, "Watching should still be scrolled");
    app.click(PINNED_COMPLETED);
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    app.click(WATCHING);
    app.settle();
    assert_eq!(app.app().get_tab(), 0);
    assert!(
        app.region(48..440, 72..400) == watching_top,
        "a fitting list carries zero"
    );
}

#[test]
fn library_search_progress_and_sticky_tabs() {
    let mut app = OffscreenApp::new();
    app.app()
        .set_message(crate::controller::last_sync_message(Some(
            "Last synced 2025-07-14 22:35:12 UTC",
        )));
    app.click(COMPLETED);
    app.move_to((20., 750.));
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    let completed = app.app().get_rows();
    let first = completed.row_data(0).expect("completed demo title");
    let completed_count = completed.row_count();
    assert!(completed_count > 1);
    app.capture("library");
    app.app().set_message("Sync complete".into());

    app.shortcut("f");
    app.type_text(first.title.as_str());
    app.settle();
    assert_eq!(app.app().get_query(), first.title);
    assert_eq!(app.app().get_rows().row_count(), 1);
    app.capture("search");
    app.click(CLEAR_SEARCH);
    app.settle();
    assert!(app.app().get_query().is_empty());
    assert_eq!(app.app().get_rows().row_count(), completed_count);

    app.click(WATCHING);
    app.move_to((20., 750.));
    app.settle();
    assert_eq!(app.app().get_tab(), 0);

    let before_hover = app.region(48..220, 416..624);
    app.move_to(COVER);
    app.frame(0);
    app.frame(75);
    let mid_hover = app.region(48..220, 416..624);

    app.frame(400);
    assert!(
        before_hover != mid_hover,
        "hover should begin before it settles"
    );
    assert!(
        mid_hover != app.region(48..220, 416..624),
        "hover should interpolate across frames"
    );

    let watching = app
        .app()
        .get_rows()
        .row_data(0)
        .expect("watching demo title");
    assert!(watching.total > watching.progress);
    app.move_to(COVER);
    app.settle();
    for episode in watching.progress + 1..=watching.total {
        app.click(INCREMENT);
        app.frame(0);
        if episode < watching.total {
            let updated = app
                .app()
                .get_rows()
                .row_data(0)
                .expect("updated episode count");
            assert_eq!(updated.progress, episode);
        }
    }
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    assert_eq!(app.app().get_query(), watching.title);
    let rows = app.app().get_rows();
    assert_eq!(rows.row_count(), 1);
    let completed_title = rows
        .row_data(0)
        .expect("completed title after the last episode");
    assert_eq!(completed_title.id, watching.id);
    assert_eq!(completed_title.progress, completed_title.total);
    app.move_to((20., 750.));
    app.settle();
    app.capture("progress-completed");
    app.click(INCREMENT);
    app.settle();
    assert!(
        app.app().get_panel().is_empty(),
        "the disabled + button should not open details"
    );
    assert_eq!(
        app.app()
            .get_rows()
            .row_data(0)
            .expect("completed entry")
            .progress,
        completed_title.total
    );

    app.click(CLEAR_SEARCH);
    app.move_to((20., 750.));
    app.resize(NARROW);
    app.settle();
    assert_eq!(app.ui.window().size(), NARROW);
    assert_eq!(app.app().get_rows().row_count(), completed_count + 1);

    app.resize(DESKTOP);
    app.click(WATCHING);
    app.settle();
    let before_scroll = app.region(48..760, 72..260);
    app.key(Key::PageDown);
    app.settle();
    assert!(before_scroll != app.region(48..760, 72..260));
    app.key(Key::PageUp);
    app.settle();
    assert!(before_scroll == app.region(48..760, 72..260));
    app.scroll(SCROLL_AREA, -460.);
    app.settle();
    assert!(
        before_scroll != app.region(48..760, 72..260),
        "scrolling should move the library content"
    );

    app.click(PINNED_FIND);
    app.settle();
    let find = app.panel(View::Find);
    find.key(Key::Escape);
    app.settle();
    app.assert_closed(View::Find, &find);

    app.click(PINNED_COMPLETED);
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    app.shortcut("f");
    app.settle();
    app.click(SEARCH);
    app.type_text("test");
    app.settle();
    assert_eq!(app.app().get_query(), "test", "shortcut reveals search");
}

#[test]
fn library_card_controls_accept_keyboard_and_first_pointer_clicks() {
    let mut app = OffscreenApp::new();
    let first = app
        .app()
        .get_rows()
        .row_data(0)
        .expect("first library entry");
    app.shortcut("f");
    app.key(Key::Tab); // First card details
    app.key(Key::Tab); // First card pencil
    app.key(Key::Space);
    app.settle();
    let editor = app.panel(View::Editor);
    assert_eq!(editor.global::<App>().get_selected().id, first.id);
    editor.key(Key::Escape);
    app.settle();
    app.assert_closed(View::Editor, &editor);

    app.shortcut("f");
    app.move_to((20., 750.));
    app.settle();
    // Click before a hover animation has time to run.
    app.click(INCREMENT);
    app.settle();
    let updated = app
        .app()
        .get_rows()
        .row_data(0)
        .expect("updated episode count");
    assert_eq!(updated.id, first.id);
    assert_eq!(updated.progress, first.progress + 1);
    assert!(app.app().get_panel().is_empty());
}

#[test]
fn clicking_episode_controls_does_not_leave_a_keyboard_action() {
    let mut app = OffscreenApp::new();
    let original = app.first_entry();
    app.focus_first_decrement();
    app.click(DECREMENT);
    app.key(Key::Space);
    app.settle();
    assert_eq!(app.first_entry().progress, original.progress - 1);

    app.click(INCREMENT);
    app.reactivate();
    app.key(Key::Return);
    app.settle();
    let updated = app.first_entry();
    assert_eq!(updated.id, original.id);
    assert_eq!(updated.progress, original.progress);
    assert!(app.app().get_panel().is_empty());
}

#[test]
fn keyboard_episode_focus_stays_visible_and_repeatable_after_switching_windows() {
    let mut app = OffscreenApp::new();
    let original = app.first_entry();
    app.focus_first_decrement();
    app.settle();
    let focused = app.region(88..135, 582..632);
    app.reactivate();
    app.settle();
    assert!(
        focused == app.region(88..135, 582..632),
        "the decrease button lost its focus indicator"
    );
    app.key(Key::Return);
    app.key(Key::Space);
    app.settle();
    assert_eq!(app.first_entry().progress, original.progress - 2);
    app.key(Key::Tab);
    app.settle();
    assert!(
        focused != app.region(88..135, 582..632),
        "the ring should move to increase"
    );
    app.key(Key::Return);
    app.settle();
    assert_eq!(app.first_entry().progress, original.progress - 1);
    app.key(Key::Backtab);
    app.key(Key::Space);
    app.settle();
    assert_eq!(app.first_entry().progress, original.progress - 2);
}

#[test]
fn scrolling_past_a_focused_episode_button_cannot_update_an_unseen_entry() {
    let mut app = OffscreenApp::new();
    let progress = |app: &OffscreenApp| {
        app.app()
            .get_rows()
            .iter()
            .map(|row| (row.id, row.progress))
            .collect::<Vec<_>>()
    };
    let before = progress(&app);
    for (width, active) in [(900, true), (520, true), (520, false)] {
        app.resize(PhysicalSize::new(width, 480));
        app.focus_first_decrement();
        app.settle();
        if !active {
            app.input_window()
                .dispatch_event(WindowEvent::WindowActiveChanged(false));
        }
        app.scroll((350., 380.), -2000.);
        app.settle();
        if !active {
            app.input_window()
                .dispatch_event(WindowEvent::WindowActiveChanged(true));
        }
        app.key(Key::Return);
        app.settle();
        assert_eq!(progress(&app), before, "width {width}, active {active}");
    }
}

#[test]
fn tab_follows_the_same_title_when_the_grid_recycles_cards() {
    let mut app = OffscreenApp::new();
    app.resize(PhysicalSize::new(520, 480));
    // Three titles per row. Every Watching entry has all four controls.
    app.shortcut("f");
    for _ in 0..9 {
        for _ in 0..4 {
            app.key(Key::Tab);
        }
        app.settle();
    }
    app.key(Key::Tab);
    app.settle();
    app.key(Key::Return);
    app.settle();
    assert_eq!(app.app().get_panel(), "details");
    assert_eq!(
        app.app().get_selected().id,
        app.app().get_rows().row_data(9).unwrap().id
    );
}

#[test]
fn reverse_tab_reveals_episode_buttons_below_the_pinned_tabs() {
    let mut app = OffscreenApp::new();
    app.resize(PhysicalSize::new(900, 480));
    app.shortcut("f");
    // Focus the first card in row two, then step back to row one's last title.
    for _ in 0..17 {
        app.key(Key::Tab);
    }
    app.settle();
    app.scroll((700., 380.), -120.);
    app.settle();
    app.key(Key::Backtab);
    app.settle();
    let increase = app.region(714..817, 132..190);
    app.key(Key::Backtab);
    app.settle();
    assert!(increase != app.region(714..817, 132..190));
}

#[test]
fn virtual_grid_requests_visible_rows_and_reaches_the_last_title() {
    let mut app = OffscreenApp::build(|| {
        let mut data = fixtures::library();
        let (template, fields) = data.swap_remove(0);
        let mut entries = Vec::new();
        for n in 1..=2004 {
            let mut item = template.clone();
            item.id = n;
            item.title = if n == 1 {
                LONG_TITLE.into()
            } else {
                format!("Paper Train {n:04}")
            };
            item.cover_data = None;
            item.details = "{}".into();
            item.episodes = None;
            entries.push((item, fields.clone()));
        }
        create_with_fixtures(entries)
    });
    let rows = app.app().get_rows();
    assert_eq!(rows.row_count(), 2004);
    let requests = Rc::new(Cell::new(0));
    let count = requests.clone();
    app.app().set_rows(
        Rc::new(rows.map(move |entry| {
            count.set(count.get() + 1);
            entry
        }))
        .into(),
    );
    app.settle();
    assert!(
        (1..100).contains(&requests.get()),
        "initial requests: {}",
        requests.get()
    );
    app.click(SCROLLBAR_END);
    app.settle();
    app.click((1144., 605.));
    app.settle();
    assert_eq!(app.app().get_panel(), "details");
    assert_eq!(app.app().get_selected().title, "Paper Train 2004");
    app.key(Key::Escape);
    app.settle();
    app.shortcut("f");
    app.settle();
    app.type_text("paper train 0001");
    app.settle();
    assert_eq!(app.app().get_rows().row_count(), 1);
    app.click(INCREMENT);
    app.settle();
    assert_eq!(
        app.app().get_rows().row_data(0).unwrap().progress,
        12,
        "unknown totals allow progress"
    );
    app.click(COVER);
    app.settle();
    assert_eq!(app.app().get_selected().title, LONG_TITLE);
}

#[test]
fn details_editor_and_destructive_actions() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.focus_first_decrement();
    app.settle();
    app.capture("progress");
    let before_details = app.region(820..1240, 100..400);
    app.click(COVER);
    app.frame(0);
    app.frame(95);
    let mid_details = app.region(820..1240, 100..400);

    app.frame(400);
    assert_eq!(app.app().get_panel(), "details");
    assert!(
        before_details != mid_details,
        "the details drawer should start opening"
    );
    assert!(
        mid_details != app.region(820..1240, 100..400),
        "the details drawer should interpolate across frames"
    );
    app.capture("details");
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_panel().is_empty());

    app.move_to(COVER);
    app.settle();
    let before_editor = app.region(380..900, 120..580);
    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    let draft = editor.global::<App>();
    assert!(app.app().get_panel().is_empty());
    assert!(
        before_editor == app.region(380..900, 120..580),
        "opening the editor should leave the library visible"
    );

    app.capture_panel(&editor, "editor");
    let original = draft.get_draft_notes();
    let sample_note = "For the weekend rewatch.";
    editor.click(EDITOR_NOTES);
    editor.shortcut("a");
    editor.type_text(sample_note);
    app.settle();
    assert_eq!(draft.get_draft_notes(), sample_note);
    editor.click(EDITOR_STATUS);
    app.frame(0);
    editor.key(Key::DownArrow);
    editor.key(Key::Return);
    app.settle();
    assert_eq!(draft.get_draft_status(), 2);
    editor.click(EDITOR_CLOSE);
    app.settle();
    let discard = app.panel(View::Prompt);
    assert_eq!(
        discard.global::<App>().get_confirm_accept(),
        "Discard changes"
    );
    discard.key(Key::Tab); // Discard changes
    discard.key(Key::Tab); // Wrap to Keep editing
    discard.key(Key::Return);
    app.settle();
    app.assert_closed(View::Prompt, &discard);
    assert_eq!(draft.get_draft_notes(), sample_note);
    assert_eq!(draft.get_draft_status(), 2);
    editor.key(Key::Escape);
    app.settle();
    let discard = app.panel(View::Prompt);
    discard.click(CONFIRM_ACTION);
    app.settle();
    app.assert_closed(View::Prompt, &discard);
    app.assert_closed(View::Editor, &editor);

    app.move_to(COVER);
    app.settle();
    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    let draft = editor.global::<App>();
    assert_eq!(draft.get_draft_notes(), original);
    assert_eq!(draft.get_draft_status(), 1);
    editor.click(DELETE);
    app.settle();
    let delete = app.panel(View::Prompt);
    assert_eq!(delete.global::<App>().get_confirm_accept(), "Remove entry");
    app.capture_panel(&delete, "delete");
    delete.key(Key::Escape);
    app.settle();
    app.assert_closed(View::Prompt, &delete);
    assert!(editor.window().is_visible());
    editor.click(EDITOR_NOTES);
    editor.shortcut("a");
    editor.type_text(sample_note);
    app.click(COVER);
    app.settle();
    assert_eq!(app.app().get_panel(), "details");
    assert_eq!(app.app().get_selected().notes, original);
    editor.click(SAVE);
    app.settle();
    app.assert_closed(View::Editor, &editor);
    assert_eq!(app.app().get_panel(), "details");
    assert_eq!(app.app().get_selected().notes, sample_note);
    app.key(Key::Escape);
    app.settle();
    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    let draft = editor.global::<App>();
    assert_eq!(draft.get_draft_notes(), sample_note);
    editor.click(EDITOR_SCORE);
    editor.shortcut("a");
    editor.type_text("99");
    editor.click(SAVE);
    app.settle();
    assert!(!draft.get_error().is_empty());
    assert!(editor.window().is_visible());
    editor.shortcut("w");
    app.settle();
    let discard = app.panel(View::Prompt);
    discard.key(Key::Escape);
    app.settle();
    app.assert_closed(View::Prompt, &discard);
    app.click(COVER);
    app.settle();
    assert_eq!(app.app().get_panel(), "details");
    assert_eq!(app.app().get_selected().id, draft.get_selected().id);
    editor.click(DELETE);
    app.settle();
    let delete = app.panel(View::Prompt);
    assert!(
        delete
            .global::<App>()
            .get_confirm_message()
            .contains("Unsaved")
    );
    let count = app.app().get_rows().row_count();
    delete.click(CONFIRM_ACTION);
    app.settle();
    assert_eq!(app.app().get_rows().row_count(), count - 1);
    assert!(app.app().get_panel().is_empty());
    app.assert_closed(View::Prompt, &delete);
    app.assert_closed(View::Editor, &editor);
}

#[test]
fn library_remains_usable_with_find_and_a_draft_open() {
    let mut app = OffscreenApp::new();
    app.click(FIND);
    app.settle();
    app.click(COMPLETED);
    app.settle();
    assert_eq!(
        app.app().get_tab(),
        1,
        "Find should leave the library usable"
    );
    let find = app.panel(View::Find);
    find.type_text("Ferry");
    find.key(Key::Return);
    app.settle();

    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    editor.click(EDITOR_NOTES);
    editor.shortcut("a");
    editor.type_text("Draft from the library");
    app.click(WATCHING);
    app.settle();
    assert_eq!(app.app().get_tab(), 0);
    app.click(COVER);
    app.settle();
    assert_eq!(app.app().get_panel(), "details");
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    app.click(EDIT);
    app.settle();
    assert_eq!(
        app.panel(View::Editor).global::<App>().get_draft_notes(),
        "Draft from the library"
    );
    assert_eq!(find.global::<App>().get_catalog_query(), "Ferry");
    assert!(find.window().is_visible());

    app.ui.window().dispatch_event(WindowEvent::CloseRequested);
    app.settle();
    let discard = app.panel(View::Prompt);
    assert_eq!(
        discard.global::<App>().get_confirm_accept(),
        "Discard and quit"
    );
    discard.window().dispatch_event(WindowEvent::CloseRequested);
    app.settle();
    app.assert_closed(View::Prompt, &discard);
    assert!(app.ui.window().is_visible());
    assert!(find.window().is_visible());
    assert_eq!(
        editor.global::<App>().get_draft_notes(),
        "Draft from the library"
    );
    find.shortcut("q");
    app.settle();
    let discard = app.panel(View::Prompt);
    discard.click(CONFIRM_ACTION);
    app.settle();
    app.assert_closed(View::Prompt, &discard);
    app.assert_closed(View::Editor, &editor);
    app.assert_closed(View::Find, &find);
    assert!(!app.ui.window().is_visible());
}

#[test]
fn view_in_list_reveals_title_under_identical_filter() {
    let title = "Skyline Post";
    let mut app = OffscreenApp::build(|| {
        let mut entries = fixtures::library();
        // Keep the exact match first in Completed and both filtered lists scrollable.
        for (i, (entry, _)) in entries.iter_mut().enumerate() {
            entry.status = if i % 2 == 0 { "COMPLETED" } else { "CURRENT" }.into();
            if i > 0 {
                entry.title = format!("{title} {i}");
            }
        }
        create_with_fixtures(entries)
    });
    app.shortcut("f");
    app.type_text(title);
    app.settle();
    assert_eq!(app.app().get_query(), title);
    app.scroll(SCROLL_AREA, -1000.);
    app.settle();
    app.click(PINNED_FIND);
    app.settle();
    let find = app.panel(View::Find);
    find.type_text(title);
    find.key(Key::Return);
    app.settle();
    find.click(CATALOG_FIRST_RESULT);
    app.settle();
    find.click(CATALOG_ADD);
    app.settle();
    app.assert_closed(View::Find, &find);
    assert_eq!(app.app().get_tab(), 1);
    assert_eq!(app.app().get_query(), title);
    app.click(COVER);
    app.settle();
    assert_eq!(app.app().get_selected().title, title);
}

#[test]
fn catalog_requires_submit_and_only_navigates_on_view_in_list() {
    let title = "The Midnight Ferry";
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.settle();
    let original_counts: Vec<_> = app.app().get_counts().iter().collect();
    app.click(FIND);
    app.settle();
    let find = app.panel(View::Find);
    let catalog = find.global::<App>();
    find.type_text(title);
    app.settle();
    assert_eq!(catalog.get_catalog_query(), title);
    assert_eq!(catalog.get_catalog().row_count(), 0);
    find.key(Key::Return);
    app.settle();
    let results = catalog.get_catalog();
    assert_eq!(results.row_count(), 1);
    let result = results.row_data(0).expect("catalog result");
    assert_eq!(result.title, title);
    assert!(!result.listed);
    find.click(CATALOG_FIRST_RESULT);
    app.settle();
    assert!(catalog.get_previewing());
    assert_eq!(catalog.get_selected().id, result.id);
    assert_eq!(catalog.get_draft_status(), 4);
    app.capture_panel(&find, "catalog");

    // A cached preview must keep its own status across another entry's draft.
    find.key(Key::Escape);
    app.settle();
    app.assert_closed(View::Find, &find);
    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    assert_eq!(editor.global::<App>().get_draft_status(), 1);
    app.click(FIND);
    app.settle();
    let find = app.panel(View::Find);
    let catalog = find.global::<App>();
    assert!(catalog.get_previewing());
    assert_eq!(catalog.get_selected().id, result.id);
    assert_eq!(catalog.get_draft_status(), 4);

    find.click(CATALOG_ADD);
    app.settle();
    assert!(find.window().is_visible());
    assert!(catalog.get_selected().local);
    assert_eq!(app.app().get_tab(), 1);
    assert!(app.app().get_query().is_empty());
    find.click(CATALOG_ADD);
    app.settle();
    app.assert_closed(View::Find, &find);
    assert!(editor.window().is_visible());
    editor.key(Key::Escape);
    app.settle();
    app.assert_closed(View::Editor, &editor);
    assert_eq!(app.app().get_tab(), 4);
    assert_eq!(app.app().get_query(), title);
    let added = app.app().get_rows().row_data(0).expect("added entry");
    assert!(added.listed);
    assert_eq!(added.id, result.id);
    assert_eq!(
        app.app().get_counts().row_data(4),
        Some(original_counts[4] + 1)
    );

    app.click(COMPLETED);
    app.click(CLEAR_SEARCH);
    app.settle();
    app.click(FIND);
    app.settle();
    let find = app.panel(View::Find);
    let catalog = find.global::<App>();
    assert!(
        catalog.get_catalog().row_data(0).unwrap().listed,
        "reopen should keep membership"
    );
    find.click((180., 116.));
    find.shortcut("a");
    find.type_text("The Amber Observatory");
    find.key(Key::Return);
    app.settle();
    find.click(CATALOG_FIRST_RESULT);
    app.settle();
    assert!(catalog.get_selected().local);
    assert_eq!(catalog.get_selected().status, "Completed");
    app.capture_panel(&find, "listed");
}

#[test]
fn numeric_fields_reject_mixed_paste_and_keep_one_decimal_for_scores() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.settle();
    app.click(EDIT);
    app.settle();

    let editor = app.panel(View::Editor);
    let draft = editor.global::<App>();

    // Copy from a free-text field into the synthetic platform clipboard.
    editor.click(EDITOR_NOTES);
    editor.shortcut("a");
    editor.type_text("12x3");
    editor.shortcut("a");
    editor.shortcut("c");
    for (field, expected) in [((640., 217.), "23"), ((640., 309.), "42")] {
        editor.click(field);
        editor.shortcut("a");
        editor.type_text(&format!("-a{expected}.+"));
        editor.shortcut("a");
        editor.shortcut("v");
    }
    assert_eq!(draft.get_draft_progress(), "23");
    assert_eq!(draft.get_draft_repeat(), "42");
    editor.click(EDITOR_SCORE);
    editor.shortcut("a");
    editor.type_text("7.5");
    editor.type_text("6.e-+");
    assert_eq!(draft.get_draft_score(), "7.5");
    editor.shortcut("a");
    editor.shortcut("v");
    assert_eq!(draft.get_draft_score(), "7.5");
    editor.shortcut("a");
    editor.key(Key::Backspace);
    assert!(draft.get_draft_score().is_empty());
    editor.type_text("-8,4");
    assert_eq!(draft.get_draft_score(), "8.4");
    editor.click(EDITOR_NOTES);
    editor.shortcut("a");
    editor.type_text("9,2");
    editor.shortcut("a");
    editor.shortcut("c");
    editor.click(EDITOR_SCORE);
    editor.shortcut("a");
    editor.shortcut("v");
    assert_eq!(draft.get_draft_score(), "9.2");
    editor.click((469., 211.));
    assert_eq!(draft.get_draft_score(), "9.3");
    editor.click((469., 222.));
    assert_eq!(draft.get_draft_score(), "9.2");
}

#[test]
fn saved_profiles_switch_offline_and_confirm_removal() {
    use crate::{
        storage::{LocalData, SavedProfile},
        worker::LocalAction,
    };
    let (mut app, mut jobs) = OffscreenApp::starting();
    let saved = |id, name: &str, titles, pending| SavedProfile {
        user_id: id,
        name: Some(name.into()),
        titles,
        pending,
        last_sync: (titles > 0).then(|| "yesterday".into()),
    };
    let profiles = || {
        Event::Profiles(vec![
            saved(7, "Evening Post", 0, 0),
            saved(8, "Summer Letters", 24, 2),
        ])
    };
    let fresh = || Snapshot {
        owner: Some(7),
        entries: vec![],
        pending: vec![],
        last_sync: None,
    };
    app.desktop.receive(Event::LibraryLoaded(Ok(fresh())));
    app.desktop.receive(profiles());
    app.desktop
        .receive(Event::AccountRestored(Some(crate::sync::Profile {
            id: Some(7),
            name: Some("Evening Post".into()),
            avatar_url: None,
        })));
    app.settle();
    assert!(app.app().get_empty_hint().contains("Sync list"));
    app.click(COMPLETED);
    app.app().invoke_open("account".into(), 0);
    app.settle();
    app.capture("profiles");
    app.resize(PhysicalSize::new(480, 480));
    app.settle();
    app.capture("profiles-narrow");
    app.resize(DESKTOP);
    app.settle();
    app.app().set_query("old filter".into());
    app.click((388., 336.));
    assert!(matches!(jobs.try_recv(), Ok(Job::Switch(8))));
    app.app().invoke_switch_profile(0);
    assert!(jobs.try_recv().is_err());
    let mut list = cached_list();
    list.owner = Some(8);
    app.desktop.receive(Event::LibraryLoaded(Ok(list)));
    app.desktop.receive(profiles());
    app.desktop.receive(Event::AccountRestored(None));
    app.settle();
    assert_eq!(app.app().get_account_name(), "Summer Letters");
    assert!(app.app().get_query().is_empty() && app.app().get_rows().row_count() > 0);
    assert!(app.app().get_can_edit() && !app.app().get_can_sync());
    assert!(jobs.try_recv().is_err(), "switching never syncs");
    app.app().invoke_remove_profile();
    assert!(matches!(
        jobs.try_recv(),
        Ok(Job::Inspect(LocalAction::Remove))
    ));
    let data = LocalData {
        edits: 2,
        accounts: 1,
    };
    app.desktop
        .receive(Event::Inspected(LocalAction::Remove, Ok(data)));
    let prompt = app.panel(View::Prompt);
    app.capture_panel(&prompt, "remove-profile");
    prompt.key(Key::Escape);
    assert!(jobs.try_recv().is_err());
    app.app().invoke_remove_profile();
    assert!(matches!(
        jobs.try_recv(),
        Ok(Job::Inspect(LocalAction::Remove))
    ));
    app.desktop
        .receive(Event::Inspected(LocalAction::Remove, Ok(data)));
    app.panel(View::Prompt).global::<App>().invoke_answer(true);
    assert!(
        matches!(jobs.try_recv(), Ok(Job::ApplyLocal(LocalAction::Remove, seen)) if seen == data)
    );
    app.desktop.receive(Event::AccountRestored(None));
    app.desktop.receive(Event::LocalResult(
        LocalAction::Remove,
        Err("private error".into()),
    ));
    assert!(app.app().get_error().contains("removing"));
    assert!(app.app().get_can_edit() && !app.app().get_connected());
    app.app().invoke_switch_profile(0);
    assert!(matches!(jobs.try_recv(), Ok(Job::Switch(7))));
    app.desktop.receive(Event::SwitchFailed);
    assert!(!app.app().get_busy() && app.app().get_can_edit());
    assert_eq!(app.app().get_account_name(), "Summer Letters");
    app.app().invoke_switch_profile(0);
    assert!(matches!(jobs.try_recv(), Ok(Job::Switch(7))));
    app.desktop.receive(Event::LibraryLoaded(Ok(fresh())));
    app.desktop.receive(profiles());
    app.desktop.receive(Event::AccountRestored(None));
    assert_eq!(app.app().get_rows().row_count(), 0);
    assert_eq!(app.app().get_account_name(), "Evening Post");
}

#[test]
fn local_removal_requires_confirmation_and_preserves_the_other_choice() {
    use crate::{storage::LocalData, worker::LocalAction};
    let (mut app, mut jobs) = OffscreenApp::starting();
    let profile = crate::sync::Profile {
        id: Some(7),
        name: Some("Evening Post".into()),
        avatar_url: None,
    };
    let data = LocalData {
        edits: 3,
        accounts: 2,
    };
    app.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
        entries: vec![],
        owner: Some(7),
        pending: vec![],
        last_sync: None,
    })));
    app.desktop
        .receive(Event::Profiles(vec![crate::storage::SavedProfile {
            user_id: 7,
            name: profile.name.clone(),
            titles: 0,
            pending: 0,
            last_sync: None,
        }]));
    app.desktop.receive(Event::AccountRestored(Some(profile)));
    app.settle();
    app.click(COMPLETED);
    app.click(ACCOUNT);
    app.settle();
    app.capture("local-data");
    app.resize(PhysicalSize::new(480, 480));
    app.settle();
    app.scroll((200., 270.), -600.);
    app.settle();
    app.capture("local-narrow");
    app.resize(DESKTOP);
    app.settle();
    app.click((104., 544.));
    assert!(matches!(
        jobs.try_recv(),
        Ok(Job::Inspect(LocalAction::Disconnect))
    ));
    app.desktop.receive(Event::Inspected(
        LocalAction::Disconnect,
        Ok(LocalData {
            edits: 1,
            accounts: 1,
        }),
    ));
    let prompt = app.panel(View::Prompt);
    app.capture_panel(&prompt, "disconnect");
    assert!(
        prompt
            .global::<App>()
            .get_confirm_message()
            .contains("1 pending edit")
    );
    prompt.key(Key::Escape);
    assert!(jobs.try_recv().is_err() && app.app().get_connected());
    assert!(!app.app().get_busy());

    for success in [false, true] {
        app.app().invoke_clear_local();
        assert!(matches!(
            jobs.try_recv(),
            Ok(Job::Inspect(LocalAction::Clear))
        ));
        app.desktop
            .receive(Event::Inspected(LocalAction::Clear, Ok(data)));
        let prompt = app.panel(View::Prompt);
        let dialog = prompt.global::<App>();
        assert!(dialog.get_confirm_message().contains("2 accounts"));
        app.capture_panel(&prompt, "clear-local");
        dialog.invoke_answer(true);
        assert!(
            matches!(jobs.try_recv(), Ok(Job::ApplyLocal(LocalAction::Clear, seen)) if seen == data)
        );
        app.desktop.receive(Event::LocalResult(
            LocalAction::Clear,
            if success {
                Ok(())
            } else {
                Err("private failure".into())
            },
        ));
        assert!(app.app().get_connected() && !app.app().get_busy());
        assert!(app.app().get_has_profile() && app.app().get_can_edit());
        assert_eq!(app.app().get_pending(), 0);
        assert_eq!(app.app().get_title_count(), 0);
        assert_eq!(app.app().get_error().is_empty(), success);
        assert!(!app.app().get_error().contains("private"));
    }

    app.app().invoke_disconnect();
    assert!(matches!(
        jobs.try_recv(),
        Ok(Job::Inspect(LocalAction::Disconnect))
    ));
    app.desktop.receive(Event::Inspected(
        LocalAction::Disconnect,
        Ok(Default::default()),
    ));
    app.panel(View::Prompt).global::<App>().invoke_answer(true);
    assert!(matches!(
        jobs.try_recv(),
        Ok(Job::ApplyLocal(LocalAction::Disconnect, _))
    ));
    app.desktop
        .receive(Event::LocalResult(LocalAction::Disconnect, Ok(())));
    assert!(!app.app().get_connected());
    app.app().invoke_clear_local();
    assert!(matches!(
        jobs.try_recv(),
        Ok(Job::Inspect(LocalAction::Clear))
    ));
    app.desktop
        .receive(Event::Inspected(LocalAction::Clear, Err("private".into())));
    assert!(!app.app().get_error().is_empty() && !app.app().get_busy());
    assert!(app.desktop.child(View::Prompt).is_none());
    assert!(jobs.try_recv().is_err());
}

#[test]
fn expired_access_allows_reconnecting_or_canceling() {
    use crate::sync::{Failure, Profile};
    let (mut app, mut jobs) = OffscreenApp::starting();
    let profile = Profile {
        id: Some(7),
        name: Some("Evening Post".into()),
        avatar_url: None,
    };
    let snapshot = || Snapshot {
        entries: vec![],
        owner: Some(7),
        pending: vec![],
        last_sync: None,
    };
    app.desktop.receive(Event::LibraryLoaded(Ok(snapshot())));
    app.desktop
        .receive(Event::AccountRestored(Some(profile.clone())));
    app.settle();
    app.click(COMPLETED);
    app.app().invoke_sync_list();
    assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
    app.desktop.receive(Event::Synced(
        Err(Failure::Unauthorized.into()),
        Ok(snapshot()),
        Some(profile.clone()),
    ));
    app.settle();
    assert!(app.app().get_message().contains("expired"));
    assert!(app.app().get_can_edit());
    assert!(!app.app().get_can_add() && !app.app().get_can_sync());
    app.app().set_has_profile(true);
    app.app().set_signin_enabled(true);
    app.click(ACCOUNT);
    app.settle();
    app.capture("reconnect");
    app.click(SWITCH_ACCOUNT);
    app.settle();
    assert!(app.app().get_switching());
    app.key(Key::Tab);
    app.key(Key::Return);
    app.settle();
    assert!(app.app().get_manual_signin());
    app.capture("renew");
    app.type_text("123");
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_client_id().is_empty());
    assert!(app.app().get_connected() && jobs.try_recv().is_err());
    app.resize(PhysicalSize::new(480, 480));
    app.settle();
    app.capture("expired-narrow");
    app.click((365., 36.));
    app.settle();
    assert_eq!(app.app().get_panel(), "account");
    assert!(app.app().get_switching());
    app.key(Key::Tab);
    app.key(Key::Return);
    app.settle();
    assert!(app.app().get_manual_signin());
    app.app().set_token("test-only".into());
    app.app().invoke_connect_account();
    assert!(matches!(jobs.try_recv(), Ok(Job::Connect(_))));
    assert!(app.app().get_token().is_empty());
    app.desktop
        .receive(Event::Connected(Err(Failure::Unauthorized.into())));
    app.settle();
    app.capture("rejected-narrow");
    assert!(app.app().get_error().contains("token"));
    assert_eq!(app.app().get_account_name(), "Evening Post");
    app.app().set_token("test-only".into());
    app.app().invoke_connect_account();
    assert!(matches!(jobs.try_recv(), Ok(Job::Connect(_))));
    app.desktop.receive(Event::Connected(Ok(profile)));
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_can_sync() && app.app().get_can_add());
    assert!(jobs.try_recv().is_err(), "sync stays manual");
}

#[test]
fn account_privacy_is_available_before_and_after_connecting() {
    let (mut app, mut jobs) = OffscreenApp::starting();
    app.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
        entries: vec![],
        owner: None,
        pending: vec![],
        last_sync: None,
    })));
    app.desktop.receive(Event::AccountRestored(None));
    app.settle();
    app.click(COMPLETED);
    app.click(ACCOUNT);
    app.settle();
    app.resize(PhysicalSize::new(480, 480));
    app.key(Key::Tab); // Authorize in browser
    app.key(Key::Tab); // Access token
    app.key(Key::Tab); // Clear local data (Connect is disabled)
    app.key(Key::Tab); // Privacy policy
    app.settle();
    app.capture("privacy-narrow");
    app.key(Key::Space);
    assert!(matches!(jobs.try_recv(), Ok(Job::Browser(Link::Privacy))));
    app.click(PRIVACY_AT_MIN_SIZE);
    assert!(matches!(jobs.try_recv(), Ok(Job::Browser(Link::Privacy))));

    app.desktop
        .receive(Event::Connected(Ok(crate::sync::Profile {
            id: Some(7),
            name: Some("Evening Post".into()),
            avatar_url: None,
        })));
    app.settle();
    app.key(Key::Tab); // Refresh all anime details
    app.key(Key::Tab); // Disconnect
    app.key(Key::Tab); // Clear local data
    app.settle();
    app.capture("local-keyboard");
    app.key(Key::Tab); // Privacy policy
    app.key(Key::Return);
    assert!(matches!(jobs.try_recv(), Ok(Job::Browser(Link::Privacy))));
    app.scroll((200., 270.), 600.);
    app.settle();
    app.click(SWITCH_ACCOUNT);
    app.settle();
    assert!(app.app().get_switching());
    app.click(PRIVACY_AT_MIN_SIZE);
    assert!(matches!(jobs.try_recv(), Ok(Job::Browser(Link::Privacy))));
    app.desktop.receive(Event::BrowserFailed(Link::Privacy));
    assert_eq!(app.app().get_error(), "Could not open your browser.");
}

#[test]
fn account_options_and_cancellation() {
    let mut app = OffscreenApp::build(|| create_with_fixtures(vec![]));
    app.app().set_message("Not synced yet".into());
    app.click(COMPLETED);
    app.app().set_has_profile(true);
    app.click(ACCOUNT);
    app.settle();
    assert_eq!(app.app().get_panel(), "account");
    app.click(REFRESH_DETAILS);
    app.settle();
    assert!(app.app().get_full());
    app.capture("sync");
    app.click(SWITCH_ACCOUNT);
    app.settle();
    assert!(app.app().get_switching());
    app.capture("manual-add");
    app.type_text("invalid-+.");
    assert!(app.app().get_client_id().is_empty());
    app.key(Key::Return);
    app.settle();
    assert!(app.app().get_error().contains("numeric"));
    app.type_text("1a2.3");
    assert_eq!(app.app().get_client_id(), "123");
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    assert!(app.app().get_connected());
    app.app().set_has_profile(false);
    app.app().set_connected(false);
    app.app().set_message(Default::default());
    app.click(ACCOUNT);
    app.settle();
    assert!(!app.app().get_switching());
    assert_eq!(app.app().get_version(), crate::VERSION);
    assert!(app.app().get_client_id().is_empty());
    assert!(app.app().get_error().is_empty());
    app.capture("version");
}

#[test]
fn scrolling_past_a_catalog_result_does_not_leave_it_active() {
    let mut app = OffscreenApp::new();
    app.click(FIND);
    app.settle();
    let find = app.panel(View::Find);
    let catalog = find.global::<App>();
    find.type_text("a");
    find.key(Key::Return);
    app.settle();
    assert!(catalog.get_catalog().row_count() > 7);
    find.click(CATALOG_FIRST_RESULT);
    app.settle();
    assert!(catalog.get_previewing());
    let first = catalog.get_selected().id;
    find.key(Key::Tab); // Second result
    find.key(Key::PageDown);
    app.settle();
    find.key(Key::Return);
    app.settle();
    assert_eq!(catalog.get_selected().id, first);
}

#[test]
fn catalog_paging_and_busy_guards() {
    let mut app = OffscreenApp::new();
    app.click(FIND);
    app.settle();
    let find = app.panel(View::Find);
    let catalog = find.global::<App>();
    find.type_text("Ferry");
    find.click((860., 116.));
    app.settle();
    assert_eq!(catalog.get_catalog().row_count(), 2);

    let page = Rc::new(Cell::new(1));
    let next = page.clone();
    catalog.on_more(move || next.set(next.get() + 1));
    let previous = page.clone();
    catalog.on_previous(move || previous.set(previous.get() - 1));
    catalog.set_has_more(true);
    app.settle();
    let prev = (52., 681.);
    let next = (290., 681.);
    find.click(prev);
    assert_eq!(page.get(), 1);
    find.click(next);
    assert_eq!(page.get(), 2);
    catalog.set_page(2);
    catalog.set_has_more(false);
    app.settle();
    find.click(next);
    assert_eq!(page.get(), 2);
    catalog.set_busy(true);
    app.settle();
    find.click(prev);
    assert_eq!(page.get(), 2);
    catalog.set_busy(false);
    app.settle();
    find.click(prev);
    assert_eq!(page.get(), 1);
}

#[test]
fn local_edits_stay_available_when_online_actions_are_disabled() {
    let mut app = OffscreenApp::new();
    app.app().set_can_add(false);
    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    assert!(!editor.global::<App>().get_can_add());
    editor.click(DELETE);
    app.settle();
    assert!(app.desktop.child(View::Prompt).is_none());
    editor.click(EDITOR_NOTES);
    editor.type_text("Finish on Friday");
    editor.click(SAVE);
    app.settle();
    app.assert_closed(View::Editor, &editor);
    app.click(EDIT);
    app.settle();
    let editor = app.panel(View::Editor);
    assert_eq!(editor.global::<App>().get_draft_notes(), "Finish on Friday");
}

fn open_completed_editor(app: &mut OffscreenApp) -> PanelWindow {
    app.click(COMPLETED);
    app.settle();
    app.click(EDIT);
    app.settle();
    app.panel(View::Editor)
}

#[test]
fn date_picker_applies_only_confirmed_days_and_checks_the_order() {
    let mut app = OffscreenApp::new();
    let editor = open_completed_editor(&mut app);
    let draft = editor.global::<App>();
    editor.click(START_DATE);
    app.settle();
    app.capture_panel(&editor, "date-picker");
    // September 2025 starts on Monday. Pick Monday 22 and Tuesday 23.
    editor.click((70., 491.));
    app.settle();
    assert_eq!(draft.get_draft_start(), "2025-09-07");
    editor.click((300., 617.));
    app.settle();
    assert_eq!(draft.get_draft_start(), "2025-09-22");
    editor.click(SAVE);
    app.settle();
    assert!(draft.get_error().contains("Finish date"));
    editor.click(FINISH_DATE);
    app.settle();
    editor.click((351., 491.));
    editor.click((538., 617.));
    app.settle();
    assert_eq!(draft.get_draft_finish(), "2025-09-23");
    editor.click(SAVE);
    app.settle();
    app.assert_closed(View::Editor, &editor);
    let editor = open_completed_editor(&mut app);
    let draft = editor.global::<App>();
    assert_eq!(draft.get_draft_start(), "2025-09-22");
    assert_eq!(draft.get_draft_finish(), "2025-09-23");
    editor.click(START_DATE);
    app.settle();
    editor.click((186., 320.)); // Next month
    editor.click((320., 320.)); // Next year
    editor.key(Key::Return);
    app.settle();
    assert_eq!(draft.get_draft_start(), "2026-10-22");
}

#[test]
fn date_picker_clears_and_cancels_without_filling_blank_or_partial_dates() {
    let mut app = OffscreenApp::build(|| {
        let mut entries = fixtures::library();
        let (_, fields) = entries
            .iter_mut()
            .find(|(e, _)| e.status == "COMPLETED")
            .unwrap();
        fields["startedAt"] = serde_json::json!({"year":2024,"month":2,"day":null});
        create_with_fixtures(entries)
    });
    let editor = open_completed_editor(&mut app);
    let draft = editor.global::<App>();
    assert!(draft.get_partial_start());
    editor.click(START_DATE);
    app.settle();
    editor.key(Key::PageDown);
    editor.key(Key::Escape);
    app.settle();
    assert!(editor.window().is_visible());
    assert!(app.desktop.child(View::Prompt).is_none());
    assert!(draft.get_draft_start().is_empty());
    editor.click((471., 309.));
    app.settle();
    assert!(draft.get_draft_finish().is_empty());
    editor.click(FINISH_DATE);
    app.settle();
    editor.click((322., 617.)); // Today
    editor.click((446., 617.)); // Cancel
    app.settle();
    assert!(draft.get_draft_finish().is_empty());
    editor.click(SAVE);
    app.settle();
    app.assert_closed(View::Editor, &editor);
    let editor = open_completed_editor(&mut app);
    let draft = editor.global::<App>();
    assert!(draft.get_partial_start());
    assert!(draft.get_draft_finish().is_empty());
}

#[test]
fn date_picker_fits_the_minimum_window_and_supports_the_keyboard() {
    let mut app = OffscreenApp::new();
    let editor = open_completed_editor(&mut app);
    let draft = editor.global::<App>();
    let size = PhysicalSize::new(480, 440);
    editor.window().set_size(size);
    app.settle();
    assert_eq!(editor.window().size(), size);
    editor.click((329., 295.));
    app.settle();
    editor.key(Key::PageUp);
    editor.key(Key::RightArrow);
    editor.key(Key::Return);
    app.settle();
    assert_eq!(draft.get_draft_start(), "2025-08-08");
    editor.click((104., 381.));
    app.settle();
    editor.key(Key::DownArrow);
    editor.key(Key::Return);
    app.settle();
    assert_eq!(draft.get_draft_finish(), "2025-09-28");
}

#[cfg(any(not(feature = "demo"), feature = "signin-trial"))]
#[test]
fn browser_signin_needs_confirmation_and_close_cancels_the_attempt() {
    let (mut app, _) = OffscreenApp::starting();
    app.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
        entries: vec![],
        owner: None,
        pending: vec![],
        last_sync: None,
    })));
    app.desktop.receive(Event::AccountRestored(None));
    let state = app.app();
    state.invoke_select_tab(crate::tab_index("COMPLETED"));
    if cfg!(feature = "signin-trial") {
        state.set_demo(true);
        state.set_signin_trial(true);
        state.set_version("AniTrack · Sign-in trial".into());
    } else {
        state.set_signin_enabled(crate::signin::configured().is_some());
        assert!(state.get_signin_enabled());
    }
    state.invoke_open("account".into(), 0);
    app.settle();
    app.capture("browser-start");
    let state = app.app();
    state.set_signin_stage("waiting".into());
    state.set_match_number("123456".into());
    app.settle();
    app.capture("browser-waiting");
    app.resize(PhysicalSize::new(480, 480));
    app.settle();
    app.capture("browser-narrow");
    app.resize(DESKTOP);
    app.app().set_signin_stage("confirm".into());
    app.app().set_candidate_name("Evening Post".into());
    app.settle();
    app.capture("browser-confirm");
    assert!(!app.app().get_connected());
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    assert!(app.app().get_signin_stage().is_empty());
    assert!(app.app().get_candidate_name().is_empty());
}

#[test]
fn enabled_browser_signin_keeps_the_manual_form_available() {
    let (mut app, mut jobs) = OffscreenApp::starting();
    app.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
        entries: vec![],
        owner: None,
        pending: vec![],
        last_sync: None,
    })));
    app.desktop.receive(Event::AccountRestored(None));
    let state = app.app();
    assert!(!state.get_signin_enabled());
    state.invoke_select_tab(crate::tab_index("COMPLETED"));
    state.set_signin_enabled(true);
    state.invoke_open("account".into(), 0);
    app.settle();
    app.capture("browser-account");
    app.key(Key::Tab);
    app.key(Key::Return);
    app.settle();
    assert!(app.app().get_manual_signin());
    app.capture("authorize");
    // Compare the left margin, away from the blinking caret.
    let redirect = app.region(22..52, 246..302);
    app.key(Key::Backtab);
    app.settle();
    app.capture("redirect-focus");
    assert!(
        redirect != app.region(22..52, 246..302),
        "the read-only URL needs a focus indicator"
    );
    app.key(Key::Tab);
    app.type_text("123");
    assert_eq!(app.app().get_client_id(), "123");
    app.app().set_token("test-only".into());
    app.app().invoke_connect_account();
    assert!(matches!(jobs.try_recv(), Ok(Job::Connect(_))));
    assert!(app.app().get_token().is_empty());
    app.desktop
        .receive(Event::Connected(Ok(crate::sync::Profile {
            id: Some(7),
            name: Some("Evening Post".into()),
            avatar_url: None,
        })));
    assert!(!app.app().get_manual_signin());
    app.settle();
    app.click(SWITCH_ACCOUNT);
    app.settle();
    assert!(app.app().get_switching());
    assert!(!app.app().get_manual_signin());
    app.capture("connect");
    assert!(jobs.try_recv().is_err());
}
