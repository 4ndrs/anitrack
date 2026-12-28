use crate::{AppWindow, Calendar, CalendarDate};
use chrono::{Datelike, Local, Months, NaiveDate};
use slint::ComponentHandle;

pub fn connect(ui: &AppWindow) {
    ui.global::<Calendar>().on_navigate(|value, months, days| {
        navigate(&value, months, days, Local::now().date_naive())
    });
}

// A blank field previews today without changing the draft. Chrono clamps
// month jumps to the last valid day, including leap years.
fn navigate(value: &str, months: i32, days: i32, today: NaiveDate) -> CalendarDate {
    let current = value
        .parse::<NaiveDate>()
        .ok()
        .filter(|date| (1..=9999).contains(&date.year()))
        .unwrap_or(today);
    let shift = Months::new(months.unsigned_abs());
    let date = if months < 0 {
        current.checked_sub_months(shift)
    } else {
        current.checked_add_months(shift)
    }
    .and_then(|date| date.checked_add_signed(chrono::TimeDelta::days(days.into())))
    .filter(|date| (1..=9999).contains(&date.year()))
    .unwrap_or(current);
    let first = date.with_day(1).unwrap();
    let next = first + Months::new(1);
    CalendarDate {
        iso: date.to_string().into(),
        month: date.format("%B").to_string().into(),
        year: date.year(),
        day: date.day() as i32,
        offset: first.weekday().num_days_from_monday() as i32,
        count: (next - first).num_days() as i32,
        today: if (first..next).contains(&today) {
            today.day() as i32
        } else {
            0
        },
    }
}

#[test]
fn navigation_preserves_valid_days_and_iso_bounds() {
    let today = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap();
    let february = navigate("2024-01-31", 1, 0, today);
    assert_eq!(february.iso, "2024-02-29");
    assert_eq!(
        (february.offset, february.count, february.today),
        (3, 29, 1)
    );
    assert_eq!(navigate(&february.iso, 12, 0, today).iso, "2025-02-28");
    assert_eq!(navigate("", 0, -1, today).iso, "2024-01-31");
    assert_eq!(navigate("0001-01-01", -1, 0, today).iso, "0001-01-01");
    assert_eq!(navigate("9999-12-31", 0, 1, today).iso, "9999-12-31");
}
