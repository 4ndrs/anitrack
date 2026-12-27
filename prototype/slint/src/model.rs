use crate::{
    fixtures, progress,
    storage::{AppResult, State},
};
use chrono::{Local, NaiveDate};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub const TABS: [(&str, &str); 6] = [
    ("CURRENT", "Watching"),
    ("COMPLETED", "Completed"),
    ("PAUSED", "On hold"),
    ("DROPPED", "Dropped"),
    ("PLANNING", "Planning"),
    ("REPEATING", "Rewatching"),
];

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub title: &'static str,
    pub status: &'static str,
    pub progress: i32,
    pub total: i32,
    pub cover: fixtures::Cover,
    pub synopsis: &'static str,
    pub notes: String,
    pub repeat: i32,
    pub score: f64,
    pub start: String,
    pub finish: String,
}

impl Entry {
    pub fn status_label(&self) -> &'static str {
        TABS.iter()
            .find(|t| t.0 == self.status)
            .map_or("Not on your list", |t| t.1)
    }
}

pub struct Library {
    pub entries: Vec<Entry>,
    pub tab: &'static str,
    pub search: String,
}

impl Library {
    pub fn demo() -> Self {
        Self {
            entries: fixtures::titles()
                .into_iter()
                .map(|(title, status, progress, total, cover, synopsis)| Entry {
                    title,
                    status,
                    progress,
                    total,
                    cover,
                    synopsis,
                    notes: String::new(),
                    repeat: 0,
                    score: 0.,
                    start: String::new(),
                    finish: String::new(),
                })
                .collect(),
            tab: "CURRENT",
            search: String::new(),
        }
    }

    pub fn visible(&self) -> Vec<usize> {
        let query = self.search.to_lowercase();
        let mut ids: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.status == self.tab && e.title.to_lowercase().contains(&query))
            .map(|(id, _)| id)
            .collect();
        if let Some(position) = ids
            .iter()
            .position(|&i| self.entries[i].title == self.search)
        {
            ids[..=position].rotate_right(1);
        }
        ids
    }

    pub fn catalog(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let mut results: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.title.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
        results.sort_by_key(|&id| self.entries[id].status != "UNLISTED");
        results
    }

    pub fn step(&mut self, id: usize, delta: i32) -> AppResult<()> {
        let mut entry = self.entries[id].clone();
        entry.progress = (entry.progress + delta).clamp(0, entry.total);
        self.save(id, entry, &HashSet::new())
    }

    fn save(&mut self, id: usize, mut entry: Entry, touched: &HashSet<&str>) -> AppResult<()> {
        let old = &self.entries[id];
        let before = State {
            status: old.status.into(),
            progress: old.progress,
        };
        let fields = Map::from_iter([
            ("startedAt".into(), progress::date_input(&old.start)?),
            ("completedAt".into(), progress::date_input(&old.finish)?),
            ("repeat".into(), json!(old.repeat)),
        ]);
        let mut changes = Map::new();
        // An explicit choice still overrides an automatic update when the user
        // changes a field back to its original value before saving.
        if entry.status != old.status || touched.contains("status") {
            changes.insert("status".into(), json!(entry.status));
        }
        if entry.repeat != old.repeat || touched.contains("repeat") {
            changes.insert("repeat".into(), json!(entry.repeat));
        }
        for (key, value, previous) in [
            ("startedAt", &entry.start, &old.start),
            ("completedAt", &entry.finish, &old.finish),
        ] {
            if value != previous || touched.contains(key) {
                if !value.is_empty()
                    && (value.len() != 10
                        || value.parse::<NaiveDate>().is_err()
                        || value.starts_with("0000"))
                {
                    return Err("Use a valid date in YYYY-MM-DD format".into());
                }
                changes.insert(key.into(), progress::date_input(value)?);
            }
        }
        let local_date = Local::now().date_naive().to_string();
        let today = progress::date_input(&local_date)?;
        progress::advance(
            &before,
            entry.progress,
            Some(old.total),
            &fields,
            &mut changes,
            &today,
        )?;
        progress::validate_dates(&fields, &changes)?;
        if let Some((status, _)) = TABS
            .iter()
            .find(|t| changes.get("status").is_some_and(|s| s == t.0))
        {
            entry.status = status;
        }
        if let Some(n) = changes.get("repeat").and_then(Value::as_i64) {
            entry.repeat = n as i32;
        }
        for (key, target) in [
            ("startedAt", &mut entry.start),
            ("completedAt", &mut entry.finish),
        ] {
            // An automatic date from advance is always today's date.
            if changes.get(key) == Some(&today) {
                target.clone_from(&local_date);
            }
        }
        if old.status != entry.status {
            self.tab = entry.status;
            self.search = entry.title.into();
        }
        self.entries[id] = entry;
        Ok(())
    }

    pub fn add(&mut self, id: usize, status: &'static str) {
        let entry = &mut self.entries[id];
        entry.status = status;
        self.tab = entry.status;
        self.search = entry.title.into();
    }

    pub fn remove(&mut self, id: usize) {
        let entry = &mut self.entries[id];
        entry.status = "UNLISTED";
        entry.progress = 0;
        entry.start.clear();
        entry.finish.clear();
        entry.repeat = 0;
        entry.score = 0.;
        entry.notes.clear();
        self.search.clear();
    }
}

