use dioxus::native::{LogicalSize, WindowAttributes};
use dioxus::prelude::*;

#[path = "../fixtures.rs"]
mod fixtures;
mod model;
use model::{Library, TABS};

mod overlays;
use overlays::Overlay;

// Supply just the types used by the shared progress and date rules, without
// linking the desktop database or account services.
#[path = "../../../src/progress.rs"]
mod progress;
mod storage {
    pub type AppResult<T> = Result<T, Box<dyn std::error::Error>>;
    pub struct State {
        pub status: String,
        pub progress: i32,
    }
}

const CSS: &str = concat!(
    include_str!("../../../assets/main.css"),
    "\n",
    include_str!("native.css")
);

fn main() {
    let window = WindowAttributes::default()
        .with_title("AniTrack · Blitz offline demo")
        .with_inner_size(LogicalSize::new(1280, 800))
        .with_min_inner_size(LogicalSize::new(620, 480));
    dioxus::native::launch_cfg(App, vec![], vec![Box::new(window)]);
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Account,
    Catalog,
    Details(usize),
    Editor(usize),
}

#[component]
fn App() -> Element {
    let mut library = use_signal(Library::demo);
    let mut panel = use_signal(|| None::<Panel>);
    let error = use_signal(String::new);
    let state = library.read();
    let visible = state.visible();
    let count = visible.len();

    rsx! {
        style { "{CSS}" }
        div { class: "demo", onkeydown: move |event| {
            if event.key() == Key::Escape { panel.set(None); }
        },
            header { class: "header",
                div { class: "brand",
                    span { class: "brand-icon", aria_hidden: "true",
                        dangerous_inner_html: include_str!("../../../packaging/icons/anitrack.svg"),
                    }
                    span { "AniTrack" }
                }
                div { class: "header-right",
                    span { class: "sync-label", "Offline demo" }
                    button { class: "subtle", onclick: move |_| panel.set(Some(Panel::Account)), "Account" }
                    button { class: "primary", disabled: true, "Sync list" }
                }
            }
            div { class: "list-scroll",
                main { class: "container",
                    div { class: "page-head",
                        div {
                            p { class: "eyebrow", "YOUR ANIME" }
                            h1 { "My list" }
                            p { class: "subtitle", role: "status",
                                if error.read().is_empty() { "Your anime, all in one place." }
                                else { span { class: "edit-status", "{error}" } }
                            }
                        }
                        button { class: "primary find-anime", onclick: move |_| panel.set(Some(Panel::Catalog)),
                            svg { view_box: "0 0 24 24", width: "18", height: "18", stroke: "currentColor", stroke_width: "2.3", fill: "none", stroke_linecap: "round",
                                circle {cx:"10",cy:"10",r:"7"}
                                path {d:"M15 15l6 6"}
                            }
                            span { "Find anime" }
                        }
                    }
                    div { class: "status-bar",
                        nav { class: "tabs",
                            for (key, label) in TABS {
                                button {
                                    class: if state.tab == key { "tab active" } else { "tab" },
                                    onclick: move |_| library.write().tab = key,
                                    span { "{label}" }
                                    span { class: "count", "{state.entries.iter().filter(|e| e.status == key).count()}" }
                                }
                            }
                        }
                    }
                    div { class: "toolbar",
                        div {
                            label { r#for: "search", "Search" }
                            div { class: "search-box",
                                if state.search.is_empty() { span { class: "search-prompt", aria_hidden: "true", "Search your list…" } }
                                input { id: "search", r#type: "text",
                                    value: "{state.search}", oninput: move |e| library.write().search = e.value()
                                }
                                if !state.search.is_empty() {
                                    button { class: "clear-search", aria_label: "Clear search",
                                        onclick: move |_| library.write().search.clear(), "×"
                                    }
                                }
                            }
                        }
                        span { class: "results", if count == 1 { "1 title" } else { "{count} titles" } }
                    }
                    if visible.is_empty() {
                        div { class: "empty", h2 { "Nothing here yet" } p { "Try a different search or status." } }
                    } else {
                        div { class: "grid",
                            for id in visible { AnimeCard { key: "{id}", id, library, panel, error } }
                        }
                    }
                }
            }
            if let Some(open) = panel() {
                Overlay { open, library, panel }
            }
        }
    }
}

#[component]
fn AnimeCard(
    id: usize,
    mut library: Signal<Library>,
    mut panel: Signal<Option<Panel>>,
    mut error: Signal<String>,
) -> Element {
    let mut step = move |delta| match library.write().step(id, delta) {
        Ok(()) => error.write().clear(),
        Err(e) => error.set(e.to_string()),
    };
    let entry = &library.read().entries[id];
    rsx! {
        article { class: "card",
            div { class: "poster",
                img { src: "{entry.cover}", alt: "" }
                button { class: "card-details", aria_label: "View details for {entry.title}",
                    onclick: move |_| panel.set(Some(Panel::Details(id))),
                }
                button { class: "pencil", aria_label: "Edit {entry.title}", onclick: move |_| panel.set(Some(Panel::Editor(id))),
                    svg {view_box:"0 0 24 24",width:"18",height:"18",fill:"none",stroke:"currentColor",stroke_width:"2",stroke_linecap:"round",stroke_linejoin:"round",
                        path {d:"M15 5l4 4M4 20l5-1L21 7a2.8 2.8 0 0 0-4-4L5 15z"}
                    }
                }
                div { class: "episode-controls",
                    button { aria_label: "Decrease episode progress for {entry.title}", disabled: (entry.progress <= 0).then_some(true),
                        onclick: move |_| step(-1), "−"
                    }
                    button { aria_label: "Increase episode progress for {entry.title}", disabled: (entry.progress >= entry.total).then_some(true),
                        onclick: move |_| step(1), "+"
                    }
                }
                span { class: "progress", "{entry.progress} / {entry.total}" }
            }
            h2 { onclick: move |_| panel.set(Some(Panel::Details(id))), "{entry.title}" }
        }
    }
}

#[cfg(test)]
mod tests;
