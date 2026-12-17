use crate::{
    catalog,
    storage::{self, Entry},
};
use dioxus::prelude::*;
use serde_json::Value;
use std::rc::Rc;

fn native_title<'a>(media: &'a Value, heading: &str) -> Option<&'a str> {
    media["title"]["native"]
        .as_str()
        .map(str::trim)
        .filter(|title| !title.is_empty() && *title != heading.trim())
}

#[component]
pub fn DetailsLayer(mut viewing: Signal<Option<Rc<Entry>>>) -> Element {
    // Keep opening and closing the pane independent of the list render.
    rsx! {
        if let Some(entry) = viewing() {
            DetailsPane { entry, close: move |_| viewing.set(None) }
        }
    }
}

#[component]
fn DetailsPane(entry: Rc<Entry>, close: Callback<()>) -> Element {
    let mut closing = use_signal(|| false);
    let id = entry.id;
    let personal: Value = use_hook(move || {
        storage::editor_data(id)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    });
    let notes = personal["notes"].as_str().unwrap_or_default().trim();
    let score = personal["scoreRaw"]
        .as_f64()
        .filter(|n| *n > 0.)
        .map(|n| format!("{}/10", n / 10.))
        .unwrap_or_else(|| "—".into());
    let media: Value = serde_json::from_str(&entry.details).unwrap_or_default();
    let genres = media["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let season = media["season"].as_str().unwrap_or_default().to_lowercase();
    let hit = catalog::Hit::new(media.clone());
    let status = catalog::label(&entry.status);
    let total = entry
        .episodes
        .map(|n| n.to_string())
        .unwrap_or_else(|| "?".into());

    rsx! {
        dialog {
            id: "details", class: "details", class: if closing() { "leaving" },
            aria_labelledby: "details-title",
            onmounted: |_| { document::eval("document.getElementById('details')?.showModal()"); },
            oncancel: move |event| { event.prevent_default(); closing.set(true); },
            onclick: move |_| closing.set(true),
            div { class: "details-pane", style: crate::accent_style(&media),
                onclick: |event| event.stop_propagation(),
                onanimationend: move |_| {
                    if closing() {
                        document::eval("document.getElementById('details')?.close()");
                        close.call(());
                    }
                },
                div { class: "details-bar",
                    span { class: "eyebrow", "ANIME DETAILS" }
                    button { class: "window-close", aria_label: "Close anime details", onclick: move |_| closing.set(true), "×" }
                }
                div { class: "details-scroll", tabindex: "0",
                    div { class: "details-intro",
                        if let Some(src) = entry.cover_url.as_deref() {
                            img { src: "{src}", alt: "" }
                        }
                        div {
                            h2 { id: "details-title", "{entry.title}" }
                            if let Some(title) = native_title(&media, &entry.title) {
                                p { "{title}" }
                            }
                            if let Some(info) = &hit {
                                p { class: "details-meta", "{season} {info.meta}" }
                            }
                        }
                    }
                    div { class: "details-stats",
                        div { "My list" strong { "{status}" } }
                        div { "Episodes" strong { "{entry.progress} / {total}" } }
                        div { "My score" strong { "{score}" } }
                    }
                    div { class: "genres", for genre in genres { span { "{genre}" } } }
                    if let Some(info) = &hit {
                        dl {
                            if !info.score.is_empty() { dt { "Average score" } dd { class: "score", "{info.score}" } }
                            if !info.status.is_empty() { dt { "Release status" } dd { "{info.status}" } }
                            if !info.studio.is_empty() { dt { "Studio" } dd { "{info.studio}" } }
                        }
                        if !info.description.is_empty() {
                            h3 { "Synopsis" }
                            p { class: "details-text", "{info.description}" }
                        }
                    }
                    if !notes.is_empty() {
                        h3 { "My notes" }
                        p { class: "details-text", "{notes}" }
                    }
                }
            }
        }
    }
}

#[test]
fn subtitle_only_shows_a_distinct_native_title() {
    let mut media = serde_json::json!({"title":{"english":"The Sky","native":"空"}});
    assert_eq!(native_title(&media, "Sora"), Some("空"));
    assert_eq!(native_title(&media, "空"), None);
    media["title"]["native"] = Value::Null;
    assert_eq!(native_title(&media, "Sora"), None);
}
