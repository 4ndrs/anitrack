use crate::progress::{self, date_input};
use crate::{
    TABS,
    storage::{self, AppResult, Edit, Entry},
    sync,
};
use crate::{dialog, window};
use dioxus::desktop::{self, tao::event::Event};
use dioxus::prelude::*;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use tokio::sync::mpsc;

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

#[derive(Clone, PartialEq)]
pub struct Session {
    pub entry: Rc<Entry>,
    pub user: i64,
    pub cover: Option<std::sync::Arc<String>>,
}

pub enum Outcome {
    Saved(Edit, String),
    Removed(i32),
    Closed,
    Quit,
}

pub enum Command {
    Open(Session),
    Focus,
    Quit,
}

pub struct Editor {
    window: desktop::WeakDesktopContext,
    commands: mpsc::UnboundedSender<Command>,
}

impl Editor {
    pub fn is_closed(&self) -> bool {
        self.commands.is_closed() || self.window.upgrade().is_none()
    }

    pub fn send(&self, command: Command) -> bool {
        let Some(child) = self.window.upgrade() else {
            return false;
        };
        // A hidden webview can pause while flushing its last render. Wake it
        // from the main window before waiting for its command loop.
        if matches!(command, Command::Open(_)) || !child.is_visible() {
            window::present(&desktop::window(), &child);
        }
        self.commands.send(command).is_ok()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if let Some(child) = self.window.upgrade() {
            child.set_close_behavior(desktop::WindowCloseBehaviour::WindowCloses);
            child.close();
        }
    }
}

type Inbox = Rc<RefCell<Option<mpsc::UnboundedReceiver<Command>>>>;

