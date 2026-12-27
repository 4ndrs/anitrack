use crate::{Library, Panel, TABS, model::Draft};
use dioxus::prelude::*;

#[component]
pub fn Overlay(
    open: Panel,
    mut library: Signal<Library>,
    mut panel: Signal<Option<Panel>>,
) -> Element {
    let close = move |_| panel.set(None);
    rsx! {
        div { class: "details", role: "dialog", aria_modal: "true",
            button { class: "dismiss", aria_label: "Dismiss", onclick: close }
            match open {
                Panel::Account => rsx! {
                    div { class: "details-pane account-pane",
                        div { class: "details-bar",
                            span { class: "eyebrow", "ACCOUNT" }
                            button { class: "window-close", aria_label: "Close account", onclick: close, "×" }
                        }
                        div { class: "details-scroll",
                            section { class: "account",
                                p { class: "eyebrow", "OFFLINE DEMO" }
                                h2 { "Sample library" }
                                p { "This Blitz preview uses fictional anime. Changes last until the window closes. Sign-in and syncing are unavailable." }
                                button { class: "subtle", onclick: move |_| {
                                    library.set(Library::demo());
                                    panel.set(None);
                                }, "Reset sample library" }
                            }
                        }
                        footer { class: "account-version", "AniTrack · Dioxus Native / Blitz" }
                    }
                },
                Panel::Details(id) => {
                    let entry = &library.read().entries[id];
                    rsx! {
                        div { class: "details-pane",
                            div { class: "details-bar",
                                span { class: "eyebrow", "ANIME DETAILS" }
                                button { class: "window-close", aria_label: "Close details", onclick: close, "×" }
                            }
                            div { class: "details-scroll",
                                div { class: "details-intro",
                                    img { src: "{entry.cover}", alt: "" }
                                    div {
                                        h2 { "{entry.title}" }
                                        p { class: "details-meta", "{entry.status_label()}" }
                                    }
                                }
                                div { class: "details-stats",
                                    div { "Episodes" strong { "{entry.progress} / {entry.total}" } }
                                    div { "Score" strong { "{entry.score} / 10" } }
                                    div { "Rewatches" strong { "{entry.repeat}" } }
                                }
                                button { class: "primary", onclick: move |_| panel.set(Some(Panel::Editor(id))), "Edit list entry" }
                                dl {
                                    dt { "Start date" } dd { "{entry.start}" }
                                    dt { "Finish date" } dd { "{entry.finish}" }
                                }
                                if !entry.notes.is_empty() { h3 { "Notes" } p { class: "details-text", "{entry.notes}" } }
                            }
                        }
                    }
                },
                Panel::Catalog => rsx! { Catalog { library, panel } },
                Panel::Editor(id) => rsx! { Editor { id, library, panel } },
            }
        }
    }
}

#[component]
fn Catalog(mut library: Signal<Library>, mut panel: Signal<Option<Panel>>) -> Element {
    let mut query = use_signal(String::new);
    let mut selected = use_signal(|| None);
    let state = library.read();
    let search = query.read().to_lowercase();
    let mut results: Vec<_> = state
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.title.to_lowercase().contains(&search))
        .collect();
    results.sort_by_key(|(_, entry)| entry.status != "UNLISTED");
    let chosen = selected().or_else(|| results.first().map(|(i, _)| *i));
    rsx! {
        div { class: "catalog",
            div { class: "catalog-top",
                p { class: "eyebrow", "OFFLINE CATALOG" }
                h2 { "Find anime" }
                button { class: "editor-close", aria_label: "Close catalog", onclick: move |_| panel.set(None), "×" }
                div { class: "search-box",
                    if query.read().is_empty() { span { class: "search-prompt", aria_hidden: "true", "Search the sample catalog…" } }
                    input { r#type: "text", aria_label: "Search the sample catalog", value: "{query}",
                        oninput: move |e| { query.set(e.value()); selected.set(None); }
                    }
                }
            }
            if let Some(id) = chosen {
                div { class: "catalog-layout",
                    div { class: "catalog-list",
                        div { class: "catalog-scroll",
                            for (i, entry) in results {
                                button { key: "{i}", class: if i == id { "catalog-hit chosen" } else { "catalog-hit" },
                                    onclick: move |_| selected.set(Some(i)),
                                    img { src: "{entry.cover}", alt: "" }
                                    div { strong { "{entry.title}" } small { "{entry.status_label()}" } }
                                }
                            }
                        }
                    }
                    div { class: "catalog-info",
                        div { class: "catalog-overview",
                            img { src: "{state.entries[id].cover}", alt: "" }
                            div {
                                h3 { "{state.entries[id].title}" }
                                p { "{state.entries[id].total} episodes" }
                            }
                        }
                        div { class: "catalog-add",
                            if state.entries[id].status == "UNLISTED" {
                                button { class: "primary", onclick: move |_| {
                                    library.write().add(id);
                                    panel.set(None);
                                }, "Add to Planning" }
                            } else {
                                strong { "{state.entries[id].status_label()}" }
                                button { class: "primary", onclick: move |_| panel.set(Some(Panel::Editor(id))), "Edit list entry" }
                            }
                        }
                    }
                }
            } else {
                p { class: "catalog-empty", "No matches in the sample catalog." }
            }
        }
    }
}

