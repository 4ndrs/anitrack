use crate::storage::{AppResult, State};
use serde_json::{Map, Value, json};

// Empty dates may be null or a FuzzyDate with three explicit nulls.
// An absent key means the library has not cached this date yet.
pub fn empty(date: &Value) -> bool {
    date.is_null() || date == &json!({"year":null,"month":null,"day":null})
}

// Use the latest possible start or earliest possible finish for partial dates.
fn bound(date: &Value, fallback: i64) -> [i64; 3] {
    ["year", "month", "day"].map(|k| date[k].as_i64().unwrap_or(fallback))
}

// A partial date is only contradictory if its possible range cannot overlap.
pub fn validate_dates(fields: &Map<String, Value>, changes: &Map<String, Value>) -> AppResult<()> {
    if !changes.contains_key("startedAt") && !changes.contains_key("completedAt") {
        return Ok(());
    }
    let effective = |key: &str| changes.get(key).or_else(|| fields.get(key));
    if let (Some(start), Some(finish)) = (effective("startedAt"), effective("completedAt"))
        && !empty(start)
        && !empty(finish)
        && bound(start, 1) > bound(finish, i64::MAX)
    {
        return Err("Finish date must be on or after the start date".into());
    }
    Ok(())
}

pub fn transition(
    status: &str,
    old: i32,
    progress: i32,
    total: Option<i32>,
) -> Option<&'static str> {
    if progress <= old {
        return None;
    }
    match status {
        "PLANNING" | "CURRENT" | "REPEATING" if total == Some(progress) => Some("COMPLETED"),
        "PLANNING" => Some("CURRENT"),
        _ => None,
    }
}

pub fn advance(
    before: &State,
    progress: i32,
    total: Option<i32>,
    fields: &Map<String, Value>,
    changes: &mut Map<String, Value>,
    today: &Value,
) -> AppResult<()> {
    let Some(status) = transition(&before.status, before.progress, progress, total) else {
        return Ok(());
    };
    if changes.get("status").is_some_and(|manual| manual != status) {
        return Ok(());
    }
    changes.insert("status".into(), json!(status));
    if before.status == "REPEATING" {
        if !changes.contains_key("repeat") {
            let count = fields.get("repeat").and_then(Value::as_u64).ok_or(
                "Select Sync list to load the rewatch count before finishing this rewatch.",
            )?;
            changes.insert(
                "repeat".into(),
                json!(if count < 1000 { count + 1 } else { count }),
            );
        }
        return Ok(());
    }
    let planned = before.status == "PLANNING";
    let finishing = status == "COMPLETED";
    let start = "startedAt";
    let finish = "completedAt";
    let day = bound(today, 0);
    if planned
        && before.progress == 0
        && fields.get(start).is_some_and(empty)
        && changes
            .get(finish)
            .or_else(|| fields.get(finish))
            .is_some_and(|date| empty(date) || day <= bound(date, 1))
    {
        changes.entry(start).or_insert_with(|| today.clone());
    }
    if finishing
        && fields.get(finish).is_some_and(empty)
        && changes
            .get(start)
            .or_else(|| fields.get(start))
            .is_some_and(|date| empty(date) || day >= bound(date, i64::MAX))
    {
        changes.entry(finish).or_insert_with(|| today.clone());
    }
    Ok(())
}

pub fn date_input(s: &str) -> AppResult<Value> {
    if s.is_empty() {
        return Ok(json!({"year":null,"month":null,"day":null}));
    }
    // Slint text fields don't perform the calendar validation of a native date picker.
    use chrono::{Datelike, NaiveDate};
    let date = s
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| d.year() > 0 && d.to_string() == s && s.len() == 10)
        .ok_or("Use a valid date in YYYY-MM-DD format")?;
    let (year, month, day) = (date.year(), date.month(), date.day());
    Ok(json!({"year":year,"month":month,"day":day}))
}

#[test]
fn typed_dates_require_a_real_calendar_day() {
    for bad in [
        "0000-01-01",
        "2025-02-29",
        "2024-2-29",
        "2024-04-31",
        "2024-05",
    ] {
        assert!(date_input(bad).is_err());
    }
    assert_eq!(date_input("2024-02-29").unwrap()["day"], 29);
}
