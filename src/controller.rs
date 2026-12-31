use crate::{
    App, LibraryState, TABS,
    catalog::{self, Catalog, Hit},
    covers,
    desktop::Windows,
    details,
    editor::{self, Editor, Intent},
    library::{Library, next_episode},
    storage::{self, AppResult, Entry},
    sync::{Failure, Profile, Status},
    tab_index,
    worker::{Event, Job, Link, LocalAction, Snapshot},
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
    profiles: Vec<storage::SavedProfile>,
    owner: Option<i64>,
    sending: usize,
    search_ticket: u64,
    editor_ticket: u64,
    closing_window: bool,
    connecting: bool,
    confirmation: Option<(LocalAction, storage::LocalData)>,
}

impl Session {
    fn new(backend: Backend) -> Self {
        Self {
            backend,
            library: Library::default(),
            catalog: Catalog::default(),
            editor: None,
            profile: None,
            profiles: vec![],
            owner: None,
            sending: 0,
            search_ticket: 0,
            editor_ticket: 0,
            closing_window: false,
            connecting: false,
            confirmation: None,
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
        app.set_library_state(if demo {
            LibraryState::Ready
        } else {
            LibraryState::Loading
        });
        // A missing profile permits offline edits only once the lookup has finished.
        app.set_restoring_account(!demo);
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
                let message = "Sync worker stopped. Restart AniTrack to retry.".into();
                if matches!(app.get_panel().as_str(), "editor" | "catalog") {
                    app.set_error(message);
                } else {
                    app.set_message(message);
                }
                false
            }
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { .. } => false,
        }
    }

    fn user(&self) -> Option<i64> {
        self.profile.as_ref().and_then(|p| p.id)
    }

    fn show_profiles(&mut self, app: &App, profiles: Vec<storage::SavedProfile>) {
        self.profiles = profiles;
        self.render_profiles(app);
    }

    fn render_profiles(&self, app: &App) {
        let current = self.profiles.iter().find(|p| Some(p.user_id) == self.owner);
        app.set_has_profile(current.is_some());
        app.set_first_sync(current.is_some_and(|p| p.last_sync.is_none()));
        let others = self
            .profiles
            .iter()
            .filter(|p| Some(p.user_id) != self.owner)
            .map(|p| {
                let mut summary = if p.titles == 0 && p.last_sync.is_none() {
                    "Not synced yet".to_owned()
                } else if p.titles == 1 {
                    "1 title".to_owned()
                } else {
                    format!("{} titles", p.titles)
                };
                if p.pending > 0 {
                    summary.push_str(&format!(" · {} pending", p.pending));
                }
                crate::ProfileRow {
                    name: p.label().into(),
                    summary: summary.into(),
                }
            })
            .collect::<Vec<_>>();
        app.set_other_profiles(others.as_slice().into());
    }

    pub fn switch_profile(&mut self, app: &App, index: i32) {
        if app.get_panel() != "account"
            || app.get_switching()
            || !app.get_signin_stage().is_empty()
            || app.get_busy()
            || app.get_editing_id() != 0
            || self.sending != 0
        {
            return;
        }
        let Some(target) = self
            .profiles
            .iter()
            .filter(|p| Some(p.user_id) != self.owner)
            .nth(index as usize)
        else {
            return;
        };
        if self.send(app, Job::Switch(target.user_id)) {
            app.set_token(Default::default());
            app.set_client_id(Default::default());
            app.set_error(Default::default());
            app.set_busy(true);
            app.set_restoring_account(true);
            self.permissions(app);
        }
    }

    fn permissions(&self, app: &App) {
        let editable = can_edit(self.owner, self.user());
        app.set_connected(self.profile.is_some());
        app.set_can_edit(editable && !app.get_busy());
        app.set_can_add(
            editable && self.user().is_some() && !app.get_busy() && !app.get_needs_reconnect(),
        );
        app.set_sending(self.sending > 0);
        let name = self
            .profile
            .as_ref()
            .and_then(|p| p.name.clone())
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| Some(p.user_id) == self.owner)
                    .map(|p| p.label())
            })
            .or_else(|| self.user().map(|id| format!("AniList · ID {id}")))
            .unwrap_or_else(|| "AniList account".into());
        app.set_account_name(name.into());
    }

    fn account(&mut self, windows: &Windows, profile: Option<Profile>) {
        if profile != self.profile {
            let previous = self.user();
            self.profile = profile;
            windows.main().set_avatar(Default::default());
            // A renamed account or new avatar still owns the same search.
            if previous.is_some() && self.user() == previous {
                return;
            }
            self.reset_catalog(windows);
        }
    }

    fn reset_catalog(&mut self, windows: &Windows) {
        self.search_ticket += 1;
        self.editor_ticket += 1;
        self.catalog = Catalog::default();
        let app = windows.find();
        app.set_error(Default::default());
        app.set_selected(Default::default());
        app.set_catalog_query(Default::default());
        app.set_catalog(Default::default());
        app.set_catalog_feedback(Default::default());
        app.set_searching(false);
        app.set_previewing(false);
        app.set_has_more(false);
        app.set_page(1);
    }

    fn load_library(&mut self, windows: &Windows, snapshot: AppResult<Snapshot>) {
        let app = &windows.main();
        if app.get_signin_enabled()
            && app.get_signin_stage() != "saving"
            && !snapshot.as_ref().is_ok_and(|s| s.owner == self.owner)
        {
            app.invoke_cancel_signin();
        }
        match snapshot {
            Ok(snapshot) => {
                if self.owner != snapshot.owner
                    && (self.owner.is_some() || app.get_panel() == "account")
                {
                    app.set_query(Default::default());
                    app.set_selected(Default::default());
                    app.set_full(false);
                    app.set_needs_reconnect(false);
                    app.set_avatar(Default::default());
                    self.profile = None;
                    self.reset_catalog(windows);
                    windows.editor().set_selected(Default::default());
                    windows.editor().set_draft_notes(Default::default());
                }
                self.owner = snapshot.owner;
                self.render_profiles(app);
                self.library = Library::default();
                self.library.entries = snapshot.entries.into_iter().map(Rc::new).collect();
                self.library.pending = snapshot
                    .pending
                    .into_iter()
                    .map(|edit| (edit.id, Arc::new(edit)))
                    .collect();
                self.library.connect(app);
                app.set_library_state(LibraryState::Ready);
                app.set_message(last_sync_message(snapshot.last_sync.as_deref()));
            }
            Err(_) => {
                self.owner = None;
                if app.get_library_ready() {
                    app.set_message(
                        "Could not read the cached library. Check local storage.".into(),
                    );
                } else {
                    app.set_library_state(LibraryState::Failed);
                    app.set_message(Default::default());
                }
            }
        }
    }

    fn restore_account(&mut self, windows: &Windows, profile: Option<Profile>) {
        let app = &windows.main();
        self.account(windows, profile);
        app.set_restoring_account(false);
        app.set_busy(app.get_managing_data());
        self.permissions(app);
        self.refresh_catalog(windows);
    }

    pub fn inspect(&mut self, app: &App, action: LocalAction) {
        if app.get_panel() != "account"
            || app.get_busy()
            || app.get_switching()
            || !app.get_signin_stage().is_empty()
            || app.get_editing_id() != 0
            || self.sending > 0
            || (action == LocalAction::Remove && !app.get_has_profile())
            || (action == LocalAction::Disconnect && self.profile.is_none())
        {
            return;
        }
        if self.send(app, Job::Inspect(action)) {
            app.set_error(Default::default());
            app.set_managing_data(true);
            app.set_busy(true);
            self.permissions(app);
        }
    }

    fn end_management(&self, app: &App) {
        app.set_managing_data(false);
        app.set_busy(false);
        self.permissions(app);
    }

    pub fn answer_local(&mut self, app: &App, yes: bool) {
        let Some((action, data)) = self.confirmation.take() else {
            return;
        };
        app.set_confirm(Default::default());
        if !yes || !self.send(app, Job::ApplyLocal(action, data)) {
            self.end_management(app);
        }
    }

    fn local_result(&mut self, windows: &Windows, action: LocalAction, result: AppResult<()>) {
        let app = &windows.main();
        match (action, result) {
            (LocalAction::Disconnect, Ok(())) => {
                self.account(windows, None);
                app.set_needs_reconnect(false);
                app.set_full(false);
                app.set_message("Disconnected. Saved login removed from this computer.".into());
            }
            (LocalAction::Remove, Ok(())) => {
                app.set_needs_reconnect(false);
                app.set_message("Profile removed from this computer.".into());
            }
            (LocalAction::Remove, Err(_)) => app.set_error(
                "Could not finish removing the profile. Check the saved login and retry.".into(),
            ),
            (LocalAction::Clear, Ok(())) => {
                if !app.get_has_profile() {
                    self.owner = None;
                }
                self.library = Library::default();
                app.set_query(Default::default());
                app.set_selected(Default::default());
                self.library.connect(app);
                app.set_library_state(LibraryState::Ready);
                windows.editor().set_selected(Default::default());
                windows.editor().set_draft_notes(Default::default());
                self.reset_catalog(windows);
                app.set_message("Local data cleared. Your AniList library is unchanged.".into());
            }
            (LocalAction::Disconnect, Err(_)) => app.set_error(
                "Could not remove the saved login. Check your credential store and try again."
                    .into(),
            ),
            (LocalAction::Clear, Err(_)) => app
                .set_error("Could not clear local data. Check pending edits and try again.".into()),
        }
        self.end_management(app);
    }

    pub fn signin_owner(&self) -> Option<i64> {
        self.owner
    }

    pub fn confirm_signin(&mut self, app: &App, job: Job) -> bool {
        if app.get_panel() != "account"
            || app.get_signin_stage() != "confirm"
            || app.get_busy()
            || app.get_editing_id() != 0
            || self.sending > 0
            || !matches!(&job, Job::ConfirmSignin(_, owner, _, _) if *owner == self.owner)
            || !self.send(app, job)
        {
            return false;
        }
        app.set_signin_stage("saving".into());
        self.connecting = true;
        app.set_busy(true);
        self.permissions(app);
        true
    }

    pub fn connect(&mut self, app: &App) {
        if app.get_panel() != "account"
            || !app.get_signin_stage().is_empty()
            || app.get_busy()
            || app.get_editing_id() != 0
            || self.sending > 0
        {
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
        self.send(app, Job::Browser(Link::Authorize(id.to_string())));
    }

    pub fn sync(&self, app: &App) {
        if app.get_busy()
            || !app.get_signin_stage().is_empty()
            || app.get_editing_id() != 0
            || self.sending > 0
            || app.get_needs_reconnect()
            || self.profile.is_none()
            || !matches!(app.get_panel().as_str(), "" | "account")
        {
            return;
        }
        if self.send(app, Job::Sync(app.get_full())) {
            app.set_busy(true);
            app.set_error(Default::default());
            // Profile metadata can arrive before the list. Keep the scene until Synced.
            app.set_show_train(
                app.get_library_ready() && app.get_first_sync() && app.get_title_count() == 0,
            );
            app.set_message("Syncing your list…".into());
            self.permissions(app);
        }
    }

    // Only call for the current account and active request. A rejected candidate
    // token or a late search from another user must not invalidate this session.
    fn request_failure<T>(&self, app: &App, result: &AppResult<T>) -> Option<Failure> {
        let failure = *result.as_ref().err()?.downcast_ref::<Failure>()?;
        if failure.requires_login() && app.get_connected() {
            app.set_needs_reconnect(true);
            self.permissions(app);
            app.set_message(failure.to_string().into());
        }
        Some(failure)
    }

    fn library_failure<T>(&self, app: &App, result: &AppResult<T>) -> bool {
        let Some(failure) = self.request_failure(app, result) else {
            return false;
        };
        if !app.get_needs_reconnect() {
            app.set_message(failure.to_string().into());
        }
        true
    }

    pub fn receive(&mut self, windows: &Windows, event: Event) {
        let app = &windows.main();
        let find = &windows.find();
        let editor = &windows.editor();
        match event {
            Event::Inspected(action, data) if app.get_managing_data() => match data {
                Ok(data) => {
                    self.confirmation = Some((action, data));
                    let mut prompt = crate::dialog::local_data(action, data);
                    if action == LocalAction::Remove {
                        prompt.title = format!("Remove {}?", app.get_account_name());
                    }
                    prompt.show(app, "local");
                }
                Err(_) => {
                    app.set_error("Could not check pending edits. Nothing was removed.".into());
                    self.end_management(app);
                }
            },
            Event::LocalResult(action, result) if app.get_managing_data() => {
                self.local_result(windows, action, result);
            }
            Event::Profiles(profiles) => {
                self.show_profiles(app, profiles);
                self.permissions(app);
            }
            Event::SwitchFailed => {
                app.set_busy(false);
                app.set_restoring_account(false);
                app.set_error("Could not open this profile. Try again.".into());
                self.permissions(app);
            }
            Event::LibraryLoaded(snapshot) => self.load_library(windows, snapshot),
            Event::AccountRestored(profile) => self.restore_account(windows, profile),
            Event::Status(status) if !self.connecting => match status {
                Status::Message(text) => app.set_message(text.into()),
                Status::Progress { done, total, unit } => {
                    let suffix = if total == 1 { "" } else { "s" };
                    app.set_sync_count(format!("{done} of {total} {unit}{suffix}").into());
                    app.set_sync_fraction(done as f32 / total as f32);
                }
            },
            Event::Connected(result) => {
                let browser = app.get_signin_stage() == "saving";
                if browser {
                    let switching = app.get_switching();
                    app.invoke_cancel_signin();
                    app.set_switching(switching);
                }
                self.connecting = false;
                app.set_busy(false);
                match result {
                    Ok(profile) => {
                        app.set_needs_reconnect(false);
                        self.account(windows, Some(profile));
                        app.set_switching(false);
                        app.set_manual_signin(false);
                        app.set_full(false);
                        app.set_client_id(Default::default());
                        if app.get_first_sync() || !app.get_has_profile() {
                            app.set_message(
                                "Connected. Select Sync list to load your library.".into(),
                            );
                        }
                        self.avatar(app);
                    }
                    Err(error) => {
                        // Rejecting a new token does not invalidate the current account.
                        let message = match error.downcast_ref::<Failure>() {
                            Some(failure @ Failure::DiscoveryIncomplete) => failure.to_string(),
                            _ if browser => "Couldn’t save this sign-in. Check the active profile and credential store, then retry.".to_owned(),
                            Some(Failure::Unauthorized) => "AniList rejected this token. Authorize again and paste the new token.".to_owned(),
                            Some(failure) => failure.to_string(),
                            None => "Could not connect. Check the token and credential store.".to_owned(),
                        };
                        app.set_error(message.into());
                    }
                }
                self.permissions(app);
            }
            Event::Synced(result, snapshot, profile) => {
                app.set_show_train(false);
                app.set_sync_count(Default::default());
                app.set_sync_fraction(0.0);
                self.load_library(windows, snapshot);
                self.restore_account(windows, profile);
                if !self.library_failure(app, &result) {
                    match result {
                        Ok(_) => app.set_full(false),
                        Err(error) if error.to_string().starts_with("Dates conflict") => app
                            .set_message(
                                "Dates conflict. Correct the pending dates, then sync again."
                                    .into(),
                            ),
                        Err(_) => app
                            .set_message("Sync failed. Your saved list is still available.".into()),
                    }
                }
            }
            Event::Uploaded(edit, result) => {
                self.sending -= 1;
                self.permissions(app);
                self.library_failure(app, &result);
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
                    self.refresh_entry(windows, edit.id);
                }
            }
            Event::Fields(ticket, id, result)
                if self.editor_ticket == ticket
                    && editor.get_panel() == "editor"
                    && editor.get_selected().id == id =>
            {
                if let Ok(data) = &result
                    && app.get_panel() == "details"
                    && app.get_selected().id == id
                {
                    // Older caches only acquire personal fields on the first edit.
                    let mut row = app.get_selected();
                    details::personal(&mut row, data);
                    app.set_selected(row);
                }
                let failure = self.request_failure(app, &result);
                self.fields(editor, id, result);
                if let Some(failure) = failure {
                    editor.set_error(failure.guidance().into());
                }
            }
            Event::Results(ticket, result) if self.search_ticket == ticket => {
                let failure = self.request_failure(app, &result);
                self.results(find, result);
                if let Some(failure) = failure {
                    find.set_error(failure.guidance().into());
                }
            }
            Event::Cover(ticket, id, data) if self.search_ticket == ticket => {
                self.catalog.cover(find, id, data)
            }
            Event::Added(result) if find.get_busy() => self.added(windows, result),
            Event::Deleted(id, result) if editor.get_busy() && editor.get_selected().id == id => {
                self.deleted(windows, id, result)
            }
            Event::Avatar(url, data)
                if self.profile.as_ref().and_then(|p| p.avatar_url.as_ref()) == Some(&url) =>
            {
                app.set_avatar(covers::image(&data).unwrap_or_default());
            }
            Event::BrowserFailed(Link::Authorize(_) | Link::Developer | Link::Privacy)
                if app.get_panel() == "account" =>
            {
                app.set_error("Could not open your browser.".into())
            }
            Event::BrowserFailed(Link::Anime(id))
                if find.get_panel() == "catalog"
                    && find.get_previewing()
                    && find.get_selected().id == id =>
            {
                find.set_error("Could not open your browser.".into())
            }
            _ => {}
        }
    }

    fn avatar(&self, app: &App) {
        if let Some(url) = self.profile.as_ref().and_then(|p| p.avatar_url.clone()) {
            self.send(app, Job::Avatar(url));
        }
    }

    fn select(&mut self, app: &App, id: i32, personal: bool) -> bool {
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
                Backend::Live(_) => storage::editor_data(self.owner.unwrap_or_default(), id)
                    .ok()
                    .flatten()
                    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok()),
                #[cfg(any(test, feature = "demo"))]
                Backend::Demo { db, .. } => db.fields(id).ok(),
            }
            .unwrap_or_default();
            details::personal(&mut row, &data);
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
            "details" if app.get_can_view_details() && self.select(app, id, true) => {}
            "editor" if app.get_can_edit() && self.sending == 0 && self.select(app, id, false) => {
                app.set_panel(panel);
                self.load_fields(app);
                return;
            }
            "account" if !app.get_busy() => self.avatar(app),
            "catalog" if !app.get_busy() && self.sending == 0 => {
                app.set_catalog_feedback(Default::default());
                self.update_catalog(app);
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
                    app.set_fields_unavailable(true);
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
        if (app.get_signin_enabled() || app.get_signin_trial()) && app.get_panel() == "account" {
            app.invoke_cancel_signin();
            app.invoke_reset_signin();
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
        app.set_panel(Default::default());
        app.set_error(Default::default());
        app.set_token(Default::default());
        app.set_client_id(Default::default());
        app.set_switching(false);
    }

    pub fn close(&mut self, app: &App, intent: Intent) -> bool {
        if app.get_managing_data() || !app.get_confirm().is_empty() {
            return false;
        }
        if (self.connecting && (intent == Intent::Quit || app.get_panel() == "account"))
            || (app.get_busy() && matches!(app.get_panel().as_str(), "catalog" | "editor"))
        {
            return false;
        }
        if app.get_panel() != "editor" {
            self.dismiss(app);
            return true;
        }
        if intent == Intent::Delete
            && (self.editor.is_none() || !app.get_can_add() || app.get_library_busy())
        {
            return false;
        }
        let dirty = self.editor.as_ref().is_some_and(|e| e.dirty(app));
        if let Some(prompt) = editor::confirmation(intent, &app.get_selected().title, dirty) {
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

    // Return true only when the owner confirmed a pending quit.
    pub fn answer(&mut self, windows: &Windows, yes: bool) -> bool {
        let app = &windows.editor();
        let kind = app.get_confirm();
        let quit = std::mem::take(&mut self.closing_window);
        app.set_confirm(Default::default());
        if !yes {
            return false;
        }
        match kind.as_str() {
            "delete"
                if self.editor.is_some() && app.get_can_add() && !windows.main().get_busy() =>
            {
                let Some(user) = self.user() else {
                    return false;
                };
                let id = app.get_selected().id;
                match &mut self.backend {
                    Backend::Live(_) => {
                        if self.send(app, Job::Delete(user, id)) {
                            self.set_mutation_busy(windows, app, true);
                        }
                    }
                    #[cfg(any(test, feature = "demo"))]
                    Backend::Demo { db, .. } => {
                        let result = db.remove(id);
                        self.deleted(windows, id, result);
                    }
                }
            }
            "discard" => {
                self.dismiss(app);
                return quit;
            }
            _ => {}
        }
        false
    }

    fn set_mutation_busy(&self, windows: &Windows, child: &App, busy: bool) {
        let main = windows.main();
        main.set_busy(busy);
        child.set_busy(busy);
        self.permissions(&main);
    }

    fn mutation_failure<T>(
        &self,
        app: &App,
        result: &AppResult<T>,
        action: &str,
    ) -> slint::SharedString {
        let reason = self
            .request_failure(app, result)
            .map(|failure| format!(" {}", failure.guidance()))
            .unwrap_or_default();
        format!("Could not confirm {action}.{reason} Sync your list to check before trying again.")
            .into()
    }

    fn deleted(&mut self, windows: &Windows, id: i32, result: AppResult<()>) {
        let app = &windows.editor();
        self.set_mutation_busy(windows, app, false);
        if result.is_err() {
            app.set_error(self.mutation_failure(&windows.main(), &result, "deletion"));
            return;
        }
        self.library.entries.retain(|e| e.id != id);
        self.library.pending.remove(&id);
        self.library.covers.remove(id);
        self.dismiss(app);
        self.refresh_entry(windows, id);
        windows.main().set_message("Entry removed".into());
    }

    pub fn step(&mut self, windows: &Windows, id: i32, delta: i32) {
        let app = &windows.main();
        if !app.get_panel().is_empty()
            || !app.get_can_edit()
            || app.get_busy()
            || app.get_editing_id() == id
        {
            return;
        }
        let Some(entry) = self.library.entry(id).cloned() else {
            return;
        };
        let Some(progress) = next_episode(entry.progress, entry.episodes, delta) else {
            return;
        };
        let changes = Map::from_iter([("progress".into(), progress.into())]);
        if let Err(error) = self.submit(windows, &entry, changes) {
            app.set_message(error.to_string().into());
        }
    }

    pub fn save(&mut self, windows: &Windows) {
        let app = &windows.editor();
        if app.get_busy()
            || app.get_library_busy()
            || !app.get_confirm().is_empty()
            || !app.get_can_edit()
        {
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
            .and_then(|changes| self.submit(windows, &entry, changes));
        match result {
            Ok(()) => self.dismiss(app),
            Err(error) => app.set_error(error.to_string().into()),
        }
    }

    fn submit(
        &mut self,
        windows: &Windows,
        entry: &Entry,
        changes: Map<String, Value>,
    ) -> AppResult<()> {
        let app = &windows.main();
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
            windows.reveal_title(&status, &title);
        }
        if matches!(self.backend, Backend::Live(_)) {
            let edit = Arc::new(edit);
            self.library.pending.insert(edit.id, edit.clone());
            if !app.get_needs_reconnect()
                && self.user() == Some(owner)
                && self.send(app, Job::Upload(Arc::downgrade(&edit)))
            {
                self.sending += 1;
                self.permissions(app);
            }
        }
        self.refresh_entry(windows, entry.id);
        Ok(())
    }

    fn refresh_entry(&mut self, windows: &Windows, id: i32) {
        let app = &windows.main();
        self.library.refresh(app);
        if app.get_panel() == "details"
            && app.get_selected().id == id
            && !self.select(app, id, true)
        {
            self.dismiss(app);
        }
        // A hidden window can defer progress changes until it reopens.
        if windows.find().get_panel() == "catalog" || self.library.entry(id).is_none() {
            self.refresh_catalog(windows);
        }
    }

    fn refresh_catalog(&mut self, windows: &Windows) {
        // Imports and deletions must reconcile retained remote hits even
        // while Find is hidden. Otherwise a deleted hit can stay listed.
        if !self.catalog.hits.is_empty() {
            self.update_catalog(&windows.find());
        }
    }

    fn update_catalog(&mut self, app: &App) {
        let known = if can_edit(self.owner, self.user()) {
            catalog::membership(&self.library.entries)
        } else {
            Default::default()
        };
        self.catalog.update(app, known);
    }

    pub fn search(&mut self, app: &App, delta: i32) {
        if app.get_panel() != "catalog"
            || app.get_busy()
            || app.get_library_busy()
            || app.get_searching()
        {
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
        self.catalog.hits.clear();
        self.update_catalog(app);
        match &self.backend {
            Backend::Live(_) => {
                let user = self.user().filter(|_| !app.get_needs_reconnect());
                if self.send(
                    app,
                    Job::Search(self.search_ticket, user, term, page as u32),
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

    pub fn add(&mut self, windows: &Windows, id: i32) {
        let app = &windows.find();
        if !app.get_can_add()
            || app.get_library_busy()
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
                    self.set_mutation_busy(windows, app, true);
                }
            }
            #[cfg(any(test, feature = "demo"))]
            Backend::Demo { db, entries } => {
                if let Some((entry, fields)) = entries.iter().find(|(e, _)| e.id == id) {
                    let mut entry = entry.clone();
                    entry.status = status.into();
                    let result = db.insert(&entry, fields).map(|_| entry);
                    self.added(windows, result);
                }
            }
        }
    }

    fn added(&mut self, windows: &Windows, result: AppResult<Entry>) {
        let app = &windows.find();
        self.set_mutation_busy(windows, app, false);
        let Ok(entry) = result else {
            app.set_error(self.mutation_failure(&windows.main(), &result, "addition"));
            return;
        };
        self.library.entries.push(Rc::new(entry));
        self.library
            .entries
            .sort_by_cached_key(|e| e.title.to_ascii_lowercase());
        self.library.refresh(&windows.main());
        self.update_catalog(app);
        app.set_catalog_feedback("Added to your list.".into());
    }

    pub fn view(&mut self, windows: &Windows, id: i32) -> bool {
        let app = &windows.find();
        let main = &windows.main();
        if app.get_panel() != "catalog"
            || app.get_busy()
            || main.get_busy()
            || !main.get_panel().is_empty()
            || !self.catalog.known.contains_key(&i64::from(id))
        {
            return false;
        }
        if let Some(entry) = self.library.entries.iter().find(|entry| {
            serde_json::from_str::<Value>(&entry.details).is_ok_and(|media| media["id"] == id)
        }) {
            windows.reveal_title(&entry.status, &entry.title);
            self.dismiss(app);
            self.library.refresh(main);
            return true;
        }
        false
    }
}

fn can_edit(owner: Option<i64>, user: Option<i64>) -> bool {
    owner.is_some_and(|id| id > 0) && user.is_none_or(|id| Some(id) == owner)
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
    use crate::{
        AppWindow,
        desktop::{Desktop, View},
        storage::Edit,
    };
    use serde_json::json;
    use slint::{ComponentHandle, Model, platform::WindowEvent};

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
        Rc<Desktop>,
        tokio::sync::mpsc::UnboundedReceiver<Job>,
    ) {
        crate::headless::setup_controller_test();
        let (send, jobs) = tokio::sync::mpsc::unbounded_channel();
        let (ui, state) = Desktop::build(Session::live(send)).unwrap();
        ui.set_offscreen(true);
        ui.show().unwrap();
        state.receive(Event::LibraryLoaded(Ok(snapshot(40))));
        state.receive(Event::AccountRestored(Some(profile(7))));
        (ui, state, jobs)
    }

    fn snapshot(media_id: i64) -> Snapshot {
        Snapshot {
            entries: vec![Entry {
                id: 10,
                status: "COMPLETED".into(),
                title: "Morning".into(),
                progress: 1,
                episodes: Some(1),
                cover_url: None,
                cover_data: None,
                details: json!({"id":media_id,"title":{"romaji":"Morning"}}).to_string(),
            }],
            owner: Some(7),
            pending: vec![],
            last_sync: None,
        }
    }

    fn preview_remote(
        ui: &AppWindow,
        desktop: &Rc<Desktop>,
        jobs: &mut tokio::sync::mpsc::UnboundedReceiver<Job>,
    ) -> crate::PanelWindow {
        ui.global::<App>().invoke_open("catalog".into(), 0);
        let find = desktop.child(View::Find).unwrap();
        let search = find.global::<App>();
        search.set_catalog_query("Night".into());
        search.invoke_search_catalog();
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        let hit =
            json!({"id":42,"title":{"romaji":"Night"},"mediaListEntry":{"status":"COMPLETED"}});
        desktop.receive(Event::Results(ticket, Ok((vec![hit], false))));
        search.invoke_preview(42);
        assert!(search.get_selected().listed && !search.get_selected().local);
        find
    }

    #[test]
    fn browser_signin_requires_a_restart_after_failed_credential_discovery() {
        let (ui, desktop, _jobs) = session();
        let app = ui.global::<App>();
        app.invoke_open("account".into(), 0);
        app.set_signin_stage("saving".into());
        // A fresh in-memory database has no discovery result. Confirmation
        // must stop before accessing the OS credential store.
        assert_eq!(storage::legacy_slot().unwrap(), None);
        let error = crate::sync::sample_signin(Profile {
            name: Some("Summer Letters".into()),
            ..profile(8)
        })
        .confirm(Some(7), || true)
        .err()
        .unwrap();
        desktop.receive(Event::Connected(Err(error)));
        assert!(app.get_error().contains("restart AniTrack"));
        assert_eq!(desktop.signin_owner(), Some(7));
    }

    #[test]
    fn same_account_sync_keeps_search_and_refreshes_the_preview() {
        let (ui, desktop, mut jobs) = session();
        let app = ui.global::<App>();
        let find = preview_remote(&ui, &desktop, &mut jobs);
        let search = find.global::<App>();
        app.invoke_sync_list();
        assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
        let renamed = Profile {
            name: Some("Renamed".into()),
            ..profile(7)
        };
        desktop.receive(Event::Synced(Ok(true), Ok(snapshot(42)), Some(renamed)));
        assert_eq!(app.get_account_name(), "Renamed");
        assert_eq!(search.get_catalog_query(), "Night");
        assert!(search.get_previewing() && search.get_selected().local);
    }

    #[test]
    fn hidden_search_tracks_import_then_deletion_of_a_remote_entry() {
        let (ui, desktop, mut jobs) = session();
        let app = ui.global::<App>();
        let find = preview_remote(&ui, &desktop, &mut jobs);
        let search = find.global::<App>();
        search.invoke_close();
        app.invoke_sync_list();
        assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
        desktop.receive(Event::Synced(Ok(true), Ok(snapshot(42)), Some(profile(7))));
        app.invoke_open("editor".into(), 10);
        let Job::Fields(ticket, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        desktop.receive(Event::Fields(ticket, 10, Ok(json!({}))));
        desktop
            .child(View::Editor)
            .unwrap()
            .global::<App>()
            .invoke_remove();
        desktop
            .child(View::Prompt)
            .unwrap()
            .global::<App>()
            .invoke_answer(true);
        assert!(matches!(jobs.try_recv(), Ok(Job::Delete(7, 10))));
        desktop.receive(Event::Deleted(10, Ok(())));
        app.invoke_open("catalog".into(), 0);
        assert!(search.get_previewing());
        assert!(!search.get_selected().listed);
    }

    #[test]
    fn arriving_editor_fields_also_fill_the_open_details_drawer() {
        let (ui, desktop, mut jobs) = session();
        let app = ui.global::<App>();
        app.invoke_open("editor".into(), 10);
        let Job::Fields(ticket, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        app.invoke_open("details".into(), 10);
        assert!(app.get_selected().notes.is_empty());
        desktop.receive(Event::Fields(
            ticket,
            10,
            Ok(json!({"notes":"New note","scoreRaw":85})),
        ));
        assert_eq!(app.get_selected().notes, "New note");
        assert_eq!(app.get_selected().score, "8.5");
    }

    #[test]
    fn worker_errors_reach_the_window_that_requested_the_job() {
        let (ui, desktop, jobs) = session();
        drop(jobs);
        let app = ui.global::<App>();
        app.invoke_open("catalog".into(), 0);
        let find = desktop.child(View::Find).unwrap();
        let search = find.global::<App>();
        search.set_catalog_query("Night".into());
        search.invoke_search_catalog();
        assert!(!search.get_searching() && search.get_error().contains("Restart"));
        app.invoke_open("editor".into(), 10);
        let editor = desktop.child(View::Editor).unwrap();
        let draft = editor.global::<App>();
        assert!(draft.get_fields_unavailable() && draft.get_error().contains("Restart"));
    }

    #[test]
    fn a_late_browser_failure_does_not_cover_a_new_search() {
        let (ui, desktop, mut jobs) = session();
        let find = preview_remote(&ui, &desktop, &mut jobs);
        let search = find.global::<App>();
        search.invoke_visit(42);
        assert!(matches!(jobs.try_recv(), Ok(Job::Browser(Link::Anime(42)))));
        search.set_catalog_query("Dawn".into());
        search.invoke_search_catalog();
        desktop.receive(Event::BrowserFailed(Link::Anime(42)));
        assert!(search.get_searching() && search.get_error().is_empty());
    }

    #[test]
    fn last_sync_uses_local_time_at_startup_and_after_sync() {
        use chrono::{Local, TimeZone};

        let (ui, state, _) = session();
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
        state.receive(Event::LibraryLoaded(cached));
        state.receive(Event::AccountRestored(Some(profile(7))));
        assert_eq!(app.get_message(), "Last synced 2025-01-15 00:15:12");

        let fresh = snapshot(format!("Last synced {} UTC", summer.naive_utc()));
        state.receive(Event::Synced(Ok(true), fresh, Some(profile(7))));
        assert_eq!(app.get_message(), "Last synced 2025-07-14 23:58:34");

        state.receive(Event::LibraryLoaded(snapshot("previous".into())));
        state.receive(Event::AccountRestored(Some(profile(7))));
        assert_eq!(app.get_message(), "previous");
    }

    #[test]
    fn pending_upload_failure_or_superseded_ack_keeps_the_latest_edit() {
        crate::headless::setup_controller_test();
        let windows = Windows::new().unwrap();
        let app = windows.main();
        let (send, _) = tokio::sync::mpsc::unbounded_channel();
        let mut state = Session::live(send);
        state.init(&app);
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
        state.receive(&windows, Event::Uploaded(Arc::downgrade(&old), Ok(None)));
        assert!(app.get_sending());
        state.receive(
            &windows,
            Event::Uploaded(Arc::downgrade(&latest), Err("offline".into())),
        );
        assert!(!app.get_sending());
        assert_eq!(app.get_pending(), 1);
        assert!(Arc::ptr_eq(&state.library.pending[&10], &latest));
    }

    #[test]
    fn disconnect_keeps_cached_rows_and_edits_even_after_a_failed_attempt() {
        let (ui, desktop, mut jobs) = session();
        let main = ui.global::<App>();
        let mut saved = snapshot(40);
        saved.pending.push(Edit {
            user_id: 7,
            id: 10,
            progress: 1,
            patch: None,
        });
        desktop.receive(Event::LibraryLoaded(Ok(saved)));
        main.invoke_select_tab(tab_index("COMPLETED"));
        main.invoke_open("account".into(), 0);
        let counts = storage::LocalData {
            edits: 1,
            accounts: 1,
        };
        for success in [false, true] {
            main.invoke_disconnect();
            assert!(matches!(
                jobs.try_recv(),
                Ok(Job::Inspect(LocalAction::Disconnect))
            ));
            desktop.receive(Event::Inspected(LocalAction::Disconnect, Ok(counts)));
            let prompt = desktop.child(View::Prompt).unwrap();
            prompt.global::<App>().invoke_answer(true);
            assert!(matches!(
                jobs.try_recv(),
                Ok(Job::ApplyLocal(LocalAction::Disconnect, _))
            ));
            desktop.receive(Event::LocalResult(
                LocalAction::Disconnect,
                if success {
                    Ok(())
                } else {
                    Err("private error".into())
                },
            ));
            assert_eq!(main.get_error().is_empty(), success);
            assert_eq!(main.get_connected(), !success);
            assert_eq!(main.get_rows().row_count(), 1);
            assert_eq!(main.get_pending(), 1);
            assert!(main.get_can_edit() && jobs.try_recv().is_err());
        }
        main.invoke_clear_local();
        assert!(matches!(
            jobs.try_recv(),
            Ok(Job::Inspect(LocalAction::Clear))
        ));
        desktop.receive(Event::Inspected(LocalAction::Clear, Ok(counts)));
        desktop
            .child(View::Prompt)
            .unwrap()
            .global::<App>()
            .invoke_answer(true);
        assert!(matches!(
            jobs.try_recv(),
            Ok(Job::ApplyLocal(LocalAction::Clear, _))
        ));
        desktop.receive(Event::LocalResult(LocalAction::Clear, Ok(())));
        assert_eq!(main.get_rows().row_count(), 0);
        assert_eq!(main.get_pending(), 0);
        assert!(!main.get_connected() && !main.get_can_edit() && jobs.try_recv().is_err());
    }

    #[test]
    fn rejected_upload_keeps_the_edit_for_its_verified_owner() {
        crate::headless::setup_controller_test();
        let windows = Windows::new().unwrap();
        let app = windows.main();
        let (send, mut jobs) = tokio::sync::mpsc::unbounded_channel();
        let mut state = Session::live(send);
        state.init(&app);
        state.receive(&windows, Event::LibraryLoaded(Ok(snapshot(40))));
        state.receive(&windows, Event::AccountRestored(Some(profile(7))));
        let edit = Arc::new(Edit {
            id: 10,
            user_id: 7,
            progress: 1,
            patch: None,
        });
        state.library.pending.insert(10, edit.clone());
        state.sending = 1;
        state.library.refresh(&app);
        state.receive(
            &windows,
            Event::Uploaded(Arc::downgrade(&edit), Err(Failure::Unauthorized.into())),
        );
        assert!(app.get_needs_reconnect() && app.get_can_edit());
        assert_eq!(app.get_pending(), 1);
        state.sync(&app);
        assert!(jobs.try_recv().is_err());
        state.receive(&windows, Event::Connected(Ok(profile(8))));
        assert!(!app.get_can_edit() && !app.get_can_add());
        assert_eq!(app.get_library_notice(), "Saved locally · 1 pending.");
        state.receive(&windows, Event::Connected(Ok(profile(7))));
        assert!(app.get_can_sync() && app.get_can_edit());
        assert!(app.get_library_notice().contains("Sync list to retry"));
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn catalog_access_failure_offers_reconnection_without_discarding_the_library() {
        let (ui, desktop, mut jobs) = session();
        let main = ui.global::<App>();
        main.invoke_open("catalog".into(), 0);
        let find = desktop.child(View::Find).unwrap();
        let search = find.global::<App>();
        search.set_catalog_query("Night".into());
        search.invoke_search_catalog();
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        let previous = main.get_message();
        desktop.receive(Event::Results(ticket, Err(Failure::Timeout.into())));
        assert!(search.get_error().contains("timed out"));
        assert_eq!(main.get_message(), previous);
        search.invoke_search_catalog();
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        desktop.receive(Event::Results(ticket, Err(Failure::Unauthorized.into())));
        assert!(search.get_error().contains("Reconnect"));
        assert!(main.get_needs_reconnect() && main.get_can_edit());
        assert!(!main.get_can_add());
        search.invoke_search_catalog();
        assert!(matches!(jobs.try_recv(), Ok(Job::Search(_, None, _, 1))));
    }

    #[test]
    fn switching_accounts_locks_edits_and_rejects_late_catalog_results() {
        let (ui, desktop, mut jobs) = session();
        let app = ui.global::<App>();
        app.invoke_open("catalog".into(), 0);
        let find = desktop.child(View::Find).unwrap();
        let search = find.global::<App>();
        search.set_catalog_query("Night".into());
        search.invoke_search_catalog();
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        app.invoke_open("account".into(), 0);
        app.set_token("test-only".into());
        app.invoke_connect_account();
        assert!(matches!(jobs.try_recv(), Ok(Job::Connect(_))));
        desktop.receive(Event::Connected(Ok(profile(8))));
        desktop.receive(Event::Results(
            ticket,
            Ok((vec![json!({"id":4,"title":{"romaji":"Night"}})], false)),
        ));
        assert_eq!(search.get_catalog().row_count(), 0);
        assert!(search.get_catalog_query().is_empty());
        assert!(!app.get_can_add() && !app.get_can_edit());
        app.invoke_close();
        app.invoke_open("editor".into(), 10);
        assert!(desktop.child(View::Editor).is_none());
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn editor_cannot_replace_the_catalog_status_or_cancel_retained_covers() {
        let (ui, desktop, mut jobs) = session();
        let app = ui.global::<App>();
        app.invoke_open("catalog".into(), 0);
        let find = desktop.child(View::Find).unwrap();
        let search = find.global::<App>();
        search.set_catalog_query("Night".into());
        search.invoke_search_catalog();
        let Job::Search(ticket, Some(7), _, 1) = jobs.try_recv().unwrap() else {
            panic!()
        };
        let hit = json!({"id":42,"title":{"romaji":"Night"},"mediaListEntry":null});
        desktop.receive(Event::Results(ticket, Ok((vec![hit], false))));
        search.invoke_preview(42);
        search.invoke_close();
        app.invoke_open("editor".into(), 10);
        let Job::Fields(stale, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        desktop
            .child(View::Editor)
            .unwrap()
            .global::<App>()
            .invoke_close();
        app.invoke_open("editor".into(), 10);
        let editor = desktop.child(View::Editor).unwrap();
        let draft = editor.global::<App>();
        let Job::Fields(current, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        desktop.receive(Event::Fields(stale, 10, Ok(json!({"notes":"stale"}))));
        assert!(draft.get_loading_fields());
        desktop.receive(Event::Fields(current, 10, Ok(json!({"notes":"correct"}))));
        assert_eq!(draft.get_draft_status(), tab_index("COMPLETED"));
        assert_eq!(draft.get_draft_notes(), "correct");
        draft.set_draft_notes("draft".into());
        ui.window().dispatch_event(WindowEvent::CloseRequested);
        assert_eq!(draft.get_confirm(), "discard");
        desktop
            .child(View::Prompt)
            .unwrap()
            .global::<App>()
            .invoke_answer(false);
        assert_eq!(draft.get_draft_notes(), "draft");
        draft.invoke_close();
        desktop
            .child(View::Prompt)
            .unwrap()
            .global::<App>()
            .invoke_answer(true);
        let image = crate::fixtures::library().remove(0).0.cover_data.unwrap();
        desktop.receive(Event::Cover(ticket, 42, image));
        app.invoke_open("catalog".into(), 0);
        let find = desktop.child(View::Find).unwrap();
        let search = find.global::<App>();
        assert!(search.get_selected().cover.size().width > 0);
        assert_eq!(search.get_draft_status(), tab_index("PLANNING"));
        search.invoke_add(42);
        assert!(matches!(jobs.try_recv(), Ok(Job::Add(7, _, "PLANNING"))));
        search.invoke_close();
        assert!(find.window().is_visible());
        ui.window().dispatch_event(WindowEvent::CloseRequested);
        assert!(ui.window().is_visible());
        desktop.receive(Event::Added(Err("offline".into())));
        assert_eq!(app.get_counts().row_data(1), Some(1));
        assert!(!search.get_selected().listed);
        assert!(!search.get_error().is_empty() && app.get_error().is_empty());
    }

    #[test]
    fn editor_blocks_account_changes_while_loading_and_keeps_drafts_on_delete_failure() {
        let (ui, desktop, mut jobs) = session();
        let app = ui.global::<App>();
        app.invoke_open("editor".into(), 10);
        let editor = desktop.child(View::Editor).unwrap();
        let draft = editor.global::<App>();
        let Job::Fields(ticket, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        app.invoke_sync_list();
        app.invoke_open("account".into(), 0);
        app.set_token("test-only".into());
        app.invoke_connect_account();
        assert!(jobs.try_recv().is_err());
        app.invoke_close();
        desktop.receive(Event::Fields(ticket, 10, Err("offline".into())));
        assert!(draft.get_fields_unavailable());
        draft.invoke_retry_fields();
        let Job::Fields(retry, 7, 10) = jobs.try_recv().unwrap() else {
            panic!()
        };
        assert_ne!(ticket, retry);
        desktop.receive(Event::Fields(retry, 10, Ok(json!({"notes":"prior"}))));
        draft.set_draft_notes("keep this change".into());
        app.invoke_sync_list();
        app.invoke_step(10, -1);
        assert!(jobs.try_recv().is_err());
        draft.invoke_remove();
        let prompt = desktop.child(View::Prompt).unwrap();
        prompt.global::<App>().invoke_answer(true);
        assert!(matches!(jobs.try_recv(), Ok(Job::Delete(7, 10))));
        draft.invoke_close();
        ui.window().dispatch_event(WindowEvent::CloseRequested);
        assert!(ui.window().is_visible() && editor.window().is_visible());
        desktop.receive(Event::Deleted(10, Err("offline".into())));
        assert_eq!(draft.get_draft_notes(), "keep this change");
        assert!(!draft.get_error().is_empty() && app.get_error().is_empty());
        assert_eq!(app.get_counts().row_data(1), Some(1));
        assert!(!draft.get_busy() && !app.get_busy());

        draft.invoke_remove();
        desktop
            .child(View::Prompt)
            .unwrap()
            .global::<App>()
            .invoke_answer(true);
        assert!(matches!(jobs.try_recv(), Ok(Job::Delete(7, 10))));
        desktop.receive(Event::Deleted(10, Ok(())));
        assert_eq!(app.get_counts().row_data(1), Some(0));
        assert!(!editor.window().is_visible());
        app.invoke_sync_list();
        assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
    }
}
