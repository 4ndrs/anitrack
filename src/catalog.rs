use crate::window;
use crate::{TABS, storage::Entry, sync};
use dioxus::desktop::{self, tao::event::Event};
use dioxus::prelude::*;
use serde_json::Value;
use std::{collections::HashMap, rc::Rc};
use tokio::sync::watch;

pub type Membership = HashMap<i64, String>;

pub fn membership(entries: &[Rc<Entry>]) -> Membership {
    entries
        .iter()
        .filter_map(|entry| {
            let media: Value = serde_json::from_str(&entry.details).ok()?;
            Some((media["id"].as_i64()?, entry.status.clone()))
        })
        .collect()
}

pub(super) fn label(status: &str) -> &str {
    TABS.iter()
        .find(|(key, _)| *key == status)
        .map(|(_, name)| *name)
        .unwrap_or("In your list")
}

fn synopsis(text: &str) -> String {
    // AniList includes some formatting in its plain descriptions. Render as text only.
    text.replace("<br>", "\n")
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<i>", "")
        .replace("</i>", "")
        .replace("<b>", "")
        .replace("</b>", "")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

#[derive(Clone, PartialEq)]
pub(super) struct Hit {
    id: i64,
    title: String,
    pub(super) alternate: String,
    pub(super) meta: String,
    cover: Option<String>,
    genres: String,
    pub(super) studio: String,
    pub(super) score: String,
    pub(super) description: String,
    pub(super) status: String,
    media: Value,
}

impl Hit {
    pub(super) fn new(media: Value) -> Option<Self> {
        let id = media["id"].as_i64()?;
        let title = media["title"]["romaji"]
            .as_str()
            .or_else(|| media["title"]["english"].as_str())?
            .to_owned();
        let alternate = ["english", "native"]
            .iter()
            .filter_map(|key| media["title"][key].as_str())
            .find(|s| *s != title)
            .unwrap_or_default()
            .to_owned();
        let year = media["seasonYear"]
            .as_i64()
            .or_else(|| media["startDate"]["year"].as_i64());
        let meta = [
            media["format"].as_str().map(|s| s.replace('_', " ")),
            year.map(|n| n.to_string()),
            media["episodes"].as_i64().map(|n| format!("{n} ep")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let genres = media["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let studio = media["studios"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let description = synopsis(media["description"].as_str().unwrap_or_default());
        let score = media["averageScore"]
            .as_i64()
            .map(|n| format!("{n}%"))
            .unwrap_or_default();
        let cover = media["coverImage"]["large"].as_str().map(str::to_owned);
        let status = match media["status"].as_str() {
            Some("RELEASING") => "Airing",
            Some("FINISHED") => "Finished",
            Some("NOT_YET_RELEASED") => "Upcoming",
            Some("CANCELLED") => "Cancelled",
            Some("HIATUS") => "On hiatus",
            _ => "",
        }
        .to_owned();
        Some(Self {
            id,
            title,
            alternate,
            meta,
            genres,
            studio,
            description,
            score,
            cover,
            status,
            media,
        })
    }

    fn listed<'a>(&'a self, local: &'a Membership) -> Option<&'a str> {
        local
            .get(&self.id)
            .map(String::as_str)
            .or_else(|| self.media["mediaListEntry"]["status"].as_str())
            .or_else(|| self.media["mediaListEntry"].is_object().then_some(""))
    }
}

#[derive(Clone)]
pub struct Snapshot {
    pub user: Option<i64>,
    pub can_add: bool,
    pub known: Rc<Membership>,
}

pub enum Action {
    Hide,
    Added(Entry),
    View(String, String),
}

pub struct SearchWindow {
    user: Option<i64>,
    window: desktop::WeakDesktopContext,
    updates: watch::Sender<Snapshot>,
}

impl SearchWindow {
    pub fn matches(&self, user: Option<i64>) -> bool {
        self.user == user
    }

    pub fn focus(&self) {
        if let Some(child) = self.window.upgrade() {
            window::present(&desktop::window(), &child);
        }
    }

    pub fn hide(&self) {
        if let Some(child) = self.window.upgrade() {
            child.set_visible(false);
        }
    }

    pub fn reopen(&self, snapshot: Snapshot) -> bool {
        if !self.matches(snapshot.user) || self.updates.send(snapshot).is_err() {
            return false;
        }
        self.focus();
        true
    }

    pub async fn create(snapshot: Snapshot, actions: UnboundedSender<Action>) -> Option<Self> {
        let user = snapshot.user;
        let (updates, receiver) = watch::channel(snapshot);
        let parent = desktop::window();
        let size = parent.inner_size().to_logical::<f64>(parent.scale_factor());
        let config = window::transient(
            &parent,
            "Find anime",
            desktop::LogicalSize::new(
                (size.width * 0.94).clamp(740., 940.) as u32,
                (size.height * 0.88).clamp(500., 754.) as u32,
            ),
            desktop::LogicalSize::new(740, 500),
        );
        let dom = VirtualDom::new(Catalog)
            .with_root_context(receiver)
            .with_root_context(actions);
        let child = parent.new_window(dom, config).try_resolve().await.ok()?;
        Some(Self {
            user,
            window: Rc::downgrade(&child),
            updates,
        })
    }
}

// A retained search can contain AniList membership from before a local deletion.
// Keep remote-only indicators for entries that were never in the cached list.
fn reconcile(hits: &mut [Hit], previous: &Membership, current: &Membership) {
    for hit in hits {
        if previous.contains_key(&hit.id) && !current.contains_key(&hit.id) {
            hit.media["mediaListEntry"] = Value::Null;
        }
    }
}

#[allow(non_snake_case)]
fn Catalog() -> Element {
    let updates = use_context::<watch::Receiver<Snapshot>>();
    let actions = use_context::<UnboundedSender<Action>>();
    let user = updates.borrow().user;
    let mut can_add = use_signal(|| updates.borrow().can_add);
    let mut local = use_signal(|| updates.borrow().known.clone());
    let mut input = use_signal(String::new);
    let mut term = use_signal(String::new);
    let mut page = use_signal(|| 1u32);
    let mut more = use_signal(|| false);
    let mut results = use_signal(Vec::<Hit>::new);
    let mut selected = use_signal(|| 0usize);
    let mut status = use_signal(|| "PLANNING".to_owned());
    let mut loading = use_signal(|| false);
    let mut adding = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut latest = use_signal(|| None::<i64>);
    let send = use_callback(move |action| {
        let _ = actions.unbounded_send(action);
    });
    let close = use_callback(move |_| {
        if !adding() {
            send.call(Action::Hide);
        }
    });
    desktop::use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: desktop::WindowEvent::CloseRequested,
            ..
        } = event
        {
            if adding() {
                // Dioxus hides the window after dispatching CloseRequested.
                spawn(async move {
                    desktop::window().set_visible(true);
                });
            } else {
                close.call(());
            }
        }
    });
    use_future(move || {
        let mut updates = updates.clone();
        async move {
            while updates.changed().await.is_ok() {
                let snapshot = updates.borrow_and_update();
                reconcile(&mut results.write(), &local.peek(), &snapshot.known);
                local.set(snapshot.known.clone());
                can_add.set(snapshot.can_add);
                latest.set(None);
                document::eval("document.getElementById('catalog-query')?.focus()");
            }
            // The main window dropped its sender on account change or exit.
            let child = desktop::window();
            child.set_close_behavior(desktop::WindowCloseBehaviour::WindowCloses);
            child.close();
        }
    });
    let search = use_callback(move |(text, number): (String, u32)| {
        let text = text.trim().to_owned();
        if text.is_empty() || loading() || adding() {
            return;
        }
        loading.set(true);
        error.set(String::new());
        term.set(text.clone());
        page.set(number);
        results.set(Vec::new());
        selected.set(0);
        more.set(false);
        status.set("PLANNING".into());
        let previous = local.peek().clone();
        spawn(async move {
            match sync::search_anime(user, &text, number).await {
                Ok((items, next)) => {
                    let mut hits: Vec<_> = items.into_iter().filter_map(Hit::new).collect();
                    // A search may finish after the hidden window has been reopened.
                    reconcile(&mut hits, &previous, &local.peek());
                    results.set(hits);
                    more.set(next);
                }
                Err(e) => error.set(format!("Search failed. {e}")),
            }
            loading.set(false);
        });
    });
    let add = use_callback(move |_: ()| {
        let Some(user) = user else {
            return;
        };
        let Some(hit) = results.peek().get(selected()).cloned() else {
            return;
        };
        if adding() || !can_add() || hit.listed(&local.peek()).is_some() {
            return;
        }
        adding.set(true);
        desktop::window().set_closable(false);
        error.set(String::new());
        spawn(async move {
            match sync::add_anime(user, hit.media, &status()).await {
                Ok(entry) => {
                    Rc::make_mut(&mut local.write()).insert(hit.id, entry.status.clone());
                    latest.set(Some(hit.id));
                    send.call(Action::Added(entry));
                }
                Err(e) => error.set(format!(
                    "Could not confirm the addition. Sync your list before retrying. {e}"
                )),
            }
            desktop::window().set_closable(true);
            adding.set(false);
        });
    });
    let hits = results.read();
    let listed = local.read();
    let locked = loading() || adding();
    rsx! {
        crate::AppStyle {}
        div {class:"catalog",aria_labelledby:"catalog-title",
            onmounted:move |_|{document::eval("document.getElementById('catalog-query')?.focus()");},
            onkeydown:move |event|{if event.key()==Key::Escape {event.prevent_default();close.call(());}},
            div {class:"catalog-top",onmousedown:window::drag,
                p {class:"eyebrow","ANILIST"}
                h2 {id:"catalog-title","Find anime"}
                button {class:"editor-close",onmousedown:|e|e.stop_propagation(),aria_label:"Close search", disabled:adding(),onclick:move |_|close.call(()),"×"}
                form {onmousedown:|e|e.stop_propagation(),onsubmit:move |e|{e.prevent_default();search.call((input(),1));},
                    input {id:"catalog-query",r#type:"search",aria_label:"Search AniList",placeholder:"Search all anime by title…",value:"{input}",disabled:adding(),oninput:move |e|input.set(e.value())}
                    button {class:"primary",r#type:"submit",disabled:locked || input.read().trim().is_empty(),"Search"}
                }
            }
            if !error.read().is_empty(){p {class:"catalog-error",role:"alert","{error}"}}
            if loading(){p {class:"catalog-empty",role:"status","Searching AniList…"}}
            else if let Some(hit)=hits.get(selected()){
                div {class:"catalog-layout",
                    div {class:"catalog-list",
                        div {class:"catalog-scroll",key:"{page}",
                            for (i,item) in hits.iter().enumerate(){
                                button {class:if i==selected(){"catalog-hit chosen"}else{"catalog-hit"},key:"{item.id}",
                                    disabled:adding(),aria_pressed:i==selected(),
                                    onclick:move |_|{selected.set(i);status.set("PLANNING".into());error.set(String::new());},
                                    if let Some(url)=item.cover.as_deref(){img {src:"{url}",alt:"",loading:"lazy"}}
                                    else {span {class:"catalog-placeholder"}}
                                    span {strong {"{item.title}"} small {"{item.meta}"}
                                        if let Some(s)=item.listed(&listed){span {class:"listed","✓ {label(s)}"}}
                                    }
                                }
                            }
                        }
                        div {class:"catalog-pages",
                            button {class:"subtle",disabled:locked || page()==1,onclick:move |_|search.call((term(),page()-1)),"Previous"}
                            span {"{page}"}
                            button {class:"subtle",disabled:locked || !more(),onclick:move |_|search.call((term(),page()+1)),"Next"}
                        }
                    }
                    section {class:"catalog-info",key:"{hit.id}",
                        div {class:"catalog-overview",
                            if let Some(url)=hit.cover.as_deref(){img {src:"{url}",alt:""}}
                            div {p {class:"eyebrow","{hit.status}"} h3 {"{hit.title}"}
                                if !hit.alternate.is_empty(){p {"{hit.alternate}"}}
                                p {"{hit.meta}"}
                                if !hit.score.is_empty(){strong {class:"listed","{hit.score} average score"}}
                            }
                        }
                        if let Some(s)=hit.listed(&listed){
                            div {class:"catalog-add",role:"status",
                                if latest()==Some(hit.id){strong {"Added to {label(s)}"}}
                                else {strong {"Already on your list · {label(s)}"}}
                                if listed.contains_key(&hit.id){
                                    button {class:"subtle",onclick:{let dest=(s.to_owned(),hit.title.clone());move |_|send.call(Action::View(dest.0.clone(),dest.1.clone()))},"View in list"}
                                }
                            }
                        } else if can_add() {
                            div {class:"catalog-add",
                                select {aria_label:"List status",value:"{status}",disabled:adding(),onchange:move |e|status.set(e.value()),
                                    for (key,name) in TABS {option {value:key,selected:key==status(),"{name}"}}
                                }
                                button {class:"primary",disabled:adding(),onclick:move |_|add.call(()),if adding(){"Adding…"}else{"Add to list"}}
                            }
                        } else {
                            p {class:"catalog-add","Connect and sync your AniList account to add anime."}
                        }
                        if !hit.genres.is_empty(){p {class:"catalog-genres","{hit.genres}"}}
                        if !hit.studio.is_empty(){p {"Studio · {hit.studio}"}}
                        p {class:"synopsis",if hit.description.is_empty(){"No synopsis available."}else{"{hit.description}"}}
                    }
                }
            } else if error.read().is_empty(){
                p {class:"catalog-empty",role:"status",
                    if term.read().is_empty(){"Search AniList to preview a series or movie before adding it."}
                    else {"No anime found for “{term}”. Try another title."}
                }
            }
            {window::resize_edges()}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reopening_search_clears_deleted_membership_but_keeps_remote_only_entries() {
        let mut hits = [1, 2, 3].map(|id| {
            Hit::new(json!({
                "id": id, "title": {"romaji":"Example"},
                "mediaListEntry": {"status":"CURRENT"}
            }))
            .unwrap()
        });
        let previous = Membership::from([(1, "CURRENT".into()), (2, "CURRENT".into())]);
        let current = Membership::from([(2, "COMPLETED".into())]);
        reconcile(&mut hits, &previous, &current);
        assert_eq!(hits[0].listed(&current), None);
        assert_eq!(hits[1].listed(&current), Some("COMPLETED"));
        assert_eq!(hits[2].listed(&current), Some("CURRENT"));
    }

    #[test]
    fn library_details_support_old_and_refreshed_media() {
        let mut media = json!({"id":93,"title":{"romaji":"Example","english":"Other title"},
            "seasonYear":2025,"episodes":12,"format":"TV","averageScore":82});
        let cached = Hit::new(media.clone()).unwrap();
        assert_eq!(cached.meta, "TV · 2025 · 12 ep");
        assert_eq!(cached.alternate, "Other title");
        assert!(cached.description.is_empty() && cached.studio.is_empty());
        media["studios"] = json!({"nodes":[{"name":"Studio A"},{"name":"Studio B"}]});
        media["description"] = json!("An <i>adventure</i>.");
        media["status"] = json!("FINISHED");
        let refreshed = Hit::new(media).unwrap();
        assert_eq!(refreshed.studio, "Studio A, Studio B");
        assert_eq!(refreshed.status, "Finished");
        assert_eq!(refreshed.description, "An adventure.");
    }

    #[test]
    fn preview_handles_incomplete_metadata_and_existing_entries() {
        let media = json!({"id":93,"title":{"english":"Example"},"startDate":{"year":2024},
            "description":"First line<br><i>Second</i>","mediaListEntry":{"id":12,"status":"COMPLETED"}});
        let hit = Hit::new(media).unwrap();
        assert_eq!(hit.title, "Example");
        assert_eq!(hit.meta, "2024");
        assert_eq!(hit.description, "First line\nSecond");
        assert_eq!(hit.listed(&Membership::new()), Some("COMPLETED"));
        let local = Membership::from([(93, "CURRENT".into())]);
        assert_eq!(hit.listed(&local), Some("CURRENT"));
        let unlisted =
            Hit::new(json!({"id":94,"title":{"romaji":"Example II"},"mediaListEntry":null}))
                .unwrap();
        assert_eq!(unlisted.listed(&local), None);
    }
}