#[component]
fn Editor(id: usize, mut library: Signal<Library>, mut panel: Signal<Option<Panel>>) -> Element {
    let mut draft = use_signal(|| Draft::new(&library.peek().entries[id]));
    let mut error = use_signal(String::new);
    let mut deleting = use_signal(|| false);
    let mut choosing = use_signal(|| false);
    let d = draft.read();
    rsx! {
        div { class: "entry-editor",
            div { class: "editor-hero",
                img { class: "editor-cover", src: "{d.entry.cover}", alt: "" }
                div { p { class: "eyebrow", "EDIT LIST ENTRY" } h2 { "{d.entry.title}" } }
                button { class: "editor-close", aria_label: "Close editor", onclick: move |_| panel.set(None), "×" }
            }
            div { class: "editor-body",
                div { class: "editor-fields",
                    div { class: "status-choice", "Status"
                        button { class: "status-trigger", onclick: move |_| choosing.toggle(), "{d.entry.status_label()}  ▾" }
                    }
                    label { "Score / 10" input { value: "{d.score}", oninput: move |e| draft.write().score = e.value() } }
                    label { "Episode progress" input { value: "{d.progress}", oninput: move |e| draft.write().progress = e.value() } }
                    label { "Start date" input { value: "{d.entry.start}", oninput: move |e| {
                        let mut d = draft.write();
                        d.touched.insert("startedAt");
                        d.entry.start = e.value();
                    } } }
                    label { "Finish date" input { value: "{d.entry.finish}", oninput: move |e| {
                        let mut d = draft.write();
                        d.touched.insert("completedAt");
                        d.entry.finish = e.value();
                    } } }
                    label { "Total rewatches" input { value: "{d.repeat}", oninput: move |e| {
                        let mut d = draft.write();
                        d.touched.insert("repeat");
                        d.repeat = e.value();
                    } } }
                }
                if choosing() {
                    nav { class: "tabs",
                        for (key, name) in TABS {
                            button { class: if key == d.entry.status { "tab active" } else { "tab" },
                                onclick: move |_| {
                                    let mut d = draft.write();
                                    d.touched.insert("status");
                                    d.entry.status = key;
                                    choosing.set(false);
                                }, "{name}"
                            }
                        }
                    }
                }
                p { class: "hint", "Use YYYY-MM-DD for dates, or leave them blank." }
                label { class: "editor-notes", "Notes"
                    textarea { rows: "4", value: "{d.entry.notes}", oninput: move |e| draft.write().entry.notes = e.value() }
                }
                if !error.read().is_empty() { p { role: "alert", "{error}" } }
                div { class: "editor-actions",
                    if deleting() {
                        span { "Remove from your sample library?" }
                        button { class: "subtle", onclick: move |_| deleting.set(false), "Cancel" }
                        button { class: "danger", onclick: move |_| {
                            library.write().remove(id);
                            panel.set(None);
                        }, "Remove" }
                    } else {
                        button { class: "delete-entry", onclick: move |_| deleting.set(true), "Delete" }
                        button { class: "subtle", onclick: move |_| panel.set(None), "Cancel" }
                        button { class: "primary", onclick: move |_| {
                            match draft().save(&mut library.write(), id) {
                                Ok(()) => panel.set(None),
                                Err(e) => error.set(e.to_string()),
                            }
                        }, "Save" }
                    }
                }
            }
        }
    }
}
