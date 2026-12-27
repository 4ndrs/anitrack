use std::{cell::RefCell, collections::HashSet, rc::Rc};

use model::{Draft, Library, TABS};
use slint::{CloseRequestResponse, ComponentHandle, Model, VecModel};

mod fixtures;
mod frame;
#[cfg(test)]
mod headless;
mod library;
mod model;

// Adapt only the data types required by the production transition rules.
// Neither mode links production storage, credentials, or the sync client.
#[path = "../../../src/progress.rs"]
mod progress;
mod storage {
    pub type AppResult<T> = Result<T, Box<dyn std::error::Error>>;
    pub struct State {
        pub status: String,
        pub progress: i32,
    }
}

slint::include_modules!();

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = library::argument(std::env::args_os().skip(1))?;
    let snapshot = path.as_deref().map(library::read).transpose()?;
    frame::init()?;
    let ui = match snapshot {
        Some(snapshot) => create_with_library(snapshot)?,
        None => create_app()?,
    };
    Ok(ui.run()?)
}

struct Session {
    library: Library,
    rows: Rc<VecModel<Anime>>,
    touched: HashSet<&'static str>,
    closing_window: bool,
}

fn tab_index(status: &str) -> i32 {
    TABS.iter().position(|t| t.0 == status).unwrap() as i32
}

impl Session {
    fn anime(&self, id: usize) -> Anime {
        let e = &self.library.entries[id];
        Anime {
            id: id as i32,
            cover: e.cover.image.clone(),
            accent: e.cover.accent,
            title: e.title.into(),
            synopsis: e.synopsis.into(),
            year: 2025 - (id % 8) as i32,
            format: "TV".into(),
            release_status: "Finished".into(),
            studio: fixtures::STUDIOS[id % fixtures::STUDIOS.len()].into(),
            genres: fixtures::genres(e.title).into(),
            average: 88 - (id * 7 % 23) as i32,
            status: e.status_label().into(),
            progress: e.progress,
            total: e.total,
            listed: e.status != "UNLISTED",
            notes: e.notes.as_str().into(),
            score: e.score.to_string().into(),
            repeat: e.repeat,
            start: e.start.as_str().into(),
            finish: e.finish.as_str().into(),
        }
    }

    fn refresh(&self, demo: &Demo) {
        demo.set_tab(tab_index(self.library.tab));
        demo.set_query(self.library.search.as_str().into());
        demo.set_counts(
            TABS.map(|(status, _)| {
                self.library
                    .entries
                    .iter()
                    .filter(|e| e.status == status)
                    .count() as i32
            })
            .into(),
        );
        let visible = self.library.visible();
        // Keep the existing cards alive during a step so progress can animate.
        if self
            .rows
            .iter()
            .map(|row| row.id as usize)
            .eq(visible.iter().copied())
        {
            for (index, id) in visible.into_iter().enumerate() {
                let row = self.anime(id);
                if self.rows.row_data(index).as_ref() != Some(&row) {
                    self.rows.set_row_data(index, row);
                }
            }
        } else {
            self.rows.set_vec(
                visible
                    .into_iter()
                    .map(|id| self.anime(id))
                    .collect::<Vec<_>>(),
            );
        }
    }

    fn catalog(&self, demo: &Demo) {
        let results = self.library.catalog(&demo.get_catalog_query());
        demo.set_previewing(false);
        demo.set_draft_status(tab_index("PLANNING"));
        demo.set_catalog(
            Rc::new(VecModel::from(
                results
                    .into_iter()
                    .map(|id| self.anime(id))
                    .collect::<Vec<_>>(),
            ))
            .into(),
        );
    }

    fn open(&mut self, demo: &Demo, panel: slint::SharedString, id: usize) {
        self.touched.clear();
        demo.set_error(Default::default());
        match panel.as_str() {
            "catalog" => {
                demo.set_catalog_query(Default::default());
                self.catalog(demo);
            }
            "editor" | "details" => {
                let entry = &self.library.entries[id];
                demo.set_selected(self.anime(id));
                if panel == "editor" {
                    demo.set_draft_status(tab_index(entry.status));
                    demo.set_draft_score(entry.score.to_string().into());
                    demo.set_draft_progress(entry.progress.to_string().into());
                    demo.set_draft_repeat(entry.repeat.to_string().into());
                    demo.set_draft_notes(entry.notes.as_str().into());
                    demo.set_draft_start(entry.start.as_str().into());
                    demo.set_draft_finish(entry.finish.as_str().into());
                }
            }
            _ => {}
        }
        demo.set_panel(panel);
    }

    fn draft(&self, demo: &Demo) -> Draft {
        let id = demo.get_selected().id as usize;
        let mut draft = Draft::new(&self.library.entries[id]);
        draft.entry.status = TABS[demo.get_draft_status() as usize].0;
        draft.entry.notes = demo.get_draft_notes().to_string();
        draft.entry.start = demo.get_draft_start().to_string();
        draft.entry.finish = demo.get_draft_finish().to_string();
        draft.progress = demo.get_draft_progress().to_string();
        draft.repeat = demo.get_draft_repeat().to_string();
        draft.score = demo.get_draft_score().to_string();
        draft.touched.clone_from(&self.touched);
        draft
    }

