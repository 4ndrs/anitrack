use crate::{
    App, TABS,
    catalog::{self, Catalog, Hit},
    covers, details,
    editor::{self, Editor, Intent},
    library::{Library, next_episode},
    storage::{self, AppResult, Entry},
    sync::Profile,
    tab_index,
    worker::{Event, Job, Snapshot},
};
use serde_json::{Map, Value};
use std::{rc::Rc, sync::Arc};
use tokio::sync::mpsc::UnboundedSender;

pub(crate) fn last_sync_message(stored: Option<&str>) -> slint::SharedString {
    let Some(stored) = stored else {
        return "Not synced yet".into();
    };
    // SQLite stores the full label in UTC. Resolve the local offset at the
    // sync instant, which can differ from today's daylight-saving offset.
    let Ok(utc) =
        chrono::NaiveDateTime::parse_from_str(stored, "Last synced %Y-%m-%d %H:%M:%S UTC")
    else {
        return stored.into();
    };
    let local = utc.and_utc().with_timezone(&chrono::Local);
    local
        .format("Last synced %Y-%m-%d %H:%M:%S")
        .to_string()
        .into()
}

enum Backend {
    Live(UnboundedSender<Job>),
    #[cfg(any(test, feature = "demo"))]
    Demo {
        db: Box<storage::Scratch>,
        entries: Vec<(Entry, Value)>,
    },
}

pub struct Session {
    backend: Backend,
    pub library: Library,
    pub catalog: Catalog,
    pub editor: Option<Editor>,
    profile: Option<Profile>,
    owner: Option<i64>,
    sending: usize,
    search_ticket: u64,
    editor_ticket: u64,
    closing_window: bool,
    connecting: bool,
    // Both panels use the status picker, but their drafts are independent.
    preview: Option<(i32, i32)>,
}

impl Session {
    fn new(backend: Backend) -> Self {
        Self {
            backend,
            library: Library::default(),
            catalog: Catalog::default(),
            editor: None,
            profile: None,
            owner: None,
            sending: 0,
            search_ticket: 0,
            editor_ticket: 0,
            closing_window: false,
            connecting: false,
            preview: None,
        }
    }

    pub fn live(send: UnboundedSender<Job>) -> Self {
        Self::new(Backend::Live(send))
    }

    #[cfg(any(test, feature = "demo"))]
    pub fn demo(entries: Vec<(Entry, Value)>) -> AppResult<Self> {
        let mut db = storage::Scratch::new()?;
        let mut listed = Vec::new();
        for (entry, fields) in &entries {
            if entry.status != "UNLISTED" {
                db.insert(entry, fields)?;
                listed.push(Rc::new(entry.clone()));
            }
        }
        let mut s = Self::new(Backend::Demo {
            db: Box::new(db),
            entries,
        });
        s.library.entries = listed;
        s.owner = Some(storage::Scratch::USER);
        s.profile = Some(Profile {
            id: s.owner,
            name: Some("Demo".into()),
            avatar_url: None,
        });
        Ok(s)
    }

    pub fn init(&mut self, app: &App) {
        let demo = !matches!(self.backend, Backend::Live(_));
        app.set_demo(demo);
        app.set_busy(!demo);
        app.set_message(
            if demo {
                "Demo library"
            } else {
                "Loading library…"
            }
            .into(),
        );
        self.library.connect(app);
        self.permissions(app);
    }

    pub fn send(&self, app: &App, job: Job) -> bool {
        match &self.backend {
            Backend::Live(send) => {
                if send.send(job).is_ok() {
                    return true;
                }
                app.set_message("Sync worker stopped. Restart AniTrack to retry.".into());
                false
            }
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { .. } => false,
        }
    }

    fn user(&self) -> Option<i64> {
        self.profile.as_ref().and_then(|p| p.id)
    }

