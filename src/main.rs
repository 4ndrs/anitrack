mod catalog;
mod covers;
mod details;
mod dialog;
mod editor;
mod progress;
mod storage;
mod sync;
mod window;

use dioxus::prelude::*;
use futures_util::StreamExt;
use std::rc::Rc;
use storage::Entry;

const BATCH: usize = 48;

fn accent_style(media: &serde_json::Value) -> Option<String> {
    let hex = media["coverImage"]["color"].as_str()?.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("--cover-color: #{hex}"))
}

#[test]
fn only_hex_cover_colors_become_inline_styles() {
    use serde_json::json;
    assert_eq!(
        accent_style(&json!({"coverImage":{"color":"#Af027b"}})).as_deref(),
        Some("--cover-color: #Af027b")
    );
    assert_eq!(accent_style(&json!({})), None);
    assert_eq!(accent_style(&json!({"coverImage":{"color":null}})), None);
    assert_eq!(
        accent_style(&json!({"coverImage":{"color":"#fff;x:y"}})),
        None
    );
}

struct Library {
    entries: Vec<Rc<Entry>>,
    covers: covers::Covers,
}

impl Library {
    fn entry_mut(&mut self, id: i32) -> Option<&mut Rc<Entry>> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    // Only a successful local save should move the user. Background
    // confirmations update the entry without interrupting navigation.
    fn apply_local_edit(
        &mut self,
        edit: &storage::Edit,
        status: String,
    ) -> Option<(String, String)> {
        let item = Rc::make_mut(self.entry_mut(edit.id)?);
        item.progress = edit.progress;
        if item.status == status {
            return None;
        }
        item.status = status;
        Some((item.status.clone(), item.title.clone()))
    }

    fn filtered(&self, tab: &str, search: &str) -> Vec<&Rc<Entry>> {
        let query = search.to_lowercase();
        let mut visible: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                e.status == tab && (query.is_empty() || e.title.to_lowercase().contains(&query))
            })
            .collect();
        // Keep the requested title in the first batch even when its name
        // also occurs in many other titles.
        if !query.is_empty()
            && let Some(index) = visible.iter().position(|e| e.title == search)
        {
            visible[..=index].rotate_right(1);
        }
        visible
    }
}

fn next_episode(progress: i32, total: Option<i32>, delta: i32) -> Option<i32> {
    let value = progress.checked_add(delta)?;
    (value >= 0 && (delta < 0 || total.is_none_or(|max| value <= max))).then_some(value)
}

fn pending_edits(owner: Option<i64>) -> Vec<Rc<storage::Edit>> {
    owner
        .and_then(|id| storage::pending(id).ok())
        .unwrap_or_default()
        .into_iter()
        .map(Rc::new)
        .collect()
}

async fn upload_pending(
    edit: Rc<storage::Edit>,
    next: &mut tokio::time::Instant,
    mut pending: Signal<Vec<Rc<storage::Edit>>>,
    mut entries: Signal<Library>,
    mut viewing: Signal<Option<Rc<Entry>>>,
) -> storage::AppResult<()> {
    // A newer click may restore the same values. Only accept this exact submission.
    let current = || pending.peek().iter().any(|p| Rc::ptr_eq(p, &edit));
    if !current() {
        return Ok(());
    }
    let saved = sync::send_edit(&edit, next).await?;
    if !current() || !storage::acknowledge(&edit, saved.as_ref())? {
        return Ok(());
    }
    pending.write().retain(|p| !Rc::ptr_eq(p, &edit));
    if let Some(saved) = saved
        && let Some(entry) = entries.write().entry_mut(edit.id)
    {
        Rc::make_mut(entry).status = saved.status;
        if viewing.peek().as_ref().is_some_and(|e| e.id == edit.id) {
            viewing.set(Some(entry.clone()));
        }
    }
    Ok(())
}

fn card_entry(mut entry: Entry, covers: &mut covers::Covers) -> Rc<Entry> {
    // Only the UI uses local cover URLs. Keep the remote URL in SQLite for sync.
    entry.cover_url = entry
        .cover_data
        .take()
        .map(|data| covers.insert(entry.id, data));
    Rc::new(entry)
}