    fn dirty(&self, demo: &Demo) -> bool {
        if demo.get_panel() != "editor" {
            return false;
        }
        let mut draft = self.draft(demo);
        draft.touched.clear();
        draft != Draft::new(&self.library.entries[demo.get_selected().id as usize])
    }

    fn dismiss(&self, demo: &Demo) {
        demo.set_panel(Default::default());
        demo.set_error(Default::default());
        self.refresh(demo);
    }
}

fn window() -> Result<AppWindow, slint::PlatformError> {
    let ui = AppWindow::new()?;
    frame::connect(&ui);
    let demo = ui.global::<Demo>();
    demo.set_version(env!("CARGO_PKG_VERSION").into());
    demo.set_tabs(TABS.map(|t| t.1.into()).into());
    Ok(ui)
}

// Imported data never enters the editable demo session.
fn create_with_library(snapshot: library::Library) -> Result<AppWindow, slint::PlatformError> {
    let ui = window()?;
    snapshot.connect(&ui);
    Ok(ui)
}

fn create_app() -> Result<AppWindow, slint::PlatformError> {
    let ui = window()?;
    let demo = ui.global::<Demo>();
    let session = Rc::new(RefCell::new(Session {
        library: Library::demo(),
        rows: Rc::new(VecModel::default()),
        touched: HashSet::new(),
        closing_window: false,
    }));
    demo.set_rows(session.borrow().rows.clone().into());
    session.borrow().refresh(&demo);

    // Every callback shares the same session and keeps only a weak window
    // reference, so closing the app releases all sample data and images.
    macro_rules! connect {
        ($name:ident, |$s:ident, $d:ident $(, $arg:ident)*| $body:block) => {{
            let window = ui.as_weak();
            let state = session.clone();
            demo.$name(move |$($arg),*| {
                let ui = window.unwrap();
                let $d = &ui.global::<Demo>();
                let $s = &mut *state.borrow_mut();
                $body
            });
        }};
    }

    connect!(on_filter, |s, d| {
        s.library.search = d.get_query().to_string();
        s.refresh(d);
    });
    connect!(on_select_tab, |s, d, tab| {
        s.library.tab = TABS[tab as usize].0;
        s.refresh(d);
    });
    connect!(on_step, |s, d, id, delta| {
        match s.library.step(id as usize, delta) {
            Ok(()) => {
                d.set_error(Default::default());
                s.refresh(d);
            }
            Err(error) => d.set_error(error.to_string().into()),
        }
    });
    connect!(on_open, |s, d, panel, id| {
        s.open(d, panel, id as usize);
    });
    connect!(on_close, |s, d| {
        if s.dirty(d) {
            d.set_confirm("discard".into());
        } else {
            s.dismiss(d);
        }
    });
    connect!(on_touch, |s, _d, key| {
        if let Some(field) = ["status", "repeat", "startedAt", "completedAt"]
            .into_iter()
            .find(|field| key == *field)
        {
            s.touched.insert(field);
        }
    });
    connect!(on_save, |s, d| {
        let id = d.get_selected().id as usize;
        match s.draft(d).save(&mut s.library, id) {
            Ok(()) => s.dismiss(d),
            Err(error) => d.set_error(error.to_string().into()),
        }
    });
    connect!(on_remove, |_s, d| {
        d.set_confirm("delete".into());
    });
    connect!(on_answer, |s, d, yes| {
        if yes {
            match d.get_confirm().as_str() {
                "delete" => s.library.remove(d.get_selected().id as usize),
                "discard" if s.closing_window => {
                    let _ = slint::quit_event_loop();
                }
                _ => {}
            }
            s.dismiss(d);
        }
        s.closing_window = false;
        d.set_confirm(Default::default());
    });
    connect!(on_search_catalog, |s, d| {
        if d.get_panel() == "catalog" {
            s.catalog(d);
        }
    });
    connect!(on_preview, |s, d, id| {
        d.set_selected(s.anime(id as usize));
        d.set_previewing(true);
        d.set_draft_status(tab_index("PLANNING"));
    });
    connect!(on_add, |s, d, id| {
        s.library
            .add(id as usize, TABS[d.get_draft_status() as usize].0);
        s.dismiss(d);
    });
    connect!(on_reset, |s, d| {
        s.library = Library::demo();
        s.dismiss(d);
    });

    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        let ui = weak.unwrap();
        let demo = ui.global::<Demo>();
        let mut state = session.borrow_mut();
        if state.dirty(&demo) {
            state.closing_window = true;
            demo.set_confirm("discard".into());
            CloseRequestResponse::KeepWindowShown
        } else {
            CloseRequestResponse::HideWindow
        }
    });
    Ok(ui)
}