    fn permissions(&self, app: &App) {
        let editable = can_edit(self.owner, self.user());
        app.set_connected(self.profile.is_some());
        app.set_can_edit(editable && !app.get_busy());
        app.set_can_add(editable && self.user().is_some() && !app.get_busy());
        app.set_sending(self.sending > 0);
        let name = self
            .profile
            .as_ref()
            .and_then(|p| p.name.clone())
            .or_else(|| self.user().map(|id| format!("AniList · ID {id}")))
            .unwrap_or_else(|| "AniList account".into());
        app.set_account_name(name.into());
    }

    fn account(&mut self, app: &App, profile: Option<Profile>) {
        if profile != self.profile {
            self.search_ticket += 1;
            self.editor_ticket += 1;
            self.catalog = Catalog::default();
            self.preview = None;
            app.set_catalog_query(Default::default());
            app.set_catalog(Default::default());
            app.set_catalog_feedback(Default::default());
            app.set_searching(false);
            app.set_previewing(false);
            app.set_has_more(false);
            app.set_page(1);
            app.set_avatar(Default::default());
            self.profile = profile;
        }
    }

    fn loaded(&mut self, app: &App, snapshot: AppResult<Snapshot>, profile: Option<Profile>) {
        self.account(app, profile);
        match snapshot {
            Ok(snapshot) => {
                self.owner = snapshot.owner;
                self.library = Library::default();
                self.library.entries = snapshot.entries.into_iter().map(Rc::new).collect();
                self.library.pending = snapshot
                    .pending
                    .into_iter()
                    .map(|edit| (edit.id, Arc::new(edit)))
                    .collect();
                self.library.connect(app);
                app.set_message(last_sync_message(snapshot.last_sync.as_deref()));
            }
            Err(_) => {
                self.owner = None;
                app.set_message("Could not read the cached library. Check local storage.".into());
            }
        }
        app.set_busy(false);
        self.permissions(app);
    }

    pub fn connect(&mut self, app: &App) {
        if app.get_panel() != "account" || app.get_busy() || self.sending > 0 {
            return;
        }
        let token = app.get_token();
        app.set_token(Default::default());
        if token.trim().is_empty() {
            app.set_error("Paste your AniList access token.".into());
            return;
        }
        if self.send(app, Job::Connect(token.to_string())) {
            self.connecting = true;
            app.set_busy(true);
            app.set_error(Default::default());
            self.permissions(app);
        }
    }

