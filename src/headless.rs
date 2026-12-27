//! Offscreen interaction tests and optional captures of the fictional demo library.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelExt, PhysicalSize, Rgb8Pixel, SharedString,
};

use crate::{App, AppWindow, create_with_fixtures, fixtures};

const DESKTOP: PhysicalSize = PhysicalSize::new(1280, 800);
const NARROW: PhysicalSize = PhysicalSize::new(560, 800);
const LONG_TITLE: &str = "Paper Train 0001 and the Station Beyond the Mountain Where Every Letter Finds Its Way Home Before the First Snow";
// Targets are in logical pixels relative to the 1280 × 800 content area.
const WATCHING: (f32, f32) = (80., 304.);
const COMPLETED: (f32, f32) = (194., 304.);
const SEARCH: (f32, f32) = (140., 427.);
const CLEAR_SEARCH: (f32, f32) = (326., 427.);
const COVER: (f32, f32) = (135., 605.);
const EDIT: (f32, f32) = (75., 521.);
const INCREMENT: (f32, f32) = (159., 691.);
const SCROLL_AREA: (f32, f32) = (740., 650.);
const SCROLLBAR_END: (f32, f32) = (
    if cfg!(target_os = "linux") {
        1269.
    } else {
        1275.
    },
    793.,
);
const PINNED_FIND: (f32, f32) = (1210., 100.);
const EDITOR_STATUS: (f32, f32) = (360., 292.);
const EDITOR_NOTES: (f32, f32) = (360., 510.);
const KEEP_EDITING: (f32, f32) = (614., 438.);
const DISCARD: (f32, f32) = (756., 438.);
const SAVE: (f32, f32) = (944., 678.);
const FIND: (f32, f32) = (1160., 189.);
const CATALOG_FIRST_RESULT: (f32, f32) = (286., 250.);
const CATALOG_ADD: (f32, f32) = (1020., 494.);
const ACCOUNT: (f32, f32) = (1062., 36.);
const CLOSE_WINDOW: (f32, f32) = (1248., 36.);
const REFRESH_DETAILS: (f32, f32) = (40., 348.);
const SWITCH_ACCOUNT: (f32, f32) = (210., 225.);
const DELETE: (f32, f32) = (315., 677.);
const EDITOR_SCORE: (f32, f32) = (630., 292.);
const START_DATE: (f32, f32) = (360., 384.);
const FINISH_DATE: (f32, f32) = (630., 384.);

struct OffscreenPlatform {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
}

impl Platform for OffscreenPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}

pub(crate) fn setup_controller_test() -> (Rc<MinimalSoftwareWindow>, Rc<Cell<Duration>>) {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(OffscreenPlatform {
        window: window.clone(),
        clock: clock.clone(),
    }))
    .expect("install offscreen Slint platform");

    (window, clock)
}

struct OffscreenApp {
    ui: AppWindow,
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

    fn build(build_ui: impl FnOnce() -> Result<AppWindow, slint::PlatformError>) -> Self {
        let (window, clock) = setup_controller_test();
        let ui = build_ui().expect("build test component");
        ui.set_offscreen(true);
        // Keep the in-memory controller and render controls as they appear in production.
        let state = ui.global::<App>();
        assert!(
            state.get_demo(),
            "The offscreen renderer requires an isolated session"
        );
        state.set_demo(false);
        state.set_message("Sync complete".into());
        state.set_account_name("Evening Post".into());
        ui.show().expect("initialize component in memory");
        ui.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        let output = std::env::var_os("ANITRACK_SLINT_SCREENSHOTS").map(PathBuf::from);
        if let Some(output) = &output {
            std::fs::create_dir_all(output).expect("create screenshot directory");
        }
        let mut app = Self {
            ui,
            window,
            clock,
            size: DESKTOP,
            pixels: Vec::new(),
            output,
        };
        app.resize(DESKTOP);
        app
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

    fn move_to(&self, (x, y): (f32, f32)) {
        self.ui.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
    }

    fn click(&self, (x, y): (f32, f32)) {
        self.move_to((x, y));
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    fn scroll(&self, (x, y): (f32, f32), delta_y: f32) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(x, y),
                delta_x: 0.,
                delta_y,
            });
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.ui
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.ui
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    fn shortcut(&self, key: &str) {
        self.ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        self.key(key);
        self.ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
    }

