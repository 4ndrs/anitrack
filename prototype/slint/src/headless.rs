//! Offscreen interaction tests and optional captures of the fictional demo library.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelExt, PhysicalSize, Rgb8Pixel, SharedString,
};

use crate::{AppWindow, Demo, create_app};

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
const RESET: (f32, f32) = (235., 297.);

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
        Self::build(create_app)
    }

    // Screenshots always use built-in art and an isolated, generated database.
    fn read_only() -> Self {
        Self::build(|| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("fictional.db");
            let conn = rusqlite::Connection::open(&path).unwrap();
            crate::library::create_db(&conn);
            conn.execute_batch(
                "WITH RECURSIVE numbers(n) AS (
                    VALUES(1) UNION ALL SELECT n + 1 FROM numbers WHERE n < 2004
                 )
                 INSERT INTO entries(status, title, progress, details)
                 SELECT 'CURRENT', printf('Paper Train %04d', n), 3, '{}' FROM numbers",
            )
            .unwrap();
            conn.execute("UPDATE entries SET title = ?1 WHERE id = 1", [LONG_TITLE])
                .unwrap();
            for (title, episodes, png) in [
                (
                    "The Amber Observatory",
                    1,
                    &include_bytes!("../assets/orbit.png")[..],
                ),
                ("Quiet Coast", 12, include_bytes!("../assets/coast.png")),
                ("Gate of the Dawn", 24, include_bytes!("../assets/gate.png")),
                (
                    "Night Bus Express",
                    13,
                    include_bytes!("../assets/dusk.png"),
                ),
                ("Paper Mountains", 6, include_bytes!("../assets/peaks.png")),
                (
                    "Spring in Reverse",
                    11,
                    include_bytes!("../assets/garden.png"),
                ),
            ] {
                let cover = format!("data:image/png;base64,{}", STANDARD.encode(png));
                conn.execute(
                    "INSERT INTO entries(status, title, progress, episodes, cover_data, details)
                     VALUES('COMPLETED', ?1, ?2, ?2, ?3, '{}')",
                    rusqlite::params![title, episodes, cover],
                )
                .unwrap();
            }
            drop(conn);
            crate::create_with_library(crate::library::read(&path).unwrap())
        })
    }

    fn build(build_ui: impl FnOnce() -> Result<AppWindow, slint::PlatformError>) -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        let clock = Rc::new(Cell::new(Duration::ZERO));
        slint::platform::set_platform(Box::new(OffscreenPlatform {
            window: window.clone(),
            clock: clock.clone(),
        }))
        .expect("install offscreen Slint platform");

        let ui = build_ui().expect("build test component");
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

    fn demo(&self) -> Demo<'_> {
        self.ui.global::<Demo>()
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
fn demo_library_interactions() {
    let mut app = OffscreenApp::new();
    app.click(COMPLETED);
    app.move_to((20., 750.));
    app.settle();
    assert_eq!(app.demo().get_tab(), 1);
    let completed = app.demo().get_rows();
    let first = completed.row_data(0).expect("completed demo title");
    let completed_count = completed.row_count();
    assert!(completed_count > 1);
    app.capture("completed");

    app.click(SEARCH);
    app.type_text(first.title.as_str());
    app.settle();
    assert_eq!(app.demo().get_query(), first.title);
    assert_eq!(app.demo().get_rows().row_count(), 1);
    app.capture("search");
    app.click(CLEAR_SEARCH);
    app.settle();
    assert!(app.demo().get_query().is_empty());
    assert_eq!(app.demo().get_rows().row_count(), completed_count);

    app.click(WATCHING);
    app.move_to((20., 750.));
    app.settle();
    assert_eq!(app.demo().get_tab(), 0);
    app.capture("watching");
    let before_hover = app.region(48..220, 500..708);
    app.move_to(COVER);
    app.frame(0);
    app.frame(75);
    let mid_hover = app.region(48..220, 500..708);
    app.capture("hover-transition");
    app.frame(400);
    assert!(
        before_hover != mid_hover,
        "hover should begin before it settles"
    );
    assert!(
        mid_hover != app.region(48..220, 500..708),
        "hover should interpolate across frames"
    );
    app.capture("hover");

    let watching = app
        .demo()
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
                .demo()
                .get_rows()
                .row_data(0)
                .expect("updated episode count");
            assert_eq!(updated.progress, episode);
        }
    }
    app.settle();
    assert_eq!(app.demo().get_tab(), 1);
    assert_eq!(app.demo().get_query(), watching.title);
    let rows = app.demo().get_rows();
    assert_eq!(rows.row_count(), 1);
    let completed_title = rows
        .row_data(0)
        .expect("completed title after the last episode");
    assert_eq!(completed_title.id, watching.id);
    assert_eq!(completed_title.progress, completed_title.total);
    app.capture("episode-completed");
    app.click(INCREMENT);
    app.settle();
    assert!(
        app.demo().get_panel().is_empty(),
        "the disabled + button should not open details"
    );
    assert_eq!(
        app.demo()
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
    assert_eq!(app.demo().get_rows().row_count(), completed_count + 1);
    app.capture("completed-narrow");

    app.resize(DESKTOP);
    app.click(WATCHING);
    app.settle();
    let before_scroll = app.region(48..760, 72..260);
    app.scroll(SCROLL_AREA, -460.);
    app.settle();
    assert!(
        before_scroll != app.region(48..760, 72..260),
        "scrolling should move the library content"
    );
    app.capture("watching-scrolled");
    app.click(PINNED_FIND);
    app.settle();
    assert_eq!(
        app.demo().get_panel(),
        "catalog",
        "the compact Find anime button should remain clickable while scrolled"
    );
    app.key(Key::Escape);
    app.settle();
    assert!(app.demo().get_panel().is_empty());

    app.click((COMPLETED.0, PINNED_FIND.1));
    app.settle();
    assert_eq!(app.demo().get_tab(), 1);
    app.click(SEARCH);
    app.type_text("test");
    app.settle();
    assert_eq!(app.demo().get_query(), "test", "new tabs start at the top");
}

