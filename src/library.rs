use crate::{
    App, TABS, covers, details,
    storage::{self, Entry},
};
use slint::{Model, ModelExt, VecModel};
use std::{collections::HashMap, rc::Rc, sync::Arc};

#[derive(Default)]
pub struct Library {
    pub entries: Vec<Rc<Entry>>,
    pub covers: Rc<covers::Covers>,
    pub pending: HashMap<i32, Arc<storage::Edit>>,
    rows: Rc<VecModel<(Rc<Entry>, bool)>>,
}

impl Library {
    pub fn entry_mut(&mut self, id: i32) -> Option<&mut Rc<Entry>> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    // Only a successful local save should move the user. Background
    // confirmations update the entry without interrupting navigation.
    pub fn apply_local_edit(
        &mut self,
        edit: &storage::Edit,
        status: String,
    ) -> Option<(String, String)> {
        let item = Rc::make_mut(self.entry_mut(edit.id)?);
        item.progress = edit.progress;
        if item.status == status {
            return None;
        }
        item.status = status;
        Some((item.status.clone(), item.title.clone()))
    }

    fn filtered(&self, tab: &str, search: &str) -> Vec<&Rc<Entry>> {
        let query = search.to_lowercase();
        let mut visible: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                e.status == tab && (query.is_empty() || e.title.to_lowercase().contains(&query))
            })
            .collect();
        // Keep the requested title in the first batch even when its name
        // also occurs in many other titles.
        if !query.is_empty()
            && let Some(index) = visible.iter().position(|e| e.title == search)
        {
            visible[..=index].rotate_right(1);
        }
        visible
    }
}

pub fn next_episode(progress: i32, total: Option<i32>, delta: i32) -> Option<i32> {
    let value = progress.checked_add(delta)?;
    (value >= 0 && (delta < 0 || total.is_none_or(|max| value <= max))).then_some(value)
}

impl Library {
    pub fn entry(&self, id: i32) -> Option<&Rc<Entry>> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn connect(&self, app: &App) {
        let covers = self.covers.clone();
        // Keep only compressed data and lightweight entry handles in the model.
        // The Slint grid requests decoded images for visible rows.
        app.set_rows(
            Rc::new(
                self.rows
                    .clone()
                    .map(move |(entry, pending)| details::anime(&entry, &covers, pending)),
            )
            .into(),
        );
        self.refresh(app);
    }

    pub fn refresh(&self, app: &App) {
        app.set_pending(self.pending.len() as i32);
        app.set_title_count(self.entries.len() as i32);
        app.set_counts(
            TABS.map(|(status, _)| {
                self.entries.iter().filter(|e| e.status == status).count() as i32
            })
            .into(),
        );
        let visible = self.filtered(TABS[app.get_tab() as usize].0, &app.get_query());
        let rows = visible
            .iter()
            .map(|e| (Rc::clone(e), self.pending.contains_key(&e.id)));
        if !self
            .rows
            .iter()
            .map(|(e, _)| e.id)
            .eq(visible.iter().map(|e| e.id))
        {
            self.rows.set_vec(rows.collect::<Vec<_>>());
            return;
        }
        // Preserve the grid and its animations on a progress or pending change.
        for (i, row) in rows.enumerate() {
            if self
                .rows
                .row_data(i)
                .is_some_and(|(entry, pending)| !Rc::ptr_eq(&entry, &row.0) || pending != row.1)
            {
                self.rows.set_row_data(i, row);
            }
        }
    }
}

#[test]
fn local_status_changes_follow_the_title_and_clearing_search_restores_the_tab() {
    let entry = Entry {
        id: 1,
        title: "Movie".into(),
        status: "PLANNING".into(),
        progress: 0,
        episodes: Some(1),
        cover_url: None,
        cover_data: None,
        details: "{}".into(),
    };
    let mut library = Library {
        entries: vec![
            Rc::new(Entry {
                id: 2,
                status: "COMPLETED".into(),
                title: "Another Movie".into(),
                ..entry.clone()
            }),
            Rc::new(Entry {
                id: 3,
                status: "COMPLETED".into(),
                title: "Other".into(),
                ..entry.clone()
            }),
            Rc::new(entry),
        ],
        ..Default::default()
    };
    let edit = storage::Edit {
        user_id: 4,
        id: 1,
        progress: 1,
        patch: None,
    };
    let (tab, search) = library.apply_local_edit(&edit, "COMPLETED".into()).unwrap();
    assert_eq!((&*tab, &*search), ("COMPLETED", "Movie"));
    assert_eq!(library.filtered(&tab, &search)[0].id, 1);
    assert_eq!(library.filtered(&tab, "").len(), 3);
    assert_eq!(library.apply_local_edit(&edit, "COMPLETED".into()), None);
    assert_eq!(
        library.apply_local_edit(&edit, "PAUSED".into()),
        Some(("PAUSED".into(), "Movie".into()))
    );
    assert_eq!(library.filtered("PAUSED", "movie")[0].progress, 1);
}

#[test]
fn episode_bounds_allow_unknown_totals() {
    assert_eq!(next_episode(0, None, -1), None);
    assert_eq!(next_episode(12, Some(12), 1), None);
    assert_eq!(next_episode(12, None, 1), Some(13));
    assert_eq!(next_episode(12, Some(12), -1), Some(11));
}
