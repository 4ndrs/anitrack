use crate::{
    App, TABS, dialog,
    progress::{self, date_input},
    storage::{AppResult, Entry},
    tab_index,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

// Check the whole proposed edit, including paste. Empty fields and a trailing
// decimal separator must remain editable. Draft::changes checks the final range.
pub fn valid_number(text: &str, decimal: bool) -> bool {
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    match text.split_once(['.', ',']) {
        Some((whole, tenths)) => decimal && digits(whole) && tenths.len() <= 1 && digits(tenths),
        None => digits(text),
    }
}

#[derive(Clone, PartialEq)]
struct Draft {
    status: String,
    progress: String,
    score: String,
    repeat: String,
    start: String,
    finish: String,
    notes: String,
}

fn date_string(date: &Value) -> String {
    match ["year", "month", "day"].map(|key| date[key].as_u64()) {
        [Some(year), Some(month), Some(day)] => format!("{year:04}-{month:02}-{day:02}"),
        _ => String::new(),
    }
}

impl Draft {
    fn new(entry: &Entry, data: &Value) -> Self {
        Self {
            status: entry.status.clone(),
            progress: entry.progress.to_string(),
            score: (data["scoreRaw"].as_f64().unwrap_or_default() / 10.).to_string(),
            repeat: data["repeat"].as_i64().unwrap_or_default().to_string(),
            start: date_string(&data["startedAt"]),
            finish: date_string(&data["completedAt"]),
            notes: data["notes"].as_str().unwrap_or_default().into(),
        }
    }

    fn changes(&self, before: &Self, total: Option<i32>) -> AppResult<Map<String, Value>> {
        let mut values = Map::new();
        if self.status != before.status {
            values.insert("status".into(), json!(self.status));
        }
        if self.notes != before.notes {
            values.insert("notes".into(), json!(self.notes));
        }
        if self.progress != before.progress {
            let n = self
                .progress
                .parse::<i32>()
                .map_err(|_| "Enter a whole episode number")?;
            if n < 0 || total.is_some_and(|t| n > t) {
                return Err("Episode progress is out of range".into());
            }
            values.insert("progress".into(), json!(n));
        }
        if self.repeat != before.repeat {
            let n = self
                .repeat
                .parse::<i32>()
                .map_err(|_| "Enter a whole rewatch count")?;
            if !(0..=1000).contains(&n) {
                return Err("Rewatches must be between 0 and 1000".into());
            }
            values.insert("repeat".into(), json!(n));
        }
        if self.score != before.score {
            let score = self
                .score
                .parse::<f64>()
                .map_err(|_| "Enter a score from 0 to 10")?
                * 10.;
            if !(0.0..=100.).contains(&score) || score.fract() != 0.0 {
                return Err("Use a score from 0 to 10 with at most one decimal".into());
            }
            values.insert("scoreRaw".into(), json!(score as i32));
        }
        if self.start != before.start {
            values.insert("startedAt".into(), date_input(&self.start)?);
        }
        if self.finish != before.finish {
            values.insert("completedAt".into(), date_input(&self.finish)?);
        }
        if (self.start != before.start || self.finish != before.finish)
            && !self.finish.is_empty()
            && self.finish < self.start
        {
            return Err("Finish date must be on or after the start date".into());
        }
        Ok(values)
    }

    // Changing a field and returning it to its original value is still an
    // explicit choice when progress would otherwise change that field.
    fn save_fields(
        &self,
        before: &Self,
        total: Option<i32>,
        touched: &HashSet<&str>,
        data: &Value,
    ) -> AppResult<Map<String, Value>> {
        let mut values = self.changes(before, total)?;
        let Some(n) = values.get("progress").and_then(Value::as_i64) else {
            return Ok(values);
        };
        let old = before.progress.parse()?;
        let Some(target) = progress::transition(&before.status, old, n as i32, total) else {
            return Ok(values);
        };
        if touched.contains("status") {
            values.insert("status".into(), json!(self.status));
        }
        if values.get("status").is_some_and(|manual| manual != target) {
            return Ok(values);
        }
        if before.status == "REPEATING" {
            if touched.contains("repeat") {
                values.insert("repeat".into(), json!(self.repeat.parse::<i32>()?));
            }
        } else {
            for (key, automatic) in [
                ("startedAt", old == 0 && before.status == "PLANNING"),
                ("completedAt", target == "COMPLETED"),
            ] {
                if automatic && touched.contains(key) && data.get(key).is_some_and(progress::empty)
                {
                    values.entry(key).or_insert(date_input("")?);
                }
            }
        }
        Ok(values)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Intent {
    Close,
    Quit,
    Delete,
}

pub fn confirmation(intent: Intent, title: &str, dirty: bool) -> Option<dialog::Confirmation> {
    use dialog::Confirmation;
    match intent {
        Intent::Delete => Some(Confirmation {
            title: format!("Remove {title} from your AniList?"),
            message: format!(
                "This permanently deletes your list entry, including notes, progress and pending edits.{}",
                if dirty {
                    " Unsaved changes will also be lost."
                } else {
                    ""
                }
            ),
            accept: "Remove entry",
            cancel: "Cancel",
            destructive: true,
        }),
        Intent::Close | Intent::Quit if dirty => Some(Confirmation {
            title: if intent == Intent::Quit {
                "Discard changes and quit?"
            } else {
                "Discard unsaved changes?"
            }
            .into(),
            message: format!("Your changes to {title} haven’t been saved."),
            accept: if intent == Intent::Quit {
                "Discard and quit"
            } else {
                "Discard changes"
            },
            cancel: "Keep editing",
            destructive: true,
        }),
        _ => None,
    }
}

pub struct Editor {
    original: Draft,
    data: Value,
    touched: HashSet<&'static str>,
}

impl Editor {
    pub fn open(app: &App, entry: &Entry, data: Value) -> Self {
        let d = Draft::new(entry, &data);
        app.set_draft_status(tab_index(&d.status));
        app.set_draft_score(d.score.as_str().into());
        app.set_draft_progress(d.progress.as_str().into());
        app.set_draft_repeat(d.repeat.as_str().into());
        app.set_draft_notes(d.notes.as_str().into());
        app.set_draft_start(d.start.as_str().into());
        app.set_draft_finish(d.finish.as_str().into());
        app.set_partial_start(d.start.is_empty() && !progress::empty(&data["startedAt"]));
        app.set_partial_finish(d.finish.is_empty() && !progress::empty(&data["completedAt"]));
        Self {
            original: d,
            data,
            touched: HashSet::new(),
        }
    }

    pub fn touch(&mut self, field: &str) {
        if let Some(key) = ["status", "repeat", "startedAt", "completedAt"]
            .into_iter()
            .find(|&key| field == key)
        {
            self.touched.insert(key);
        }
    }

    fn draft(&self, app: &App) -> Draft {
        Draft {
            status: TABS[app.get_draft_status() as usize].0.into(),
            progress: app.get_draft_progress().to_string(),
            score: app.get_draft_score().to_string(),
            repeat: app.get_draft_repeat().to_string(),
            start: app.get_draft_start().to_string(),
            finish: app.get_draft_finish().to_string(),
            notes: app.get_draft_notes().to_string(),
        }
    }

    pub fn dirty(&self, app: &App) -> bool {
        self.draft(app) != self.original
    }

    pub fn changes(&self, app: &App, total: Option<i32>) -> AppResult<Map<String, Value>> {
        self.draft(app)
            .save_fields(&self.original, total, &self.touched, &self.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_edits_accept_only_digits_and_optional_tenths() {
        for text in ["", "0", "0123", "1000"] {
            assert!(valid_number(text, false) && valid_number(text, true));
        }
        for text in [".", ",", "9.", "9.5", "9,5", "10.0"] {
            assert!(valid_number(text, true) && !valid_number(text, false));
        }
        for text in ["1e1", "-1", "+3", "5 ", "NaN", "8.00", "1.2,3", "1\n2"] {
            assert!(!valid_number(text, false) && !valid_number(text, true));
        }
    }

    fn draft() -> Draft {
        Draft {
            status: "CURRENT".into(),
            progress: "2".into(),
            score: "9".into(),
            repeat: "1".into(),
            start: String::new(),
            finish: String::new(),
            notes: "First watch".into(),
        }
    }

    #[test]
    fn closing_checks_even_invalid_drafts_and_allows_reverting() {
        let before = draft();
        let mut current = before.clone();
        current.progress.clear();
        assert!(current.changes(&before, None).is_err());
        for intent in [Intent::Close, Intent::Quit] {
            let prompt = confirmation(intent, "Example", current != before).unwrap();
            assert!(prompt.destructive);
            assert_eq!(prompt.cancel, "Keep editing");
        }
        current.progress = before.progress.clone();
        assert!(confirmation(Intent::Close, "Example", current != before).is_none());
        assert!(confirmation(Intent::Quit, "Example", current != before).is_none());
    }

    #[test]
    fn deletion_always_requires_confirmation_and_warns_about_drafts() {
        for dirty in [true, false] {
            let prompt = confirmation(Intent::Delete, "Example", dirty).unwrap();
            assert!(prompt.title.contains("Example"));
            assert!(prompt.destructive);
            assert_eq!(prompt.message.contains("Unsaved"), dirty);
            assert_eq!(prompt.cancel, "Cancel");
        }
    }

    #[test]
    fn only_edited_fields_are_sent_and_notes_can_be_cleared() {
        let before = draft();
        let mut d = before.clone();
        assert!(d.changes(&before, None).unwrap().is_empty());
        d.notes.push_str("\nSecond watch");
        assert_eq!(
            Value::Object(d.changes(&before, None).unwrap()),
            json!({"notes":"First watch\nSecond watch"})
        );
        d.notes.clear();
        assert_eq!(
            Value::Object(d.changes(&before, None).unwrap()),
            json!({"notes":""})
        );
    }

    #[test]
    fn unrelated_edits_preserve_partial_and_missing_dates() {
        let mut before = draft();
        before.start = date_string(&json!({"year":2025,"month":2,"day":null}));
        before.finish = date_string(&Value::Null);
        assert!(before.start.is_empty() && before.finish.is_empty());

        let mut edited = before.clone();
        edited.notes.clear();
        assert_eq!(
            Value::Object(edited.changes(&before, None).unwrap()),
            json!({"notes":""})
        );

        before.finish = "2025-02-01".into();
        edited.notes = before.notes.clone();
        assert_eq!(
            Value::Object(edited.changes(&before, None).unwrap()),
            json!({"completedAt":{"year":null,"month":null,"day":null}})
        );
    }

    #[test]
    fn explicit_choices_survive_restoring_original_values_while_advancing() {
        let before = draft();
        let mut d = before.clone();
        d.progress = "12".into();
        let touched = ["status", "completedAt", "repeat"].into_iter().collect();
        let values = d
            .save_fields(&before, Some(12), &touched, &Value::Null)
            .unwrap();
        assert_eq!(
            Value::Object(values),
            json!({"progress":12,"status":"CURRENT"})
        );
        let restored = ["completedAt", "repeat"].into_iter().collect();
        let data = json!({"completedAt":null});
        let finish = d.save_fields(&before, Some(12), &restored, &data).unwrap();
        assert_eq!(
            Value::Object(finish),
            json!({"progress":12,"completedAt":{"year":null,"month":null,"day":null}})
        );
        let mut rewatch = before.clone();
        rewatch.status = "REPEATING".into();
        let mut final_episode = rewatch.clone();
        final_episode.progress = "12".into();
        let count = final_episode
            .save_fields(&rewatch, Some(12), &restored, &data)
            .unwrap();
        assert_eq!(Value::Object(count), json!({"progress":12,"repeat":1}));
        d.progress = "3".into();
        let mid = d
            .save_fields(&before, Some(12), &touched, &Value::Null)
            .unwrap();
        assert_eq!(Value::Object(mid), json!({"progress":3}));
        d.progress = "2".into();
        assert!(
            d.save_fields(&before, Some(12), &touched, &Value::Null)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn score_dates_and_bounds() {
        let before = draft();
        let mut d = before.clone();
        d.score = "8.5".into();
        d.finish = "2026-12-15".into();
        let values = d.changes(&before, Some(12)).unwrap();
        assert_eq!(values["scoreRaw"], 85);
        assert_eq!(
            values["completedAt"],
            json!({"year":2026,"month":12,"day":15})
        );
        assert_eq!(date_string(&values["completedAt"]), d.finish);
        assert_eq!(
            date_string(&date_input("0999-12-31").unwrap()),
            "0999-12-31"
        );
        assert_eq!(
            date_input("").unwrap(),
            json!({"year":null,"month":null,"day":null})
        );
        d.start = "2026-12-16".into();
        assert!(d.changes(&before, None).is_err());
        d.start.clear();
        d.progress = "13".into();
        assert!(d.changes(&before, Some(12)).is_err());
        assert!(d.changes(&before, None).is_ok());
    }
}
