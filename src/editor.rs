use crate::{
    TABS,
    storage::{self, AppResult, Edit, Entry},
    sync,
};
use dioxus::prelude::*;
use serde_json::{Map, Value, json};
use std::rc::Rc;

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
    ["year", "month", "day"]
        .into_iter()
        .map(|k| date[k].as_u64().map(|n| format!("{n:02}")))
        .collect::<Option<Vec<_>>>()
        .map(|v| v.join("-"))
        .unwrap_or_default()
}

fn date_input(s: &str) -> AppResult<Value> {
    if s.is_empty() {
        return Ok(json!({"year":null,"month":null,"day":null}));
    }
    let parts = s
        .split('-')
        .map(str::parse::<i32>)
        .collect::<Result<Vec<_>, _>>()?;
    let [year, month, day] = parts[..] else {
        return Err("Use a complete date".into());
    };
    Ok(json!({"year":year,"month":month,"day":day}))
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

    fn save(
        &self,
        entry: &Entry,
        user: i64,
        mut data: Value,
        previous: Option<&Edit>,
    ) -> AppResult<Option<Edit>> {
        let values = self.changes(&Self::new(entry, &data), entry.episodes)?;
        if values.is_empty() {
            return Ok(None);
        }
        let mut edit = Edit {
            user_id: user,
            id: entry.id,
            progress: self.progress.parse()?,
            patch: Some(serde_json::to_string(&values)?),
        };
        if let Some(old) = previous {
            edit.merge(old.values()?)?;
        }
        for (key, value) in values {
            if key != "status" && key != "progress" {
                data[key] = value;
            }
        }
        storage::save_editor(&edit, &self.status, &data.to_string())?;
        Ok(Some(edit))
    }
}

#[component]
pub fn EntryEditor(
    entry: Rc<Entry>,
    user: i64,
    previous: Option<Edit>,
    close: Callback<()>,
    saved: Callback<(Edit, String)>,
    removed: Callback<i32>,
) -> Element {
    let id = entry.id;
    let mut fields = use_resource(move || async move {
        sync::editor_data(user, id)
            .await
            .map_err(|_| "Could not load this entry. Check your connection or sync your list.")
    });
    let mut deleting = use_signal(|| false);
    let mut working = use_signal(|| false);
    let mut error = use_signal(String::new);
    rsx! {
        dialog { class:"entry-editor", id:"entry-editor", aria_labelledby:"editor-title",
            onmounted: move |_| {document::eval("document.getElementById('entry-editor')?.showModal()");},
            oncancel:move |event| {
                event.prevent_default();
                if !working() {close.call(());}
            },
            div {class:"editor-hero",
                if let Some(src)=entry.cover_url.as_deref() { img { class:"editor-cover",src:"{src}", alt:"" } }
                div { p {class:"eyebrow","EDIT LIST ENTRY"} h2 {id:"editor-title","{entry.title}"} }
                button {class:"editor-close", aria_label:"Close editor", disabled:working(),onclick:move |_|close.call(()),"×"}
            }
            if deleting() {
                div {class:"editor-body",
                    h3 {"Remove from your AniList?"}
                    p {"This deletes your list entry, including notes, progress and pending edits. This cannot be undone."}
                    if !error.read().is_empty(){p {role:"alert","{error}"}}
                    div {class:"editor-actions",
                        button {class:"subtle",disabled:working(), onclick:move |_|{deleting.set(false);error.set(String::new());},"Cancel"}
                        button {class:"danger",disabled:working(),onclick:move |_|async move {
                            working.set(true);
                            match sync::delete_entry(user,id).await {
                                Ok(())=>removed.call(id),
                                Err(_)=>error.set("Could not confirm deletion. Sync your list to check before trying again.".into())
                            }
                            working.set(false);
                        },"Delete entry"}
                    }
                }
            }
            div {hidden:deleting(),
                match &*fields.read() {
                    None=>rsx!{p {class:"editor-body","Loading entry…"}},
                    Some(Err(msg))=>rsx!{div {class:"editor-body",p {"{msg}"} button {class:"subtle",onclick:move |_|fields.restart(),"Retry"}}},
                    Some(Ok(data))=>rsx!{EditForm {entry, user, previous, data:data.clone(),saved,close,deleting}}
                }
            }
        }
    }
}

#[component]
fn EditForm(
    entry: Rc<Entry>,
    user: i64,
    previous: Option<Edit>,
    data: Value,
    saved: Callback<(Edit, String)>,
    close: Callback<()>,
    mut deleting: Signal<bool>,
) -> Element {
    let mut draft = use_signal(|| Draft::new(&entry, &data));
    let mut error = use_signal(String::new);
    let d = draft.read();
    let total = entry.episodes;
    let partial = |key: &str| data[key]["year"].is_number() && date_string(&data[key]).is_empty();
    let partial_start = partial("startedAt");
    let partial_finish = partial("completedAt");
    rsx! {
        form {class:"editor-body",onsubmit:move |event| {
            event.prevent_default();
            let current=draft();
            match current.save(&entry,user,data.clone(),previous.as_ref()) {
                Ok(Some(edit))=>saved.call((edit,current.status)),
                Ok(None)=>close.call(()),
                Err(e)=>error.set(e.to_string()),
            }
        },
            div {class:"editor-fields",
                label {"Status"
                    select {value:"{d.status}", onchange:move |e|draft.write().status=e.value(),
                        for (key,name) in TABS {option {value:key,selected:key==d.status,"{name}"}}
                    }
                }
                label {"Score / 10"
                    input {r#type:"number",min:"0",max:"10",step:"0.1",required:true,value:"{d.score}",oninput:move |e|draft.write().score=e.value()}
                }
                label {"Episode progress"
                    input {r#type:"number",min:"0",max:total.map(|n|n.to_string()),required:true,value:"{d.progress}",oninput:move |e|draft.write().progress=e.value()}
                }
                label {"Start date"
                    input {r#type:"date",value:"{d.start}",oninput:move |e|draft.write().start=e.value()}
                    if partial_start {small {"Partial date kept unless replaced"}}
                }
                label {"Finish date"
                    input {r#type:"date",value:"{d.finish}",oninput:move |e|draft.write().finish=e.value()}
                    if partial_finish {small {"Partial date kept unless replaced"}}
                }
                label {"Total rewatches"
                    input {r#type:"number",min:"0",max:"1000",required:true,value:"{d.repeat}",oninput:move |e|draft.write().repeat=e.value()}
                }
            }
            label {class:"editor-notes","Notes"
                textarea {rows:"5",placeholder:"Add a note…",value:"{d.notes}",oninput:move |e|draft.write().notes=e.value()}
            }
            if !error.read().is_empty(){p {role:"alert","{error}"}}
            div {class:"editor-actions",
                button {r#type:"button",class:"delete-entry",onclick:move |_|deleting.set(true),"Delete"}
                button {r#type:"button",class:"subtle",onclick:move |_|close.call(()),"Cancel"}
                button {r#type:"submit",class:"primary","Save"}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