#[test]
fn read_only_cards_have_no_edit_targets() {
    let mut app = OffscreenApp::read_only();
    assert!(app.demo().get_read_only());
    app.settle();
    app.capture("read-only-long-title");
    for target in [EDIT, INCREMENT] {
        app.click(target);
        app.settle();
        assert_eq!(app.demo().get_panel(), "details");
        let entry = app.demo().get_selected();
        assert_eq!(entry.title, LONG_TITLE);
        assert_eq!((entry.progress, entry.total), (3, 0));
        assert!(entry.synopsis.is_empty());
        if target == EDIT {
            app.capture("read-only-details");
        }
        app.key(Key::Escape);
        app.settle();
        assert!(app.demo().get_panel().is_empty());
    }

    app.click(FIND);
    app.settle();
    assert!(app.demo().get_panel().is_empty());
    app.click(ACCOUNT);
    app.settle();
    app.click(RESET);
    app.settle();
    assert_eq!(app.demo().get_panel(), "account");
    app.capture("read-only-account");
    app.key(Key::Escape);
    app.settle();
    assert!(app.demo().get_panel().is_empty());
}

#[test]
fn read_only_grid_requests_visible_rows_and_reaches_the_last_title() {
    let mut app = OffscreenApp::read_only();
    let rows = app.demo().get_rows();
    assert_eq!(rows.row_count(), 2004);
    let requests = Rc::new(Cell::new(0));
    let count = requests.clone();
    app.demo().set_rows(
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
    assert_eq!(app.demo().get_panel(), "details");
    assert_eq!(app.demo().get_selected().title, "Paper Train 2004");
    app.key(Key::Escape);
    app.settle();
    app.click((COMPLETED.0, PINNED_FIND.1));
    app.move_to((20., 750.));
    app.settle();
    let rows = app.demo().get_rows();
    assert_eq!(rows.row_count(), 6);
    assert!(rows.row_data(0).unwrap().cover.size().width > 0);
    app.capture("read-only");
    app.click(SEARCH);
    app.type_text("coast");
    app.settle();
    assert_eq!(app.demo().get_rows().row_count(), 1);
    app.click(COVER);
    app.settle();
    assert_eq!(app.demo().get_selected().title, "Quiet Coast");
}

#[test]
fn demo_details_and_editor() {
    let mut app = OffscreenApp::new();
    app.click(WATCHING);
    app.move_to(COVER);
    app.settle();
    let before_details = app.region(820..1240, 100..400);
    app.click(COVER);
    app.frame(0);
    app.frame(95);
    let mid_details = app.region(820..1240, 100..400);
    app.capture("details-transition");
    app.frame(400);
    assert_eq!(app.demo().get_panel(), "details");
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
    assert!(app.demo().get_panel().is_empty());

    app.move_to(COVER);
    app.settle();
    let before_editor = app.region(380..900, 120..580);
    app.click(EDIT);
    app.settle();
    assert_eq!(app.demo().get_panel(), "editor");
    assert!(
        before_editor != app.region(380..900, 120..580),
        "the editor should render over the library"
    );

    let original = app.demo().get_draft_notes();
    let sample_note = "For the weekend rewatch.";
    app.click(EDITOR_NOTES);
    app.key(Key::End);
    app.type_text(sample_note);
    app.settle();
    assert!(app.demo().get_draft_notes().ends_with(sample_note));
    app.capture("editor");

    app.click(EDITOR_STATUS);
    app.frame(0);
    app.key(Key::DownArrow);
    app.key(Key::Return);
    app.settle();
    assert_eq!(app.demo().get_draft_status(), 1);
    app.click(CLOSE_WINDOW);
    app.settle();
    assert_eq!(app.demo().get_confirm(), "discard");
    app.click(KEEP_EDITING);
    app.settle();
    assert_eq!(app.demo().get_panel(), "editor");
    app.key(Key::Escape);
    app.settle();
    assert_eq!(app.demo().get_confirm(), "discard");
    app.capture("editor-discard");
    app.click(KEEP_EDITING);
    app.settle();
    assert!(app.demo().get_confirm().is_empty());
    assert_eq!(app.demo().get_panel(), "editor");
    app.key(Key::Escape);
    app.settle();
    assert_eq!(app.demo().get_confirm(), "discard");
    app.click(DISCARD);
    app.settle();
    assert!(app.demo().get_panel().is_empty());

    app.move_to(COVER);
    app.settle();
    app.click(EDIT);
    app.settle();
    assert_eq!(app.demo().get_draft_notes(), original);
    assert_eq!(app.demo().get_draft_status(), 0);
    app.click(EDITOR_NOTES);
    app.key(Key::End);
    app.type_text(sample_note);
    app.click(SAVE);
    app.settle();
    assert!(app.demo().get_panel().is_empty());
    let saved = app.demo().get_rows().row_data(0).expect("saved entry");
    assert!(saved.notes.ends_with(sample_note));
}

#[test]
fn demo_catalog_and_reset() {
    let title = "The Midnight Ferry";
    let mut app = OffscreenApp::new();
    let original_counts: Vec<_> = app.demo().get_counts().iter().collect();
    app.click(FIND);
    app.settle();
    assert_eq!(app.demo().get_panel(), "catalog");
    app.type_text(title);
    app.settle();
    assert_eq!(app.demo().get_catalog_query(), title);
    let results = app.demo().get_catalog();
    assert_eq!(results.row_count(), 1);
    let result = results.row_data(0).expect("catalog result");
    assert_eq!(result.title, title);
    assert!(!result.listed);
    app.click(CATALOG_FIRST_RESULT);
    app.settle();
    assert!(app.demo().get_previewing());
    assert_eq!(app.demo().get_selected().id, result.id);
    assert_eq!(app.demo().get_draft_status(), 4);
    app.capture("catalog-preview");

    app.click(CATALOG_ADD);
    app.settle();
    assert!(app.demo().get_panel().is_empty());
    assert_eq!(app.demo().get_tab(), 4);
    assert_eq!(app.demo().get_query(), title);
    let added = app.demo().get_rows().row_data(0).expect("added entry");
    assert!(added.listed);
    assert_eq!(added.id, result.id);
    assert_eq!(
        app.demo().get_counts().row_data(4),
        Some(original_counts[4] + 1)
    );

    app.click(ACCOUNT);
    app.settle();
    assert_eq!(app.demo().get_panel(), "account");
    app.capture("account");
    app.click(RESET);
    app.settle();
    assert!(app.demo().get_panel().is_empty());
    assert!(app.demo().get_query().is_empty());
    assert_eq!(app.demo().get_tab(), 0);
    assert_eq!(
        app.demo().get_counts().iter().collect::<Vec<_>>(),
        original_counts
    );
}