#[derive(Clone, PartialEq)]
pub struct Draft {
    pub entry: Entry,
    pub progress: String,
    pub repeat: String,
    pub score: String,
    pub touched: HashSet<&'static str>,
}

impl Draft {
    pub fn new(e: &Entry) -> Self {
        Self {
            entry: e.clone(),
            progress: e.progress.to_string(),
            repeat: e.repeat.to_string(),
            score: e.score.to_string(),
            touched: HashSet::new(),
        }
    }

    pub fn save(self, library: &mut Library, id: usize) -> AppResult<()> {
        let mut entry = self.entry;
        entry.progress = self
            .progress
            .parse()
            .ok()
            .filter(|n| (0..=entry.total).contains(n))
            .ok_or("Enter a whole episode number within the series length")?;
        entry.score = self
            .score
            .parse()
            .ok()
            .filter(|n: &f64| (0.0..=10.).contains(n) && (n * 10.).fract() == 0.)
            .ok_or("Use a score from 0 to 10 with at most one decimal")?;
        entry.repeat = self
            .repeat
            .parse()
            .ok()
            .filter(|n| (0..=1000).contains(n))
            .ok_or("Enter a rewatch count from 0 to 1000")?;
        library.save(id, entry, &self.touched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewatch_completion_follows_title_and_preserves_dates() {
        let mut library = Library::demo();
        assert_eq!(library.visible().len(), 12);
        let id = library.catalog("moonlit")[0];
        let entry = &mut library.entries[id];
        entry.start = "2024-01-01".into();
        entry.finish = "2024-01-13".into();
        library.step(id, 1).unwrap();
        assert_eq!(library.tab, "COMPLETED");
        assert_eq!(library.search, "Moonlit Circuit");
        assert_eq!(library.visible(), vec![id]);
        assert_eq!(library.entries[id].finish, "2024-01-13");
        assert_eq!(library.entries[id].repeat, 1);
        library.step(id, 1).unwrap();
        assert_eq!(library.entries[id].repeat, 1);
    }

    #[test]
    fn explicit_choices_override_automatic_completion() {
        let mut library = Library::demo();
        let id = library.visible()[0];
        let mut draft = Draft::new(&library.entries[id]);
        draft.progress = draft.entry.total.to_string();
        draft.touched.insert("status");
        draft.entry.notes = "Keep here until the finale discussion".into();
        draft.save(&mut library, id).unwrap();
        assert_eq!(library.tab, "CURRENT");
        assert_eq!(library.entries[id].status, "CURRENT");
        assert!(library.entries[id].finish.is_empty());
        assert_eq!(
            library.entries[id].notes,
            "Keep here until the finale discussion"
        );
    }

    #[test]
    fn invalid_edits_do_not_change_the_library() {
        let mut library = Library::demo();
        let before = library.entries[0].clone();
        let mut draft = Draft::new(&before);
        draft.entry.notes = "Unsaved".into();
        draft.entry.start = "2025-02-29".into();
        assert!(draft.clone().save(&mut library, 0).is_err());
        draft.entry.start = "2025-02-28".into();
        draft.entry.finish = "2025-02-27".into();
        assert!(draft.clone().save(&mut library, 0).is_err());
        draft.entry.finish = "2025-03-01".into();
        draft.score = "10.1".into();
        assert!(draft.clone().save(&mut library, 0).is_err());
        draft.score = "9.5".into();
        draft.progress = "13".into();
        assert!(draft.save(&mut library, 0).is_err());
        assert!(library.entries[0] == before);
    }

    #[test]
    fn catalog_add_start_and_remove_are_session_local() {
        let mut library = Library::demo();
        let id = library.catalog("fERRY")[0];
        assert_eq!(library.entries[id].title, "The Midnight Ferry");
        let original = library.entries[id].clone();
        library.add(id, "PLANNING");
        assert_eq!(library.visible(), vec![id]);
        library.step(id, 1).unwrap();
        assert_eq!(library.tab, "CURRENT");
        assert!(!library.entries[id].start.is_empty());
        library.remove(id);
        assert!(library.entries[id] == original);
        assert_eq!(library.visible().len(), 12);
    }
}