    pub fn authorize(&self, app: &App) {
        if app.get_panel() != "account" || app.get_busy() {
            return;
        }
        let id = app.get_client_id();
        if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) {
            app.set_error("Enter a valid numeric client ID.".into());
            return;
        }
        app.set_error(Default::default());
        self.send(
            app,
            Job::Browser(format!(
                "https://anilist.co/api/v2/oauth/authorize?client_id={id}&response_type=token"
            )),
        );
    }

    pub fn sync(&self, app: &App) {
        if app.get_busy()
            || self.sending > 0
            || self.profile.is_none()
            || !matches!(app.get_panel().as_str(), "" | "account")
        {
            return;
        }
        if self.send(app, Job::Sync(app.get_full())) {
            app.set_busy(true);
            app.set_message("Syncing your list…".into());
            self.permissions(app);
        }
    }

    pub fn receive(&mut self, app: &App, event: Event) {
        match event {
            Event::Loaded(snapshot, profile) => self.loaded(app, snapshot, profile),
            Event::Status(status) => app.set_message(status.into()),
            Event::Connected(result) => {
                self.connecting = false;
                app.set_busy(false);
                match result {
                    Ok(profile) => {
                        self.account(app, Some(profile));
                        app.set_switching(false);
                        app.set_full(false);
                        app.set_client_id(Default::default());
                        app.set_message("Connected. Select Sync list to load your library.".into());
                        self.avatar(app);
                    }
                    Err(_) => {
                        app.set_error(
                            "Could not connect. Check the token, network and credential store."
                                .into(),
                        );
                        app.set_message("Connection failed".into());
                    }
                }
                self.permissions(app);
            }
            Event::Synced(result, snapshot, profile) => {
                self.loaded(app, snapshot, profile);
                match result {
                    Ok(_) => app.set_full(false),
                    Err(error) => {
                        let message = if error.to_string().starts_with("Dates conflict") {
                            "Dates conflict. Correct the pending dates, then sync again."
                        } else {
                            "Sync failed. Check your connection or reconnect your account."
                        };
                        app.set_message(message.into());
                    }
                }
            }
            Event::Uploaded(edit, result) => {
                self.sending -= 1;
                self.permissions(app);
                // Only acknowledge the exact submission, even when a later click
                // happens to restore identical values.
                if let Some(edit) = edit.upgrade()
                    && self
                        .library
                        .pending
                        .get(&edit.id)
                        .is_some_and(|p| Arc::ptr_eq(&edit, p))
                    && let Ok(saved) = result
                    && storage::acknowledge(&edit, saved.as_ref()).unwrap_or(false)
                {
                    self.library.pending.remove(&edit.id);
                    if let Some(saved) = saved
                        && let Some(entry) = self.library.entry_mut(edit.id)
                    {
                        Rc::make_mut(entry).status = saved.status;
                    }
                    self.library.refresh(app);
                    if app.get_panel() == "details" && app.get_selected().id == edit.id {
                        self.select(app, edit.id, true);
                    }
                }
            }
            Event::Fields(ticket, id, result)
                if self.editor_ticket == ticket
                    && app.get_panel() == "editor"
                    && app.get_selected().id == id =>
            {
                self.fields(app, id, result)
            }
            Event::Results(ticket, result) if self.search_ticket == ticket => {
                self.results(app, result)
            }
            Event::Cover(ticket, id, data) if self.search_ticket == ticket => {
                self.catalog.cover(app, id, data)
            }
            Event::Added(result) => self.added(app, result),
            Event::Deleted(id, result) => self.deleted(app, id, result),
            Event::Avatar(url, data)
                if self.profile.as_ref().and_then(|p| p.avatar_url.as_ref()) == Some(&url) =>
            {
                app.set_avatar(covers::image(&data).unwrap_or_default());
            }
            Event::BrowserFailed => app.set_error("Could not open your browser.".into()),
            _ => {}
        }
    }

    fn avatar(&self, app: &App) {
        if let Some(url) = self.profile.as_ref().and_then(|p| p.avatar_url.clone()) {
            self.send(app, Job::Avatar(url));
        }
    }

    pub(super) fn select(&mut self, app: &App, id: i32, personal: bool) -> bool {
        let Some(entry) = self.library.entry(id) else {
            return false;
        };
        let mut row = details::anime(
            entry,
            &self.library.covers,
            self.library.pending.contains_key(&id),
        );
        if personal {
            let data = match &mut self.backend {
                Backend::Live(_) => storage::editor_data(id)
                    .ok()
                    .flatten()
                    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok()),
                #[cfg(any(test, feature = "demo"))]
                Backend::Demo { db, .. } => db.fields(id).ok(),
            }
            .unwrap_or_default();
            row.notes = data["notes"].as_str().unwrap_or_default().into();
            row.score = (data["scoreRaw"].as_f64().unwrap_or_default() / 10.)
                .to_string()
                .into();
        }
        app.set_selected(row);
        true
    }

    pub fn open(&mut self, app: &App, panel: slint::SharedString, id: i32) {
        if !app.get_panel().is_empty() || !app.get_confirm().is_empty() {
            return;
        }
        app.set_error(Default::default());
        match panel.as_str() {
            "details" if !app.get_busy() && self.select(app, id, true) => {}
            "editor" if app.get_can_edit() && self.sending == 0 && self.select(app, id, false) => {
                app.set_panel(panel);
                self.load_fields(app);
                return;
            }
            "account" if !app.get_busy() => self.avatar(app),
            "catalog" if !app.get_busy() && self.sending == 0 => {
                app.set_previewing(false);
                app.set_catalog_feedback(Default::default());
                self.update_catalog(app);
                if let Some((id, status)) = self.preview
                    && let Some(hit) = self.catalog.hit(id)
                {
                    app.set_selected(hit.anime(&self.catalog.known));
                    app.set_draft_status(status);
                    app.set_previewing(true);
                }
            }
            _ => return,
        }
        app.set_panel(panel);
    }

    pub fn load_fields(&mut self, app: &App) {
        if app.get_panel() != "editor" || app.get_loading_fields() || self.editor.is_some() {
            return;
        }
        let Some(owner) = self.owner else {
            return;
        };
        let id = app.get_selected().id;
        self.editor_ticket += 1;
        app.set_error(Default::default());
        app.set_fields_unavailable(false);
        match &mut self.backend {
            Backend::Live(_) => {
                if self.send(app, Job::Fields(self.editor_ticket, owner, id)) {
                    app.set_loading_fields(true);
                } else {
                    self.fields(app, id, Err("Worker unavailable".into()));
                }
            }
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { db, .. } => {
                let fields = db.fields(id);
                self.fields(app, id, fields);
            }
        }
    }

    fn fields(&mut self, app: &App, id: i32, result: AppResult<Value>) {
        app.set_loading_fields(false);
        match (self.library.entry(id), result) {
            (Some(entry), Ok(data)) => self.editor = Some(Editor::open(app, entry, data)),
            _ => {
                app.set_fields_unavailable(true);
                app.set_error(
                    "Could not load this entry. Check your connection or sync your list.".into(),
                );
            }
        }
    }

    fn dismiss(&mut self, app: &App) {
        if app.get_panel() == "catalog" && app.get_previewing() {
            self.preview = Some((app.get_selected().id, app.get_draft_status()));
        }
        if app.get_panel() == "catalog" && app.get_searching() {
            self.search_ticket += 1;
            app.set_searching(false);
        }
        if app.get_panel() == "editor" {
            self.editor_ticket += 1;
            app.set_loading_fields(false);
            self.editor = None;
        }
        app.set_previewing(false);
        app.set_panel(Default::default());
        app.set_error(Default::default());
        app.set_token(Default::default());
        app.set_client_id(Default::default());
        app.set_switching(false);
    }

    pub fn close(&mut self, app: &App, intent: Intent) -> bool {
        if !app.get_confirm().is_empty() {
            return false;
        }
        if self.connecting
            || (app.get_busy() && matches!(app.get_panel().as_str(), "catalog" | "editor"))
        {
            return false;
        }
        if intent == Intent::Delete && (self.editor.is_none() || !app.get_can_add()) {
            return false;
        }
        // Closing a drawer or Find anime must leave the editor's draft alone.
        let dirty =
            app.get_panel() == "editor" && self.editor.as_ref().is_some_and(|e| e.dirty(app));
        if let Some(mut prompt) = editor::confirmation(intent, &app.get_selected().title, dirty) {
            if app.get_demo() && intent == Intent::Delete {
                prompt.title = format!("Remove {} from the demo list?", app.get_selected().title);
                prompt.message =
                    "This only changes the demo. Restarting restores the sample library.".into();
            }
            self.closing_window = intent == Intent::Quit;
            prompt.show(
                app,
                if intent == Intent::Delete {
                    "delete"
                } else {
                    "discard"
                },
            );
            return false;
        }
        self.dismiss(app);
        true
    }

    pub fn answer(&mut self, app: &App, yes: bool) {
        let kind = app.get_confirm();
        let quit = std::mem::take(&mut self.closing_window);
        app.set_confirm(Default::default());
        if !yes {
            return;
        }
        match kind.as_str() {
            "delete" if self.editor.is_some() && app.get_can_add() => {
                let Some(user) = self.user() else {
                    return;
                };
                let id = app.get_selected().id;
                match &mut self.backend {
                    Backend::Live(_) => {
                        if self.send(app, Job::Delete(user, id)) {
                            app.set_busy(true);
                        }
                    }
                    #[cfg(any(test, feature = "demo"))]
                    Backend::Demo { db, .. } => {
                        let result = db.remove(id);
                        self.deleted(app, id, result);
                    }
                }
            }
            "discard" => {
                self.dismiss(app);
                if quit {
                    let _ = slint::quit_event_loop();
                }
            }
            _ => {}
        }
    }

    fn deleted(&mut self, app: &App, id: i32, result: AppResult<()>) {
        app.set_busy(false);
        if result.is_err() {
            app.set_error(
                "Could not confirm deletion. Sync your list to check before trying again.".into(),
            );
            return;
        }
        self.library.entries.retain(|e| e.id != id);
        self.library.pending.remove(&id);
        self.library.covers.remove(id);
        self.dismiss(app);
        self.library.refresh(app);
        self.update_catalog(app);
        app.set_message("Entry removed".into());
    }

    pub fn step(&mut self, app: &App, id: i32, delta: i32) {
        if !app.get_panel().is_empty() || !app.get_can_edit() {
            return;
        }
        let Some(entry) = self.library.entry(id).cloned() else {
            return;
        };
        let Some(progress) = next_episode(entry.progress, entry.episodes, delta) else {
            return;
        };
        let changes = Map::from_iter([("progress".into(), progress.into())]);
        if let Err(error) = self.submit(app, &entry, changes) {
            app.set_message(error.to_string().into());
        }
    }

    pub fn save(&mut self, app: &App) {
        if app.get_busy() || !app.get_confirm().is_empty() || !app.get_can_edit() {
            return;
        }
        let Some(editor) = &self.editor else {
            return;
        };
        let Some(entry) = self.library.entry(app.get_selected().id).cloned() else {
            return;
        };
        let result = editor
            .changes(app, entry.episodes)
            .and_then(|changes| self.submit(app, &entry, changes));
        match result {
            Ok(()) => self.dismiss(app),
            Err(error) => app.set_error(error.to_string().into()),
        }
    }

    fn submit(&mut self, app: &App, entry: &Entry, changes: Map<String, Value>) -> AppResult<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let owner = self
            .owner
            .filter(|_| can_edit(self.owner, self.user()))
            .ok_or("Sync your account first.")?;
        // Never show an edit or schedule its upload until the transaction commits.
        let (edit, status) = match &mut self.backend {
            Backend::Live(_) => storage::save_changes(owner, entry, changes)?,
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { db, .. } => db.save(entry, changes)?,
        };
        if let Some((status, title)) = self.library.apply_local_edit(&edit, status) {
            app.set_tab(tab_index(&status));
            app.set_query(title.into());
        }
        if matches!(self.backend, Backend::Live(_)) {
            let edit = Arc::new(edit);
            self.library.pending.insert(edit.id, edit.clone());
            if self.user() == Some(owner) && self.send(app, Job::Upload(Arc::downgrade(&edit))) {
                self.sending += 1;
                self.permissions(app);
            }
        }
        self.library.refresh(app);
        Ok(())
    }

    pub(super) fn update_catalog(&mut self, app: &App) {
        let known = if can_edit(self.owner, self.user()) {
            catalog::membership(&self.library.entries)
        } else {
            Default::default()
        };
        self.catalog.update(app, known);
    }

    pub fn search(&mut self, app: &App, delta: i32) {
        if app.get_panel() != "catalog" || app.get_busy() || app.get_searching() {
            return;
        }
        let (term, page) = if delta == 0 {
            (app.get_catalog_query().trim().to_owned(), 1)
        } else {
            (
                self.catalog.term.clone(),
                app.get_page().saturating_add(delta),
            )
        };
        if term.is_empty() || page < 1 || (delta > 0 && !app.get_has_more()) {
            return;
        }
        self.search_ticket += 1;
        app.set_page(page);
        app.set_error(Default::default());
        app.set_catalog_feedback(Default::default());
        app.set_has_more(false);
        app.set_previewing(false);
        self.catalog.term = term.clone();
        self.preview = None;
        self.catalog.hits.clear();
        self.update_catalog(app);
        match &self.backend {
            Backend::Live(_) => {
                if self.send(
                    app,
                    Job::Search(self.search_ticket, self.user(), term, page as u32),
                ) {
                    app.set_searching(true);
                }
            }
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { entries, .. } => {
                let term = term.to_lowercase();
                let items = entries
                    .iter()
                    .filter(|(e, _)| e.title.to_lowercase().contains(&term))
                    .filter_map(|(e, _)| serde_json::from_str(&e.details).ok())
                    .collect();
                self.results(app, Ok((items, false)));
                if let Backend::Demo { entries, .. } = &self.backend {
                    for (e, _) in entries {
                        if let Some(data) = &e.cover_data {
                            self.catalog.cover(app, e.id, data.clone());
                        }
                    }
                }
            }
        }
    }

    fn results(&mut self, app: &App, result: AppResult<(Vec<Value>, bool)>) {
        app.set_searching(false);
        match result {
            Ok((items, more)) => {
                self.catalog.hits = items.into_iter().filter_map(Hit::new).collect();
                app.set_has_more(more);
                self.update_catalog(app);
                if self.catalog.hits.is_empty() {
                    app.set_catalog_feedback("No anime found.".into());
                }
            }
            Err(_) => app.set_error("Search failed. Check your connection and try again.".into()),
        }
    }

    pub fn preview(&mut self, app: &App, id: i32) {
        if app.get_panel() != "catalog" || app.get_busy() {
            return;
        }
        if let Some(hit) = self.catalog.hit(id) {
            app.set_catalog_feedback(Default::default());
            app.set_selected(hit.anime(&self.catalog.known));
            app.set_previewing(true);
            app.set_draft_status(tab_index("PLANNING"));
            app.set_error(Default::default());
        }
    }

    pub fn add(&mut self, app: &App, id: i32) {
        if !app.get_can_add()
            || app.get_busy()
            || app.get_panel() != "catalog"
            || !app.get_previewing()
            || app.get_selected().id != id
        {
            return;
        }
        let Some(user) = self.user().filter(|&id| Some(id) == self.owner) else {
            return;
        };
        let Some(hit) = self.catalog.hit(id) else {
            return;
        };
        if hit.listed(&self.catalog.known).is_some() {
            return;
        }
        let Some(&(status, _)) = TABS.get(app.get_draft_status() as usize) else {
            return;
        };
        app.set_error(Default::default());
        match &mut self.backend {
            Backend::Live(_) => {
                if self.send(app, Job::Add(user, hit.media.clone(), status)) {
                    app.set_busy(true);
                }
            }
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { db, entries } => {
                if let Some((entry, fields)) = entries.iter().find(|(e, _)| e.id == id) {
                    let mut entry = entry.clone();
                    entry.status = status.into();
                    let result = db.insert(&entry, fields).map(|_| entry);
                    self.added(app, result);
                }
            }
        }
    }

    fn added(&mut self, app: &App, result: AppResult<Entry>) {
        app.set_busy(false);
        let Ok(entry) = result else {
            app.set_error(
                "Could not confirm the addition. Sync your list to check before trying again."
                    .into(),
            );
            return;
        };
        self.library.entries.push(Rc::new(entry));
        self.library
            .entries
            .sort_by_cached_key(|e| e.title.to_ascii_lowercase());
        self.library.refresh(app);
        self.update_catalog(app);
        app.set_catalog_feedback("Added to your list.".into());
    }

    pub fn view(&mut self, app: &App, id: i32) {
        if app.get_panel() != "catalog"
            || app.get_busy()
            || !self.catalog.known.contains_key(&i64::from(id))
        {
            return;
        }
        if let Some(entry) = self.library.entries.iter().find(|entry| {
            serde_json::from_str::<Value>(&entry.details).is_ok_and(|media| media["id"] == id)
        }) {
            app.set_tab(tab_index(&entry.status));
            app.set_query(entry.title.as_str().into());
            self.dismiss(app);
            self.library.refresh(app);
        }
    }
}