fn load_library() -> Library {
    let mut covers = covers::Covers::default();
    let entries = storage::load()
        .unwrap_or_default()
        .into_iter()
        .map(|entry| card_entry(entry, &mut covers))
        .collect();
    Library { entries, covers }
}

// Embed the generated stylesheet so a source install needs only the executable.
const TABS: [(&str, &str); 6] = [
    ("CURRENT", "Watching"),
    ("COMPLETED", "Completed"),
    ("PAUSED", "On hold"),
    ("DROPPED", "Dropped"),
    ("PLANNING", "Planning"),
    ("REPEATING", "Rewatching"),
];

const VERSION: &str = concat!("AniTrack ", env!("CARGO_PKG_VERSION"));

fn main() {
    if std::env::args_os()
        .skip(1)
        .any(|arg| arg == "-v" || arg == "--version")
    {
        println!("{VERSION}");
        return;
    }

    let window = dioxus::desktop::WindowBuilder::new().with_title("AniTrack");

    // Keep the native frame for macOS corner clipping under our custom header.
    #[cfg(target_os = "macos")]
    let window = {
        use tao::platform::macos::WindowBuilderExtMacOS;

        window
            .with_titlebar_transparent(true)
            .with_title_hidden(true)
            .with_titlebar_buttons_hidden(true)
            .with_fullsize_content_view(true)
    };
    #[cfg(not(target_os = "macos"))]
    let window = window.with_decorations(false);

    let window = match storage::window_size() {
        Some((width, height)) => {
            window.with_inner_size(dioxus::desktop::LogicalSize::new(width, height))
        }
        None => window,
    };
    let config = window::config(window);

    // Explicitly register as a normal macOS application, including a Dock icon.
    #[cfg(target_os = "macos")]
    let config = {
        use tao::event_loop::EventLoopBuilder;
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};

        let mut event_loop = EventLoopBuilder::with_user_event().build();
        event_loop.set_activation_policy(ActivationPolicy::Regular);
        event_loop.set_dock_visibility(true);
        config.with_event_loop(event_loop).with_menu(window::menu())
    };

    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(App);
}

fn use_window_size() -> Callback<()> {
    use dioxus::desktop::{self, WindowEvent, tao::event::Event};

    let window = desktop::use_window();
    let mut pending = use_signal(|| None::<(dioxus::dioxus_core::Task, (u32, u32))>);
    let flush = use_callback(move |()| {
        if let Some((task, dimensions)) = pending.write().take() {
            task.cancel();
            storage::save_window_size(dimensions);
        }
    });
    desktop::use_wry_event_handler(move |event, _| {
        let Event::WindowEvent {
            window_id, event, ..
        } = event
        else {
            return;
        };
        if *window_id != window.id() {
            return;
        }
        match event {
            WindowEvent::Resized(size) => {
                if window.is_minimized() || window.is_maximized() || window.fullscreen().is_some() {
                    return;
                }
                let size = size.to_logical::<u32>(window.scale_factor());
                let dimensions = (size.width, size.height);
                if size.width == 0 || size.height == 0 {
                    return;
                }
                // Avoid a database write while the user drags a window edge.
                if let Some((task, _)) = pending.write().take() {
                    task.cancel();
                }
                let task = spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                    pending.set(None);
                    storage::save_window_size(dimensions);
                });
                pending.set(Some((task, dimensions)));
            }
            WindowEvent::CloseRequested => flush.call(()),
            _ => {}
        }
    });

    // DesktopContext::close bypasses the native CloseRequested event.
    use_callback(move |()| {
        flush.call(());
        desktop::window().close();
    })
}