    fn type_text(&self, text: &str) {
        for key in text.chars() {
            self.key(key.to_string());
        }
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
}

#[test]
fn library_search_progress_and_sticky_tabs() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.move_to((20., 750.));
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    let completed = app.app().get_rows();
    let first = completed.row_data(0).expect("completed demo title");
    let completed_count = completed.row_count();
    assert!(completed_count > 1);
    app.capture("library");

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

    let before_hover = app.region(48..220, 500..708);
    app.move_to(COVER);
    app.frame(0);
    app.frame(75);
    let mid_hover = app.region(48..220, 500..708);

    app.frame(400);
    assert!(
        before_hover != mid_hover,
        "hover should begin before it settles"
    );
    assert!(
        mid_hover != app.region(48..220, 500..708),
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
    assert_eq!(
        app.app().get_panel(),
        "catalog",
        "the compact Find anime button should remain clickable while scrolled"
    );
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_panel().is_empty());

    app.click((COMPLETED.0, PINNED_FIND.1));
    app.settle();
    assert_eq!(app.app().get_tab(), 1);
    app.click(SEARCH);
    app.type_text("test");
    app.settle();
    assert_eq!(app.app().get_query(), "test", "new tabs start at the top");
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
    app.move_to(COVER);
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
    assert_eq!(app.app().get_panel(), "editor");
    assert!(
        before_editor != app.region(380..900, 120..580),
        "the editor should render over the library"
    );

    app.capture("editor");
    let original = app.app().get_draft_notes();
    let sample_note = "For the weekend rewatch.";
    app.click(EDITOR_NOTES);
    app.shortcut("a");
    app.type_text(sample_note);
    app.settle();
    assert_eq!(app.app().get_draft_notes(), sample_note);
    app.click(EDITOR_STATUS);
    app.frame(0);
    app.key(Key::DownArrow);
    app.key(Key::Return);
    app.settle();
    assert_eq!(app.app().get_draft_status(), 2);
    app.click(CLOSE_WINDOW);
    app.settle();
    assert_eq!(app.app().get_confirm(), "discard");
    app.click(KEEP_EDITING);
    app.settle();
    assert_eq!(app.app().get_panel(), "editor");
    app.key(Key::Escape);
    app.settle();
    assert_eq!(app.app().get_confirm(), "discard");

    app.click(KEEP_EDITING);
    app.settle();
    assert!(app.app().get_confirm().is_empty());
    assert_eq!(app.app().get_panel(), "editor");
    app.key(Key::Escape);
    app.settle();
    assert_eq!(app.app().get_confirm(), "discard");
    app.click(DISCARD);
    app.settle();
    assert!(app.app().get_panel().is_empty());

    app.move_to(COVER);
    app.settle();
    app.click(EDIT);
    app.settle();
    assert_eq!(app.app().get_draft_notes(), original);
    assert_eq!(app.app().get_draft_status(), 1);
    app.click(DELETE);
    app.settle();
    assert_eq!(app.app().get_confirm(), "delete");
    app.capture("delete");
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_confirm().is_empty());
    assert_eq!(app.app().get_panel(), "editor");
    app.click(EDITOR_NOTES);
    app.shortcut("a");
    app.type_text(sample_note);
    app.click(SAVE);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    app.click(EDIT);
    app.settle();
    assert_eq!(app.app().get_draft_notes(), sample_note);
    app.click(EDITOR_SCORE);
    app.shortcut("a");
    app.type_text("99");
    app.click(SAVE);
    app.settle();
    assert!(!app.app().get_error().is_empty());
    assert_eq!(app.app().get_panel(), "editor");
    app.shortcut("w");
    app.settle();
    assert_eq!(app.app().get_confirm(), "discard");
    app.key(Key::Escape);
    app.settle();
    assert_eq!(app.app().get_panel(), "editor");
    app.click(DELETE);
    app.settle();
    assert!(app.app().get_confirm_message().contains("Unsaved"));
    let count = app.app().get_rows().row_count();
    app.click((761., 464.));
    app.settle();
    assert_eq!(app.app().get_rows().row_count(), count - 1);
    assert!(app.app().get_panel().is_empty());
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
    assert_eq!(app.app().get_panel(), "catalog");
    app.type_text(title);
    app.settle();
    assert_eq!(app.app().get_catalog_query(), title);
    assert_eq!(app.app().get_catalog().row_count(), 0);
    app.key(Key::Return);
    app.settle();
    let results = app.app().get_catalog();
    assert_eq!(results.row_count(), 1);
    let result = results.row_data(0).expect("catalog result");
    assert_eq!(result.title, title);
    assert!(!result.listed);
    app.click(CATALOG_FIRST_RESULT);
    app.settle();
    assert!(app.app().get_previewing());
    assert_eq!(app.app().get_selected().id, result.id);
    assert_eq!(app.app().get_draft_status(), 4);
    app.capture("catalog");

    // A cached preview must keep its own status across another entry's draft.
    app.key(Key::Escape);
    app.settle();
    app.click(EDIT);
    app.settle();
    assert_eq!(app.app().get_draft_status(), 1);
    app.key(Key::Escape);
    app.settle();
    app.click(FIND);
    app.settle();
    assert!(app.app().get_previewing());
    assert_eq!(app.app().get_selected().id, result.id);
    assert_eq!(app.app().get_draft_status(), 4);

    app.click(CATALOG_ADD);
    app.settle();
    assert_eq!(app.app().get_panel(), "catalog");
    assert!(app.app().get_selected().local);
    app.click(CATALOG_ADD);
    app.settle();
    assert!(app.app().get_panel().is_empty());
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
    assert!(
        app.app().get_catalog().row_data(0).unwrap().listed,
        "reopen should keep membership"
    );
    app.shortcut("a");
    app.type_text("The Amber Observatory");
    app.key(Key::Return);
    app.settle();
    app.click(CATALOG_FIRST_RESULT);
    app.settle();
    assert!(app.app().get_selected().local);
    assert_eq!(app.app().get_selected().status, "Completed");
    app.capture("listed");
}

