mod covers;
mod storage;
mod sync;

use dioxus::prelude::*;
use std::rc::Rc;
use storage::Entry;

const BATCH: usize = 48;

struct Library {
    entries: Vec<Rc<Entry>>,
    covers: covers::Covers,
}

fn load_library() -> Library {
    let mut covers = covers::Covers::default();
    let entries = storage::load()
        .unwrap_or_default()
        .into_iter()
        .map(|mut entry| {
            // The UI only needs the local URL. Keep the remote URL in SQLite for sync.
            entry.cover_url = entry
                .cover_data
                .take()
                .map(|data| covers.insert(entry.id, data));
            Rc::new(entry)
        })
        .collect();
    Library { entries, covers }
}

const CSS: Asset = asset!("/assets/main.css");
const TABS: [(&str, &str); 6] = [
    ("CURRENT", "Watching"),
    ("COMPLETED", "Completed"),
    ("PAUSED", "On hold"),
    ("DROPPED", "Dropped"),
    ("PLANNING", "Planning"),
    ("REPEATING", "Rewatching"),
];

fn main() {
    let window = dioxus::desktop::WindowBuilder::new().with_title("AniTrack");
    let config = dioxus::desktop::Config::new().with_window(window);

    // Explicitly register as a normal macOS application, including a Dock icon.
    #[cfg(target_os = "macos")]
    let config = {
        use tao::event_loop::EventLoopBuilder;
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};

        let mut event_loop = EventLoopBuilder::with_user_event().build();
        event_loop.set_activation_policy(ActivationPolicy::Regular);
        event_loop.set_dock_visibility(true);
        config.with_event_loop(event_loop)
    };

    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(App);
}