pub async fn create(outcomes: UnboundedSender<Outcome>) -> Option<Editor> {
    let parent = desktop::window();
    let bounds = parent.inner_size().to_logical::<f64>(parent.scale_factor());
    let size = desktop::LogicalSize::new(
        (bounds.width * 0.94).clamp(480., 760.) as u32,
        (bounds.height * 0.92).clamp(440., 650.) as u32,
    );
    let config = window::transient(
        &parent,
        "Edit list entry",
        size,
        desktop::LogicalSize::new(480, 440),
    );
    let (tx, rx) = mpsc::unbounded_channel::<Command>();
    let dom = VirtualDom::new(EditorWindow)
        .with_root_context(Rc::new(RefCell::new(Some(rx))))
        .with_root_context(outcomes);
    let child = parent.new_window(dom, config).try_resolve().await.ok()?;
    Some(Editor {
        window: Rc::downgrade(&child),
        commands: tx,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Intent {
    Close,
    Quit,
    Delete,
}

fn confirmation(intent: Intent, title: &str, dirty: bool) -> Option<dialog::Confirmation> {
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

#[allow(non_snake_case)]
fn EditorWindow() -> Element {
    let inbox = use_context::<Inbox>();
    let outcomes = use_context::<UnboundedSender<Outcome>>();
    let mut session = use_signal(|| None::<Session>);
    let mut dirty = use_signal(|| false);
    let mut working = use_signal(|| false);
    let mut error = use_signal(String::new);
    let dialog = dialog::use_dialog();
    desktop::use_asset_handler("covers", move |request, responder| {
        let data = session
            .peek()
            .as_ref()
            .filter(|s| s.entry.cover_url.as_deref() == Some(request.uri().path()))
            .and_then(|s| s.cover.clone());
        tokio::task::spawn_blocking(move || {
            responder.respond(crate::covers::response(data.as_deref()))
        });
    });
    let finish = use_callback(move |outcome| {
        if session.write().take().is_some() {
            let outcomes = outcomes.clone();
            spawn(async move {
                // A hidden WebView may suspend rendering and retain the previous title.
                // Give the idle view a paint opportunity before releasing the editor.
                let window = desktop::window();
                if window.is_visible() && !matches!(outcome, Outcome::Quit) {
                    let paint = document::eval(
                        r#"
                        const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
                        for (let i = 0; i < 6; i++) {
                            await frame();
                            if (document.querySelector('.editor-idle')) {
                                await frame();
                                break;
                            }
                        }
                        "#,
                    );
                    // Minimized windows may stop receiving animation frames.
                    let _ =
                        tokio::time::timeout(std::time::Duration::from_millis(120), paint).await;
                }
                window.set_visible(false);
                let _ = outcomes.unbounded_send(outcome);
            });
        }
    });
    let request = use_callback(move |intent| {
        if dialog.active() {
            dialog.focus();
            return;
        }
        if working() {
            return;
        }
        let Some(current) = session.peek().clone() else {
            return;
        };
        let prompt = confirmation(intent, &current.entry.title, dirty());
        spawn(async move {
            if let Some(prompt) = prompt {
                if !dialog.confirm(prompt).await {
                    return;
                }
            }
            match intent {
                Intent::Close => finish.call(Outcome::Closed),
                Intent::Quit => finish.call(Outcome::Quit),
                Intent::Delete => {
                    working.set(true);
                    error.set(String::new());
                    let id = current.entry.id;
                    match sync::delete_entry(current.user,id).await {
                        Ok(()) => finish.call(Outcome::Removed(id)),
                        Err(_) => error.set("Could not confirm deletion. Sync your list to check before trying again.".into()),
                    }
                    working.set(false);
                }
            }
        });
    });
    desktop::use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: desktop::WindowEvent::CloseRequested,
            ..
        } = event
        {
            // Dioxus hides after this event. Restore the editor before prompting.
            spawn(async move {
                if session.peek().is_some() {
                    desktop::window().set_visible(true);
                    if dialog.active() {
                        dialog.cancel();
                    } else {
                        request.call(Intent::Close);
                    }
                }
            });
        }
    });
    use_future(move || {
        let mut rx = inbox.borrow_mut().take().unwrap();
        async move {
            while let Some(command) = rx.recv().await {
                match command {
                    Command::Open(next) => {
                        dirty.set(false);
                        error.set(String::new());
                        session.set(Some(next));
                    }
                    Command::Focus if dialog.active() => dialog.focus(),
                    Command::Focus => desktop::window().set_focus(),
                    Command::Quit => request.call(Intent::Quit),
                }
            }
        }
    });
    use_effect(move || {
        if !dialog.active() && !working() && session.read().is_some() {
            document::eval("document.querySelector('.entry-editor')?.focus({preventScroll:true})");
        }
    });
    rsx! {
        if let Some(current) = session() {
            div {class:"entry-editor","inert":working().then_some(""),tabindex:"-1",
                onkeydown:move |event| if event.key()==Key::Escape {event.prevent_default();request.call(Intent::Close)},
                div {class:"editor-hero",onmousedown:window::drag,
                    if let Some(src)=current.entry.cover_url.as_deref() { img { class:"editor-cover",src:"{src}", alt:"",draggable:false } }
                    div { p {class:"eyebrow","EDIT LIST ENTRY"} h2 {id:"editor-title","{current.entry.title}"} }
                    button {class:"editor-close", aria_label:"Close editor", onmousedown:|e|e.stop_propagation(),onclick:move |_|request.call(Intent::Close),"×"}
                }
                if !error.read().is_empty(){p {class:"editor-error",role:"alert","{error}"}}
                Fields { current, dirty, request, finish }
                {window::resize_edges()}
            }
            dialog::ConfirmationModal { host: dialog }
            if working() {
                div {class:"editor-shade",p {role:"status","Removing entry…"}}
            }
        } else {
            div {class:"entry-editor editor-idle", aria_hidden:"true",
                div {class:"editor-hero",
                    div {class:"editor-cover editor-placeholder"}
                    div {class:"editor-placeholder placeholder-title"}
                }
                {loading_fields()}
            }
        }
    }
}

fn loading_fields() -> Element {
    rsx! {
        div {class:"editor-body editor-loading", role:"status", aria_label:"Loading entry",
            div {class:"editor-fields",
                for _ in 0..6 {
                    div {class:"editor-placeholder placeholder-field"}
                }
            }
            div {class:"editor-notes editor-placeholder"}
            div {class:"editor-actions",
                div {class:"editor-placeholder placeholder-button"}
                div {class:"editor-placeholder placeholder-button"}
            }
        }
    }
}

#[component]
fn Fields(
    current: Session,
    dirty: Signal<bool>,
    request: Callback<Intent>,
    finish: Callback<Outcome>,
) -> Element {
    let Session { entry, user, .. } = current;
    let id = entry.id;
    let mut fields = use_resource(move || async move {
        sync::editor_data(user, id)
            .await
            .map_err(|_| "Could not load this entry. Check your connection or sync your list.")
    });
    rsx! {
        match &*fields.read() {
            None=>loading_fields(),
            Some(Err(msg))=>rsx!{div {class:"editor-body",p {"{msg}"} button {class:"subtle",onclick:move |_|fields.restart(),"Retry"}}},
            Some(Ok(data))=>rsx!{EditForm {entry, user, data:data.clone(),finish,request,dirty}}
        }
    }
}

#[component]
fn EditForm(
    entry: Rc<Entry>,
    user: i64,
    data: Value,
    finish: Callback<Outcome>,
    request: Callback<Intent>,
    mut dirty: Signal<bool>,
) -> Element {
    let original = use_signal(|| Draft::new(&entry, &data));
    let mut draft = use_signal(|| original());
    let mut touched = use_signal(HashSet::<&'static str>::new);
    // An OS close request can arrive before the next render.
    let mut change = move |field: fn(&mut Draft) -> &mut String, value: String| {
        let mut current = draft.write();
        *field(&mut current) = value;
        dirty.set(*current != *original.peek());
    };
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
            match current.save_fields(&original.peek(),total,&touched.peek(),&data).and_then(|changes| {
                if changes.is_empty() {return Ok(Outcome::Closed)}
                let (edit,status) = storage::save_changes(user,&entry,changes)?;
                Ok(Outcome::Saved(edit,status))
            }) {
                Ok(outcome)=>finish.call(outcome),
                Err(e)=>error.set(e.to_string()),
            }
        },
            div {class:"editor-fields",
                label {"Status"
                    select {value:"{d.status}", onchange:move |e|{touched.write().insert("status");change(|d| &mut d.status,e.value())},
                        for (key,name) in TABS {option {value:key,selected:key==d.status,"{name}"}}
                    }
                }
                label {"Score / 10"
                    input {r#type:"number",min:"0",max:"10",step:"0.1",required:true,value:"{d.score}",oninput:move |e|change(|d| &mut d.score,e.value())}
                }
                label {"Episode progress"
                    input {r#type:"number",min:"0",max:total.map(|n|n.to_string()),required:true,value:"{d.progress}",oninput:move |e|change(|d| &mut d.progress,e.value())}
                }
                label {"Start date"
                    input {
                        r#type:"date",value:"{d.start}",
                        "data-empty":d.start.is_empty().to_string(),
                        oninput:move |e|{touched.write().insert("startedAt");change(|d| &mut d.start,e.value())}
                    }
                    if partial_start {small {"Partial date kept unless replaced"}}
                }
                label {"Finish date"
                    input {
                        r#type:"date",value:"{d.finish}",
                        "data-empty":d.finish.is_empty().to_string(),
                        oninput:move |e|{touched.write().insert("completedAt");change(|d| &mut d.finish,e.value())}
                    }
                    if partial_finish {small {"Partial date kept unless replaced"}}
                }
                label {"Total rewatches"
                    input {r#type:"number",min:"0",max:"1000",required:true,value:"{d.repeat}",oninput:move |e|{touched.write().insert("repeat");change(|d| &mut d.repeat,e.value())}}
                }
            }
            label {class:"editor-notes","Notes"
                textarea {rows:"5",placeholder:"Add a note…",value:"{d.notes}",oninput:move |e|change(|d| &mut d.notes,e.value())}
            }
            if !error.read().is_empty(){p {role:"alert","{error}"}}
            div {class:"editor-actions",
                button {r#type:"button",class:"delete-entry",onclick:move |_|request.call(Intent::Delete),"Delete"}
                button {r#type:"button",class:"subtle",onclick:move |_|request.call(Intent::Close),"Cancel"}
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
