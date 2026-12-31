//! All credential access, AniList requests and library reloads run off Slint's
//! event thread. One queue serializes account changes, mutations and refreshes.
use crate::{
    storage::{self, AppResult, Edit, Entry, LocalData, ProgressResult},
    sync::{self, Profile},
};
use serde_json::Value;
use std::{sync::Weak, time::Duration};
use tokio::{
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
    time::Instant,
};

pub use storage::Snapshot;

pub enum Link {
    Developer,
    Privacy,
    Authorize(String),
    Anime(i32),
}

#[derive(Clone, Copy, PartialEq)]
pub enum LocalAction {
    Disconnect,
    Remove,
    Clear,
}

// A monotonic clock can pause during laptop sleep. Keep the same wall-clock
// limit while the worker is queued or the credential store waits for unlock.
#[derive(Clone, Copy)]
pub struct SigninDeadline {
    pub monotonic: std::time::Instant,
    pub wall: std::time::SystemTime,
}

impl SigninDeadline {
    pub fn expired(self) -> bool {
        std::time::Instant::now() >= self.monotonic || std::time::SystemTime::now() >= self.wall
    }
}

pub enum Job {
    Switch(i64),
    Inspect(LocalAction),
    ApplyLocal(LocalAction, LocalData),
    Connect(String),
    ConfirmSignin(sync::VerifiedSignin, Option<i64>, Weak<()>, SigninDeadline),
    Sync(bool),
    Upload(Weak<Edit>),
    Fields(u64, i64, i32),
    Search(u64, Option<i64>, String, u32),
    Add(i64, Value, &'static str),
    Delete(i64, i32),
    Avatar(String),
    Browser(Link),
}

pub enum Event {
    Profiles(Vec<storage::SavedProfile>),
    SwitchFailed,
    Inspected(LocalAction, AppResult<LocalData>),
    LocalResult(LocalAction, AppResult<()>),
    WindowSize(Option<(u32, u32)>),
    LibraryLoaded(AppResult<Snapshot>),
    AccountRestored(Option<Profile>),
    Status(sync::Status),
    Connected(AppResult<Profile>),
    Synced(AppResult<bool>, AppResult<Snapshot>, Option<Profile>),
    Uploaded(Weak<Edit>, AppResult<Option<ProgressResult>>),
    Fields(u64, i32, AppResult<Value>),
    Results(u64, AppResult<(Vec<Value>, bool)>),
    Cover(u64, i32, String),
    Added(AppResult<Entry>),
    Deleted(i32, AppResult<()>),
    Avatar(String, String),
    BrowserFailed(Link),
}

pub fn start() -> AppResult<(UnboundedSender<Job>, UnboundedReceiver<Event>)> {
    let (send, jobs) = mpsc::unbounded_channel();
    let (events, receive) = mpsc::unbounded_channel();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::Builder::new()
        .name("anitrack-sync".into())
        .spawn(move || {
            runtime.block_on(run(jobs, events));
        })?;
    Ok((send, receive))
}

fn send_profiles(events: &UnboundedSender<Event>) {
    if let Ok(profiles) = storage::profiles() {
        let _ = events.send(Event::Profiles(profiles));
    }
}

fn restore_session(
    events: &UnboundedSender<Event>,
    discover: impl FnOnce() -> AppResult<()>,
) -> AppResult<Option<i64>> {
    // Restore the cache before the OS can ask to unlock credentials.
    events.send(Event::WindowSize(storage::window_size()))?;
    let snapshot = Snapshot::load();
    let mut active = snapshot.as_ref().ok().and_then(|s| s.owner);
    events.send(Event::LibraryLoaded(snapshot))?;
    if discover().is_ok() && active.is_none() && storage::library_owner().is_some() {
        let library = Snapshot::load()?;
        active = library.owner;
        events.send(Event::LibraryLoaded(Ok(library)))?;
    }
    send_profiles(events);
    events.send(Event::AccountRestored(sync::saved_profile(active)))?;
    Ok(active)
}

fn switch(events: &UnboundedSender<Event>, active: &mut Option<i64>, library: Snapshot) -> Event {
    *active = library.owner;
    let _ = events.send(Event::LibraryLoaded(Ok(library)));
    send_profiles(events);
    Event::AccountRestored(sync::saved_profile(*active))
}

#[test]
fn startup_delivers_the_cache_before_reading_credentials() {
    let (events, mut inbox) = mpsc::unbounded_channel();
    restore_session(&events, || {
        assert!(matches!(inbox.try_recv(), Ok(Event::WindowSize(None))));
        assert!(matches!(inbox.try_recv(), Ok(Event::LibraryLoaded(Ok(_)))));
        Ok(())
    })
    .unwrap();
    assert!(matches!(inbox.try_recv(), Ok(Event::Profiles(_))));
    assert!(matches!(inbox.try_recv(), Ok(Event::AccountRestored(None))));
}

fn confirm_signin(
    candidate: sync::VerifiedSignin,
    expected: Option<i64>,
    active: Option<i64>,
    attempt: Weak<()>,
    deadline: SigninDeadline,
) -> AppResult<(Profile, Snapshot)> {
    candidate.confirm(expected, || {
        active == expected && !deadline.expired() && attempt.upgrade().is_some()
    })
}

fn connected(
    events: &UnboundedSender<Event>,
    active: &mut Option<i64>,
    result: AppResult<(Profile, Snapshot)>,
) -> Event {
    Event::Connected(result.and_then(|(profile, library)| {
        *active = library.owner;
        events.send(Event::LibraryLoaded(Ok(library)))?;
        send_profiles(events);
        Ok(profile)
    }))
}

#[test]
fn browser_signin_rejects_cancelled_expired_or_switched_jobs_before_credential_access() {
    let attempt = std::sync::Arc::new(());
    let future = SigninDeadline {
        monotonic: std::time::Instant::now() + Duration::from_secs(30),
        wall: std::time::SystemTime::now() + Duration::from_secs(30),
    };
    let expired = SigninDeadline {
        monotonic: std::time::Instant::now(),
        ..future
    };
    let slept = SigninDeadline {
        wall: std::time::UNIX_EPOCH,
        ..future
    };
    for (active, guard, deadline) in [
        (Some(7), Weak::new(), future),
        (Some(7), std::sync::Arc::downgrade(&attempt), expired),
        (Some(7), std::sync::Arc::downgrade(&attempt), slept),
        (Some(8), std::sync::Arc::downgrade(&attempt), future),
    ] {
        let candidate = sync::sample_signin(Profile {
            id: Some(7),
            name: Some("First".into()),
            avatar_url: None,
        });
        let error = confirm_signin(candidate, Some(7), active, guard, deadline)
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "Sign-in changed");
    }
}