#[component]
fn App() -> Element {
    let mut entries = use_signal(load_library);
    dioxus::desktop::use_asset_handler("covers", move |request, responder| {
        let data = entries.peek().covers.get(request.uri().path());
        tokio::task::spawn_blocking(move || {
            responder.respond(covers::response(data.as_deref()));
        });
    });
    let mut limit = use_signal(|| BATCH);
    let mut tab = use_signal(|| "CURRENT".to_string());
    let mut search = use_signal(String::new);
    let mut client_id = use_signal(String::new);
    let mut token = use_signal(String::new);
    let mut message =
        use_signal(|| storage::last_sync().unwrap_or_else(|| "Not synced yet".into()));
    let mut full = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut connect = use_signal(|| !sync::has_token());
    let selected = tab();
    let query = search().to_lowercase();
    let snapshot = entries.read();
    let library = &snapshot.entries;
    let visible: Vec<_> = library
        .iter()
        .filter(|e| {
            e.status == selected && (query.is_empty() || e.title.to_lowercase().contains(&query))
        })
        .collect();
    rsx! {
        document::Stylesheet { href: CSS }
        header { class: "header", div { class: "brand", span { class: "brand-icon uppercase", "a" } "anitrack" } div { class: "header-right", span { class: "sync-label", "{message}" } button { class: "subtle", onclick: move |_| connect.set(!connect()), "Account" } button { class: "primary", disabled: busy(), onclick: move |_| async move {
            busy.set(true); message.set("Syncing your list…".into());
            match sync::refresh(full(), |status| message.set(status)).await { Ok(changed) => { full.set(false); if changed {entries.set(load_library());} message.set(storage::last_sync().unwrap_or_else(|| "Sync complete".into())); }, Err(e) => message.set(format!("Sync failed: {e}")) }
            busy.set(false);
        }, if busy() { "Syncing…" } else { "Sync list" } } } }
        main { class: "container",
            if connect() {
                section { class: "account", h2 { "Connect AniList" } p { "Create an AniList API application with the PIN redirect URL, then enter its client ID." } a { href: "https://anilist.co/settings/developer", target: "_blank", "Open AniList developer settings ↗" } code { "https://anilist.co/api/v2/oauth/pin" }
                    div { class: "connect-row", input { placeholder: "AniList client ID", value: "{client_id}", oninput: move |e| client_id.set(e.value()) } button { class: "subtle", onclick: move |_| { let id = client_id(); if !id.chars().all(|c| c.is_ascii_digit()) || id.is_empty() { message.set("Enter a valid numeric client ID".into()); } else if let Err(e) = webbrowser::open(&format!("https://anilist.co/api/v2/oauth/authorize?client_id={id}&response_type=token")) { message.set(format!("Could not open browser: {e}")); } }, "Authorize in browser ↗" } }
                    div { class: "connect-row", input { r#type: "password", placeholder: "Paste the access token from AniList", value: "{token}", oninput: move |e| token.set(e.value()) } button { class: "primary", disabled: busy(), onclick: move |_| { match sync::save_token(&token()) { Ok(()) => { token.set(String::new()); connect.set(false); message.set("Account connected. Select Sync list to import your anime.".into()); }, Err(e) => message.set(format!("Could not save credentials: {e}")) } }, "Connect" } }
                    label { input { r#type: "checkbox", checked: full(), disabled: busy(), onchange: move |e| full.set(e.checked()) } " Refresh all anime details on next sync" }
                    p { class: "hint", "Your token is stored in your system credential store. It is never stored in the database." }
                }
            }
            div { class: "page-head relative", div { p { class: "eyebrow", "YOUR ANIME" } h1 { "My list" } p { class: "subtitle", "Your anime, all in one place." } } }
            nav { class: "tabs", for (key, label) in TABS { button { class: if selected == key { "tab active" } else { "tab" }, onclick: move |_| { limit.set(BATCH); tab.set(key.to_string()); }, "{label}" span { class: "count", "{library.iter().filter(|e| e.status == key).count()}" } } } }
            div { class: "toolbar", div { label { r#for: "search", "Search" } input { id: "search", placeholder: "Search your list…", value: "{search}", oninput: move |e| { limit.set(BATCH); search.set(e.value()); } } } span { class: "results", "{visible.len()} titles" } }
            if visible.is_empty() { div { class: "empty", h2 { "Nothing here yet" } p { "Connect your AniList account and sync your list, or try a different search." } } } else {
                div { class: "grid", for entry in visible.iter().take(limit()) { AnimeCard { key: "{entry.id}", entry: Rc::clone(entry) } } }
                if visible.len() > limit() {
                    button {
                        class: "subtle my-8 mx-auto block",
                        onvisible: move |event| {
                            if event.is_intersecting().unwrap_or(false) {
                                limit += BATCH;
                            }
                        },
                        onclick: move |_| limit += BATCH,
                        "Show more"
                    }
                }
            }
        }
    }
}

#[component]
fn AnimeCard(entry: Rc<Entry>) -> Element {
    let details: serde_json::Value = serde_json::from_str(&entry.details).unwrap_or_default();
    let year = details["seasonYear"]
        .as_i64()
        .map(|x| x.to_string())
        .unwrap_or_else(|| "TBA".into());
    let season = details["season"].as_str().unwrap_or("").to_lowercase();
    let score = details["averageScore"]
        .as_i64()
        .map(|x| format!("◉ {x}%"))
        .unwrap_or_default();
    let format = details["format"]
        .as_str()
        .unwrap_or("Anime")
        .replace('_', " ");
    let genres: Vec<String> = details["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_string))
        .take(3)
        .collect();
    let total = entry
        .episodes
        .map(|n| n.to_string())
        .unwrap_or_else(|| "?".into());
    rsx! { article { class: "card", tabindex: "0", div { class: "poster", if let Some(src) = entry.cover_url.as_deref() { img { loading: "lazy", src: "{src}", alt: "{entry.title}" } } else { div { class: "poster-placeholder", "No cover" } } span { class: "progress", "{entry.progress} / {total}" } } h2 { "{entry.title}" }
        div { class: "preview", div { class: "preview-top", span { "{season} {year}" } span { class: "score", "{score}" } } p { "{format}  •  {total} episodes" } div { class: "genres", for genre in genres { span { "{genre}" } } } }
    } }
}