fn can_edit(owner: Option<i64>, user: Option<i64>) -> bool {
    owner.is_some() && user.is_none_or(|id| Some(id) == owner)
}

#[test]
fn cached_library_requires_an_owner_and_rejects_a_different_account() {
    assert!(!can_edit(None, None));
    assert!(!can_edit(None, Some(12)));
    assert!(!can_edit(Some(13), Some(12)));
    assert!(can_edit(Some(12), Some(12)));
    assert!(can_edit(Some(12), None));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppWindow, storage::Edit};
    use serde_json::json;
    use slint::{ComponentHandle, Model};

    fn profile(id: i64) -> Profile {
        Profile {
            id: Some(id),
            name: None,
            avatar_url: None,
        }
    }

    // A real Slint controller with a mailbox instead of a worker. No jobs
    // reach a credential store, a database connection, or the network.
    fn session() -> (
        AppWindow,
        Session,
        tokio::sync::mpsc::UnboundedReceiver<Job>,
    ) {
        crate::headless::setup_controller_test();
        let ui = AppWindow::new().unwrap();
        let app = ui.global::<App>();
        let (send, jobs) = tokio::sync::mpsc::unbounded_channel();
        let mut state = Session::live(send);
        state.init(&app);
        let snapshot = Snapshot {
            entries: vec![Entry {
                id: 10,
                status: "COMPLETED".into(),
                title: "Morning".into(),
                progress: 1,
                episodes: Some(1),
                cover_url: None,
                cover_data: None,
                details: json!({"id":40,"title":{"romaji":"Morning"}}).to_string(),
            }],
            owner: Some(7),
            pending: vec![],
            last_sync: None,
        };
        state.receive(&app, Event::Loaded(Ok(snapshot), Some(profile(7))));
        (ui, state, jobs)
    }

    #[test]
    fn last_sync_uses_local_time_at_startup_and_after_sync() {
        use chrono::{Local, TimeZone};

        let (ui, mut state, _) = session();
        let app = ui.global::<App>();
        assert_eq!(app.get_message(), "Not synced yet");
        let snapshot = |stamp| {
            Ok(Snapshot {
                entries: vec![],
                owner: Some(7),
                pending: vec![],
                last_sync: Some(stamp),
            })
        };
        // Start with known local times on opposite sides of midnight and
        // in different seasons, then supply their UTC instants as SQLite does.
        let winter = Local.with_ymd_and_hms(2025, 1, 15, 0, 15, 12).unwrap();
        let summer = Local.with_ymd_and_hms(2025, 7, 14, 23, 58, 34).unwrap();
        let cached = snapshot(format!("Last synced {} UTC", winter.naive_utc()));
        state.receive(&app, Event::Loaded(cached, Some(profile(7))));
        assert_eq!(app.get_message(), "Last synced 2025-01-15 00:15:12");

        let fresh = snapshot(format!("Last synced {} UTC", summer.naive_utc()));
        state.receive(&app, Event::Synced(Ok(true), fresh, Some(profile(7))));
        assert_eq!(app.get_message(), "Last synced 2025-07-14 23:58:34");

        state.receive(
            &app,
            Event::Loaded(snapshot("previous".into()), Some(profile(7))),
        );
        assert_eq!(app.get_message(), "previous");
    }

    #[test]
    fn pending_upload_failure_or_superseded_ack_keeps_the_latest_edit() {
        let (ui, mut state, _) = session();
        let app = ui.global::<App>();
        let old = Arc::new(Edit {
            id: 10,
            user_id: 7,
            progress: 1,
            patch: None,
        });
        let latest = Arc::new((*old).clone());
        state.library.pending.insert(10, latest.clone());
        state.sending = 2;
        state.library.refresh(&app);
        state.receive(&app, Event::Uploaded(Arc::downgrade(&old), Ok(None)));
        assert!(app.get_sending());
        state.receive(
            &app,
            Event::Uploaded(Arc::downgrade(&latest), Err("offline".into())),
        );
        assert!(!app.get_sending());
        assert_eq!(app.get_pending(), 1);
        assert!(Arc::ptr_eq(&state.library.pending[&10], &latest));
    }

    #[test]
    fn switching_accounts_locks_edits_and_rejects_late_catalog_results() {
        let (ui, mut state, mut jobs) = session();
        let app = ui.global::<App>();
        state.open(&app, "catalog".into(), 0);
        app.set_catalog_query("Night".into());
        state.search(&app, 0);
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        state.close(&app, Intent::Close);
        state.receive(&app, Event::Connected(Ok(profile(8))));
        state.receive(
            &app,
            Event::Results(
                ticket,
                Ok((vec![json!({"id":4,"title":{"romaji":"Night"}})], false)),
            ),
        );
        assert_eq!(app.get_catalog().row_count(), 0);
        assert!(app.get_catalog_query().is_empty());
        assert!(!app.get_can_add() && !app.get_can_edit());
        state.open(&app, "editor".into(), 10);
        assert!(app.get_panel().is_empty());
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn editor_cannot_replace_the_catalog_status_or_cancel_retained_covers() {
        let (ui, mut state, mut jobs) = session();
        let app = ui.global::<App>();
        state.open(&app, "catalog".into(), 0);
        app.set_catalog_query("Night".into());
        state.search(&app, 0);
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        let hit = json!({"id":42,"title":{"romaji":"Night"},"mediaListEntry":null});
        state.receive(&app, Event::Results(ticket, Ok((vec![hit], false))));
        state.preview(&app, 42);
        state.close(&app, Intent::Close);
        state.open(&app, "editor".into(), 10);
        let Job::Fields(stale, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        state.close(&app, Intent::Close);
        state.open(&app, "editor".into(), 10);
        let Job::Fields(current, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        state.receive(&app, Event::Fields(stale, 10, Ok(json!({"notes":"stale"}))));
        assert!(app.get_loading_fields());
        state.receive(
            &app,
            Event::Fields(current, 10, Ok(json!({"notes":"correct"}))),
        );
        assert_eq!(app.get_draft_status(), tab_index("COMPLETED"));
        assert_eq!(app.get_draft_notes(), "correct");
        app.set_draft_notes("draft".into());
        assert!(!state.close(&app, Intent::Quit));
        assert_eq!(app.get_confirm(), "discard");
        state.answer(&app, false);
        assert_eq!(app.get_draft_notes(), "draft");
        state.close(&app, Intent::Close);
        state.answer(&app, true);
        let image = crate::fixtures::library().remove(0).0.cover_data.unwrap();
        state.receive(&app, Event::Cover(ticket, 42, image));
        state.open(&app, "catalog".into(), 0);
        assert!(app.get_selected().cover.size().width > 0);
        assert_eq!(app.get_draft_status(), tab_index("PLANNING"));
        state.add(&app, 42);
        assert!(matches!(jobs.try_recv(), Ok(Job::Add(7, _, "PLANNING"))));
        assert!(!state.close(&app, Intent::Close));
        state.receive(&app, Event::Added(Err("offline".into())));
        assert_eq!(state.library.entries.len(), 1);
        assert!(!app.get_selected().listed);
    }
}