#[component]
fn App() -> Element {
    let close_window = use_window_size();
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

    let mut message =
        use_signal(|| storage::last_sync().unwrap_or_else(|| "Not synced yet".into()));
    let mut full = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut profile = use_signal(sync::saved_profile);
    let mut account_open = use_signal(|| profile.peek().is_none());
    let connecting = use_signal(|| false);
    let mut owner = use_signal(storage::library_owner);
    let mut pending = use_signal(|| pending_edits(*owner.peek()));
    let mut sending = use_signal(|| 0usize);
    let mut viewing = use_signal(|| None::<Rc<Entry>>);
    let worker = use_coroutine(
        move |mut jobs: UnboundedReceiver<Rc<storage::Edit>>| async move {
            let mut next = tokio::time::Instant::now();
            while let Some(edit) = jobs.next().await {
                // Collapse rapid clicks and recheck after waiting for the rate limit.
                let now = tokio::time::Instant::now();
                if next <= now + std::time::Duration::from_secs(3) {
                    tokio::time::sleep_until(next.max(now + std::time::Duration::from_millis(150)))
                        .await;
                    if let Err(e) = upload_pending(edit, &mut next, pending, entries, viewing).await
                    {
                        eprintln!("[sync] List update pending: {e}");
                    }
                }
                sending -= 1;
            }
        },
    );
    let show_details = use_callback(move |entry| viewing.set(Some(entry)));
    let view_in_list = use_callback(move |(status, title): (String, String)| {
        search.set(title);
        limit.set(BATCH);
        tab.set(status);
        document::eval("document.querySelector('.list-scroll')?.scrollTo(0, 0)");
    });
    let submit = use_callback(move |(edit, status): (storage::Edit, String)| {
        if let Some(destination) = entries.write().apply_local_edit(&edit, status) {
            view_in_list.call(destination);
        }
        let edit = Rc::new(edit);
        pending.with_mut(|edits| {
            edits.retain(|p| p.id != edit.id);
            edits.push(edit.clone());
        });
        sending += 1;
        worker.send(edit);
    });
    let mut editing = use_signal(|| false);
    let mut editor = use_signal(|| None::<editor::Editor>);
    let quit = use_callback(move |_| {
        if editing()
            && editor
                .peek()
                .as_ref()
                .is_some_and(|child| child.send(editor::Command::Quit))
        {
            return;
        }
        close_window.call(());
    });
    #[cfg(target_os = "macos")]
    dioxus::desktop::use_muda_event_handler(move |event| {
        if event.id().0 == "anitrack-quit" {
            quit.call(());
        }
    });
    dioxus::desktop::use_wry_event_handler(move |event, _| {
        use dioxus::desktop::{self, WindowEvent, tao::event::Event};
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            if *editing.peek()
                && editor
                    .peek()
                    .as_ref()
                    .is_some_and(|child| !child.is_closed())
            {
                desktop::window().set_close_behavior(desktop::WindowCloseBehaviour::WindowHides);
                spawn(async move {
                    let main = desktop::window();
                    main.set_visible(true);
                    main.set_close_behavior(desktop::WindowCloseBehaviour::WindowCloses);
                    quit.call(());
                });
            }
        }
    });
    let outcomes = use_coroutine(
        move |mut rx: UnboundedReceiver<editor::Outcome>| async move {
            while let Some(outcome) = rx.next().await {
                editing.set(false);
                match outcome {
                    editor::Outcome::Saved(edit, status) => submit.call((edit, status)),
                    editor::Outcome::Removed(id) => {
                        entries.write().entries.retain(|e| e.id != id);
                        pending.write().retain(|e| e.id != id);
                        message.set("Entry removed from AniList".into());
                    }
                    editor::Outcome::Closed => {}
                    editor::Outcome::Quit => {
                        close_window.call(());
                        continue;
                    }
                }
                dioxus::desktop::window().set_focus();
            }
        },
    );
    let open_editor = use_callback(move |entry: Rc<Entry>| {
        let Some(user) = owner() else { return };
        if editing() {
            return;
        }
        editing.set(true);
        let session = editor::Session {
            cover: entry
                .cover_url
                .as_deref()
                .and_then(|path| entries.peek().covers.get(path)),
            entry,
            user,
        };
        spawn(async move {
            if editor.peek().as_ref().is_none_or(editor::Editor::is_closed) {
                editor.set(editor::create(outcomes.tx()).await);
            }
            if !editor
                .peek()
                .as_ref()
                .is_some_and(|child| child.send(editor::Command::Open(session)))
            {
                editor.set(None);
                editing.set(false);
                message.set("Could not open the editor. Please try again.".into());
            }
        });
    });
    let edit_progress = use_callback(move |(id, delta): (i32, i32)| {
        let Some(user_id) = *owner.peek() else {
            return;
        };
        if *busy.peek()
            || *connecting.peek()
            || profile
                .peek()
                .as_ref()
                .and_then(|p| p.id)
                .is_some_and(|id| id != user_id)
        {
            return;
        }
        let Some(entry) = entries.peek().entries.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        let Some(progress) = next_episode(entry.progress, entry.episodes, delta) else {
            return;
        };
        let changes = serde_json::Map::from_iter([("progress".into(), progress.into())]);
        let (edit, status) = match storage::save_changes(user_id, &entry, changes) {
            Ok(saved) => saved,
            Err(e) => {
                message.set(format!("Could not save episode locally: {e}"));
                return;
            }
        };
        submit.call((edit, status));
    });
    let needs_sync = owner().is_none()
        || profile()
            .and_then(|p| p.id)
            .is_some_and(|id| Some(id) != owner());
    let locked = busy() || connecting() || needs_sync;
    let pending_count = pending.read().len();
    let mut catalog = use_signal(|| None::<catalog::SearchWindow>);
    let mut searching = use_signal(|| false);
    let user = profile().and_then(|p| p.id);
    use_effect(move || {
        let user = profile().and_then(|p| p.id);
        if catalog
            .peek()
            .as_ref()
            .is_some_and(|child| !child.matches(user))
        {
            catalog.set(None);
            searching.set(false);
        }
    });
    let actions = use_coroutine(
        move |mut rx: UnboundedReceiver<catalog::Action>| async move {
            while let Some(action) = rx.next().await {
                match action {
                    catalog::Action::Added(entry) => {
                        let mut library = entries.write();
                        let card = card_entry(entry, &mut library.covers);
                        let index = library.entries.partition_point(|e| {
                            e.title.to_ascii_lowercase() < card.title.to_ascii_lowercase()
                        });
                        library.entries.insert(index, card);
                        continue;
                    }
                    catalog::Action::View(status, title) => view_in_list.call((status, title)),
                    catalog::Action::Hide => {}
                }
                if let Some(child) = catalog.peek().as_ref() {
                    child.hide();
                }
                searching.set(false);
                dioxus::desktop::window().set_focus();
            }
        },
    );
    let open_catalog = move |_| {
        if searching() {
            if let Some(child) = catalog.peek().as_ref() {
                child.focus();
            }
            return;
        }
        searching.set(true);
        let snapshot = catalog::Snapshot {
            user,
            can_add: !locked && user.is_some(),
            known: if needs_sync {
                Default::default()
            } else {
                Rc::new(catalog::membership(&entries.peek().entries))
            },
        };
        if catalog
            .peek()
            .as_ref()
            .is_some_and(|child| child.reopen(snapshot.clone()))
        {
            return;
        }
        spawn(async move {
            let child = catalog::SearchWindow::create(snapshot, actions.tx()).await;
            if child.is_none() {
                searching.set(false);
                message.set("Could not open Find anime. Please try again.".into());
            }
            catalog.set(child);
        });
    };
    let blocked = editing() || searching();
    let selected = tab();
    let snapshot = entries.read();
    let library = &snapshot.entries;
    let visible = snapshot.filtered(&selected, &search.read());
    rsx! {
        header { class: "header",
            onmousedown: move |event| {
                if event.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                    dioxus::desktop::window().drag();
                }
            },
            ondoubleclick: move |_| dioxus::desktop::window().toggle_maximized(),
            div { class: "brand",
                span {
                    class: "brand-icon",
                    aria_hidden: "true",
                    dangerous_inner_html: include_str!("../packaging/icons/anitrack.svg"),
                }
                "AniTrack"
            }
            div { class: "header-right",
                onmousedown: move |event| event.stop_propagation(),
                ondoubleclick: move |event| event.stop_propagation(),
                span { class: "sync-label", title: "{message}", "{message}" }
                button { class: "subtle", disabled: blocked || connecting(), onclick: move |_| account_open.toggle(), "Account" }
                button { class: "primary",
                    disabled: blocked || busy() || connecting() || sending()>0 || profile.read().is_none(),
                    onclick: move |_| async move {
                        busy.set(true); message.set("Syncing your list…".into());
                        let result = sync::refresh(full(), |status| message.set(status)).await;
                        owner.set(storage::library_owner());
                        pending.set(pending_edits(owner()));
                        // Individual retries can succeed even when a later request fails.
                        if matches!(result, Ok(true)) || pending.peek().len() < pending_count {
                            entries.set(load_library());
                        }
                        match result {
                            Ok(_) => {
                                profile.set(sync::saved_profile());
                                full.set(false);
                                message.set(storage::last_sync().unwrap_or_else(|| "Sync complete".into()));
                            }
                            Err(e) => message.set(format!("Sync failed: {e}")),
                        }
                        busy.set(false);
                    },
                    if busy() { "Syncing…" } else { "Sync list" }
                }
                button { class: "window-close", title: "Close", aria_label: "Close", onclick: move |_| quit.call(()), "×" }
            }
        }
        if account_open() {
            AccountDrawer { profile, connecting, busy: busy() || sending()>0, full, message,
                close: move |_| account_open.set(false)
            }
        }
        details::DetailsLayer { viewing }
        if editing() {
            div {class:"catalog-backdrop", onclick:move |_| {
                if editor.peek().as_ref().is_some_and(|child| !child.send(editor::Command::Focus)) {
                    editing.set(false);
                    editor.set(None);
                }
            }}
        }
        if searching() {
            div {class:"catalog-backdrop", onclick:open_catalog}
        }
        div { class: "list-scroll", "inert": blocked.then_some(""),
            main { class: "container",
                div { class: "page-head", div {
                    p { class: "eyebrow", "YOUR ANIME" }
                    h1 { "My list" }
                    p { class: "subtitle", role: "status",
                        if needs_sync && !library.is_empty() {
                            "Sync list to enable editing for this account."
                        } else if pending_count > 0 {
                            if sending()>0 { "Saving changes…" }
                            else { span { class: "edit-status", "Saved locally · {pending_count} pending. Select Sync list to retry." } }
                        } else { "Your anime, all in one place." }
                    }
                }
                }
                div { class: "status-bar",
                    button {class:"primary find-anime",disabled:busy() || connecting() || sending()>0,
                        onclick:open_catalog, aria_label:"Find anime", title:"Find anime",
                        svg {view_box:"0 0 24 24",width:"18",height:"18",stroke:"currentColor",stroke_width:"2.3",fill:"none",stroke_linecap:"round",
                            circle {cx:"10",cy:"10",r:"7"}
                            path {d:"M15 15l6 6"}
                        }
                        span { "Find anime" }
                    }
                    nav { class: "tabs",
                        onmounted: |_| { document::eval(include_str!("status_tabs.js")); },
                        for (key, label) in TABS {
                            button {
                                class: if selected == key { "tab active" } else { "tab" },
                                onclick: move |_| { limit.set(BATCH); tab.set(key.to_string()); },
                                "{label}"
                                span { class: "count", "{library.iter().filter(|e| e.status == key).count()}" }
                            }
                        }
                    }
                }
                div { class: "toolbar", div { label { r#for: "search", "Search" } input { id: "search", r#type: "search", placeholder: "Search your list…", value: "{search}", oninput: move |e| { limit.set(BATCH); search.set(e.value()); } } } span { class: "results", if visible.len() == 1 { "1 title" } else { "{visible.len()} titles" } } }
                if visible.is_empty() { div { class: "empty", h2 { "Nothing here yet" } p { "Connect your AniList account and sync your list, or try a different search." } } } else {
                    div { class: "grid", for entry in visible.iter().take(limit()) { AnimeCard { key: "{entry.id}", entry: Rc::clone(entry), locked, pending: pending.read().iter().any(|e|e.id==entry.id), edit: edit_progress, show_details, open_editor, editor_locked: locked || sending()>0 } } }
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
}

#[component]
fn AnimeCard(
    show_details: Callback<Rc<Entry>>,
    open_editor: Callback<Rc<Entry>>,
    editor_locked: bool,
    entry: Rc<Entry>,
    locked: bool,
    pending: bool,
    edit: Callback<(i32, i32)>,
) -> Element {
    let accent = serde_json::from_str(&entry.details)
        .ok()
        .as_ref()
        .and_then(accent_style);
    let total = entry
        .episodes
        .map(|n| n.to_string())
        .unwrap_or_else(|| "?".into());
    let id = entry.id;
    let selected = entry.clone();
    let viewed = entry.clone();
    rsx! {
        article { class: "card", style: accent,
            button { class: "card-details", aria_label: "View details for {entry.title}",
                aria_haspopup: "dialog", onclick: move |_| show_details.call(viewed.clone()),
            }
            div { class: "poster",
                if let Some(src) = entry.cover_url.as_deref() {
                    img { loading: "lazy", src: "{src}", alt: "" }
                } else {
                    span { class: "poster-placeholder", "No cover" }
                }
                button {class:"pencil",aria_label:"Edit {entry.title}",disabled:editor_locked,onclick:move |_|open_editor.call(selected.clone()),
                    svg {view_box:"0 0 24 24",width:"18",height:"18",fill:"none",stroke:"currentColor",stroke_width:"2",stroke_linecap:"round",stroke_linejoin:"round",
                        path {d:"M15 5l4 4M4 20l5-1L21 7a2.8 2.8 0 0 0-4-4L5 15z"}
                    }
                }
                div { class: "episode-controls",
                    button {
                        aria_label: "Decrease episode progress for {entry.title}",
                        disabled: locked || entry.progress <= 0,
                        onclick: move |_| edit.call((id,-1)),
                        "−"
                    }
                    button {
                        aria_label: "Increase episode progress for {entry.title}",
                        disabled: locked || next_episode(entry.progress,entry.episodes,1).is_none(),
                        onclick: move |_| edit.call((id,1)),
                        "+"
                    }
                }
                span { class: if pending { "progress pending" } else { "progress" },
                    "{entry.progress} / {total}"
                }
            }
            h2 { "{entry.title}" }
    } }
}

#[component]
fn AccountDrawer(
    profile: Signal<Option<sync::Profile>>,
    connecting: Signal<bool>,
    busy: bool,
    full: Signal<bool>,
    message: Signal<String>,
    close: Callback<()>,
) -> Element {
    let mut closing = use_signal(|| false);
    let mut dismiss = move || {
        if !connecting() {
            closing.set(true);
        }
    };
    rsx! {
        dialog {
            id: "account", class: "details", class: if closing() { "leaving" },
            aria_label: "Account",
            onmounted: |_| { document::eval("document.getElementById('account')?.showModal()"); },
            oncancel: move |event| { event.prevent_default(); dismiss(); },
            onclick: move |_| dismiss(),
            div { class: "details-pane account-pane",
                onclick: |event| event.stop_propagation(),
                onanimationend: move |_| {
                    if closing() {
                        document::eval("document.getElementById('account')?.close()");
                        close.call(());
                    }
                },
                div { class: "details-bar",
                    span { class: "eyebrow", "ACCOUNT" }
                    button { class: "window-close", aria_label: "Close account", disabled: connecting(),
                        onclick: move |_| dismiss(), "×" }
                }
                div { class: "details-scroll", tabindex: "0",
                    AccountPanel { profile, connecting, busy: busy || closing(), full, message }
                }
                footer { class: "account-version", "{VERSION}" }
            }
        }
    }
}

#[component]
fn AccountPanel(
    mut profile: Signal<Option<sync::Profile>>,
    mut connecting: Signal<bool>,
    busy: bool,
    mut full: Signal<bool>,
    mut message: Signal<String>,
) -> Element {
    let mut switching = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut client_id = use_signal(String::new);
    let mut token = use_signal(String::new);
    let locked = busy || connecting();
    rsx! {
        section { class: "account",
            if let Some(current) = profile() {
                div { class: "account-summary",
                    if let Some(url) = current.avatar_url {
                        img { key: "{url}", src: url, alt: "", referrerpolicy: "no-referrer",
                            onerror: move |_| {
                                if let Some(current) = profile.write().as_mut() {
                                    current.avatar_url = None;
                                }
                            }
                        }
                    }
                    div {
                        p { class: "eyebrow", "ANILIST" }
                        h2 {
                            if let Some(name) = current.name {
                                "{name}"
                            } else if let Some(id) = current.id {
                                "Connected to AniList · ID {id}"
                            } else {
                                "AniList account connected"
                            }
                        }
                    }
                }
                if !switching() {
                    button { class: "subtle", disabled: locked, onclick: move |_| switching.set(true),
                        "Connect another account"
                    }
                    h3 { "Sync options" }
                    label { class: "refresh-option",
                        input { r#type: "checkbox", checked: full(), disabled: locked, onchange: move |e| full.set(e.checked()) }
                        "Refresh all anime details on next sync"
                    }
                }
            }
            if switching() || profile.read().is_none() {
                if switching() {
                    p { "Your current account stays connected until AniList verifies the new token." }
                } else {
                    h2 { "Connect AniList" }
                }
                p { "Create an AniList API application with the PIN redirect URL, then enter its client ID." }
                a { href: "https://anilist.co/settings/developer", target: "_blank", "Open AniList developer settings ↗" }
                code { "https://anilist.co/api/v2/oauth/pin" }
                div { class: "connect-row",
                    input { placeholder: "AniList client ID", disabled: locked, value: "{client_id}", oninput: move |e| client_id.set(e.value()) }
                    button { class: "subtle", disabled: locked, onclick: move |_| {
                        let id = client_id();
                        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                            error.set("Enter a valid numeric client ID".into());
                        } else if let Err(e) = webbrowser::open(&format!("https://anilist.co/api/v2/oauth/authorize?client_id={id}&response_type=token")) {
                            error.set(format!("Could not open browser: {e}"));
                        } else {
                            error.set(String::new());
                        }
                    }, "Authorize in browser ↗" }
                }
                div { class: "connect-row",
                    input { r#type: "password", placeholder: "Paste the access token from AniList", disabled: locked, value: "{token}", oninput: move |e| token.set(e.value()) }
                    button { class: "primary", disabled: locked || token.read().trim().is_empty(),
                        onclick: move |_| async move {
                            connecting.set(true);
                            match sync::connect(&token(), |status| error.set(status)).await {
                                Ok(verified) => {
                                    profile.set(Some(verified));
                                    token.set(String::new());
                                    client_id.set(String::new());
                                    switching.set(false);
                                    full.set(false);
                                    error.set(String::new());
                                    message.set("Connected. Select Sync list to load this account’s library.".into());
                                }
                                Err(e) => error.set(format!("Could not connect: {e}")),
                            }
                            connecting.set(false);
                        },
                        if connecting() { "Verifying…" } else { "Connect" }
                    }
                    if switching() {
                        button { class: "subtle", disabled: connecting(), onclick: move |_| {
                            switching.set(false);
                            token.set(String::new());
                            client_id.set(String::new());
                            error.set(String::new());
                        }, "Cancel" }
                    }
                }
                if !error.read().is_empty() { p { role: "status", "{error}" } }
                p { class: "hint", "Your token is stored in your system credential store. It is never stored in the database." }
            }
        }
    }
}

#[test]
fn local_status_changes_follow_the_title_and_clearing_search_restores_the_tab() {
    let entry = Entry {
        id: 1,
        title: "Movie".into(),
        status: "PLANNING".into(),
        progress: 0,
        episodes: Some(1),
        cover_url: None,
        cover_data: None,
        details: "{}".into(),
    };
    let mut library = Library {
        entries: vec![
            Rc::new(Entry {
                id: 2,
                status: "COMPLETED".into(),
                title: "Another Movie".into(),
                ..entry.clone()
            }),
            Rc::new(Entry {
                id: 3,
                status: "COMPLETED".into(),
                title: "Other".into(),
                ..entry.clone()
            }),
            Rc::new(entry),
        ],
        covers: Default::default(),
    };
    let edit = storage::Edit {
        user_id: 4,
        id: 1,
        progress: 1,
        patch: None,
    };
    let (tab, search) = library.apply_local_edit(&edit, "COMPLETED".into()).unwrap();
    assert_eq!((&*tab, &*search), ("COMPLETED", "Movie"));
    assert_eq!(library.filtered(&tab, &search)[0].id, 1);
    assert_eq!(library.filtered(&tab, "").len(), 3);
    assert_eq!(library.apply_local_edit(&edit, "COMPLETED".into()), None);
    assert_eq!(
        library.apply_local_edit(&edit, "PAUSED".into()),
        Some(("PAUSED".into(), "Movie".into()))
    );
    assert_eq!(library.filtered("PAUSED", "movie")[0].progress, 1);
}

#[test]
fn episode_bounds_allow_unknown_totals() {
    assert_eq!(next_episode(0, None, -1), None);
    assert_eq!(next_episode(12, Some(12), 1), None);
    assert_eq!(next_episode(12, None, 1), Some(13));
    assert_eq!(next_episode(12, Some(12), -1), Some(11));
}