#[test]
fn account_options_and_cancellation() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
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
    app.capture("connect");
    app.type_text("invalid");
    app.key(Key::Return);
    app.settle();
    assert!(app.app().get_error().contains("numeric"));
    app.key(Key::Escape);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    assert!(app.app().get_connected());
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
fn catalog_paging_and_busy_guards() {
    let mut app = OffscreenApp::new();
    app.click(FIND);
    app.settle();
    app.type_text("Ferry");
    app.click((1030., 165.));
    app.settle();
    assert_eq!(app.app().get_catalog().row_count(), 2);

    let page = Rc::new(Cell::new(1));
    let next = page.clone();
    app.app().on_more(move || next.set(next.get() + 1));
    let previous = page.clone();
    app.app()
        .on_previous(move || previous.set(previous.get() - 1));
    app.app().set_has_more(true);
    app.settle();
    let prev = (222., 723.);
    let next = (460., 723.);
    app.click(prev);
    assert_eq!(page.get(), 1);
    app.click(next);
    assert_eq!(page.get(), 2);
    app.app().set_page(2);
    app.app().set_has_more(false);
    app.settle();
    app.click(next);
    assert_eq!(page.get(), 2);
    app.app().set_busy(true);
    app.settle();
    app.click(prev);
    assert_eq!(page.get(), 2);
    app.app().set_busy(false);
    app.settle();
    app.click(prev);
    assert_eq!(page.get(), 1);
}

#[test]
fn local_edits_stay_available_when_online_actions_are_disabled() {
    let mut app = OffscreenApp::new();
    let deletes = Rc::new(Cell::new(0));
    let count = deletes.clone();
    app.app().on_remove(move || count.set(count.get() + 1));
    app.app().set_can_add(false);
    app.click(EDIT);
    app.settle();
    assert_eq!(app.app().get_panel(), "editor");
    app.click(DELETE);
    assert_eq!(deletes.get(), 0);
    app.click(EDITOR_NOTES);
    app.type_text("Finish on Friday");
    app.click(SAVE);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    app.click(EDIT);
    app.settle();
    assert_eq!(app.app().get_draft_notes(), "Finish on Friday");
}

#[test]
fn editor_keeps_invalid_dates_in_the_draft_until_corrected() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.settle();
    app.click(EDIT);
    app.settle();
    app.click(START_DATE);
    app.shortcut("a");
    app.type_text("2025-11-07");
    app.click(SAVE);
    app.settle();
    assert!(app.app().get_error().contains("Finish date"));
    assert_eq!(app.app().get_draft_start(), "2025-11-07");
    app.click(FINISH_DATE);
    app.shortcut("a");
    app.type_text("2025-11-08");
    app.click(SAVE);
    app.settle();
    assert!(app.app().get_panel().is_empty());
    app.click(EDIT);
    app.settle();
    assert_eq!(app.app().get_draft_start(), "2025-11-07");
    assert_eq!(app.app().get_draft_finish(), "2025-11-08");
}