async fn run(mut jobs: UnboundedReceiver<Job>, events: UnboundedSender<Event>) {
    let Ok(mut active) = restore_session(&events, sync::discover_login) else {
        return;
    };
    let mut next = Instant::now();
    let report = |s| {
        let _ = events.send(Event::Status(s));
    };
    let client = reqwest::Client::new();
    let mut covers: Vec<tokio::task::JoinHandle<()>> = Vec::new();
    while let Some(job) = jobs.recv().await {
        if events.is_closed() {
            break;
        }
        let event = match job {
            Job::Switch(id) => match Snapshot::switch(id) {
                Ok(library) => switch(&events, &mut active, library),
                Err(_) => Event::SwitchFailed,
            },
            Job::Inspect(action) => {
                let data = match (action, active) {
                    (LocalAction::Clear, _) => storage::local_data(),
                    (_, Some(id)) => storage::profile_data(id),
                    _ => Err("Missing profile".into()),
                };
                Event::Inspected(action, data)
            }
            Job::ApplyLocal(action, confirmed) => {
                let result = match (action, active) {
                    (LocalAction::Clear, _) => storage::clear_local(confirmed),
                    (LocalAction::Disconnect, Some(id)) => sync::disconnect(id),
                    (LocalAction::Remove, Some(id)) => {
                        let result = storage::profile_data(id).and_then(|now| {
                            if confirmed != now {
                                return Err("Pending edits changed".into());
                            }
                            sync::disconnect(id)?;
                            storage::remove_profile(id, confirmed)
                        });
                        match result {
                            Ok(library) => {
                                let restored = switch(&events, &mut active, library);
                                let _ = events.send(restored);
                                Ok(())
                            }
                            Err(e) => {
                                // The credential may be gone even if SQLite rolled back.
                                let _ = events
                                    .send(Event::AccountRestored(sync::saved_profile(active)));
                                Err(e)
                            }
                        }
                    }
                    _ => Err("Missing profile".into()),
                };
                send_profiles(&events);
                Event::LocalResult(action, result)
            }
            Job::Connect(token) => {
                connected(&events, &mut active, sync::connect(&token, report).await)
            }
            Job::ConfirmSignin(candidate, expected, attempt, deadline) => {
                let result = confirm_signin(candidate, expected, active, attempt, deadline);
                connected(&events, &mut active, result)
            }
            Job::Sync(full) => {
                let result = match active {
                    Some(user) if storage::library_owner() == Some(user) => {
                        sync::refresh(user, full, report).await
                    }
                    _ => Err("Profile changed".into()),
                };
                // A failed refresh may still acknowledge individual pending edits.
                let snapshot = Snapshot::load();
                if let Ok(library) = &snapshot {
                    active = library.owner;
                }
                send_profiles(&events);
                Event::Synced(result, snapshot, sync::saved_profile(active))
            }
            Job::Upload(edit) => {
                let result = upload(&edit, &mut next).await;
                Event::Uploaded(edit, result)
            }
            Job::Fields(ticket, user, id) => {
                Event::Fields(ticket, id, sync::editor_data(user, id).await)
            }
            Job::Search(ticket, user, term, page) => {
                for task in covers.drain(..) {
                    task.abort();
                }
                let result = sync::search_anime(user, &term, page).await;
                if let Ok((items, _)) = &result {
                    // Show search results immediately. Missing artwork never blocks adding.
                    for media in items {
                        if let (Some(id), Some(url)) =
                            (media["id"].as_i64(), media["coverImage"]["large"].as_str())
                        {
                            let (url, events, client) =
                                (url.to_owned(), events.clone(), client.clone());
                            covers.push(tokio::spawn(async move {
                                if let Some(data) = sync::download_cover(&client, &url).await {
                                    let _ = events.send(Event::Cover(ticket, id as i32, data));
                                }
                            }));
                        }
                    }
                }
                Event::Results(ticket, result)
            }
            Job::Add(user, media, status) => {
                Event::Added(sync::add_anime(user, media, status).await)
            }
            Job::Delete(user, id) => Event::Deleted(id, sync::delete_entry(user, id).await),
            Job::Avatar(url) => {
                let (events, client) = (events.clone(), client.clone());
                tokio::spawn(async move {
                    if let Some(data) = sync::download_cover(&client, &url).await {
                        let _ = events.send(Event::Avatar(url, data));
                    }
                });
                continue;
            }
            Job::Browser(link) => {
                let url = match &link {
                    Link::Privacy => "https://anitrack.4ndrs.dev/privacy".to_owned(),
                    Link::Developer => "https://anilist.co/settings/developer".to_owned(),
                    Link::Authorize(id) => format!(
                        "https://anilist.co/api/v2/oauth/authorize?client_id={id}&response_type=token"
                    ),
                    Link::Anime(id) => format!("https://anilist.co/anime/{id}"),
                };
                if webbrowser::open(&url).is_ok() {
                    continue;
                }
                Event::BrowserFailed(link)
            }
        };
        if events.send(event).is_err() {
            break;
        }
    }
}

async fn upload(edit: &Weak<Edit>, next: &mut Instant) -> AppResult<Option<ProgressResult>> {
    if edit.strong_count() == 0 {
        return Err("Superseded edit".into());
    }
    let now = Instant::now();
    if *next > now + Duration::from_secs(3) {
        return Err("Retry on manual sync".into());
    }
    tokio::time::sleep_until((*next).max(now + Duration::from_millis(150))).await;
    // The UI replaces this Arc on each new local save, even for equal values.
    let latest = edit.upgrade().ok_or("Superseded edit")?;
    sync::send_edit(&latest, next).await
}
