//! Both delivery paths consume the same in-memory attempt on the UI thread.
mod client;
mod wake;

#[cfg(target_os = "linux")]
pub use wake::forward;

use crate::{App, AppWindow, Desktop, sync, window, worker::Job};
#[cfg(feature = "signin-trial")]
use crate::{
    Session,
    storage::SavedProfile,
    sync::Profile,
    worker::{Event, Snapshot},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use client::{Attempt, Failure, Service};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};
use tokio::{
    runtime::Runtime,
    sync::mpsc::{self, UnboundedSender},
    task::JoinHandle,
};

pub fn configured() -> Option<[u8; 32]> {
    if cfg!(feature = "demo") {
        return None;
    }
    URL_SAFE_NO_PAD
        .decode(option_env!("ANITRACK_SIGNIN_PUBLIC_KEY")?)
        .ok()?
        .try_into()
        .ok()
}

#[test]
fn only_pinned_desktop_builds_enable_browser_signin() {
    let configured_pin = configured().map(|pin| URL_SAFE_NO_PAD.encode(pin));
    let expected = if cfg!(feature = "demo") {
        None
    } else {
        option_env!("ANITRACK_SIGNIN_PUBLIC_KEY")
    };
    assert_eq!(configured_pin.as_deref(), expected);
}

enum Candidate {
    Live(sync::VerifiedSignin),
    #[cfg(feature = "signin-trial")]
    Sample(Profile),
}

impl Candidate {
    fn profile(&self) -> &sync::Profile {
        match self {
            Self::Live(candidate) => candidate.profile(),
            #[cfg(feature = "signin-trial")]
            Self::Sample(profile) => profile,
        }
    }
}

enum Reply {
    BrowserFailed,
    Started(Result<Box<Attempt>, Failure>),
    Verified(Result<Candidate, &'static str>),
}

#[derive(Default)]
struct State {
    generation: u64,
    attempt: Option<Box<Attempt>>,
    candidate: Option<Candidate>,
    owner: Option<i64>,
    expected: Option<i64>,
    current: Arc<()>,
    task: Option<JoinHandle<()>>,
    #[cfg(target_os = "linux")]
    listener: Option<wake::Listener>,
    #[cfg(feature = "signin-trial")]
    profiles: Vec<Profile>,
    #[cfg(feature = "signin-trial")]
    active: Option<i64>,
}

struct SignIn {
    service: Service,
    ui: slint::Weak<AppWindow>,
    desktop: Rc<Desktop>,
    runtime: Runtime,
    tx: UnboundedSender<(u64, Reply)>,
    state: RefCell<State>,
}

impl SignIn {
    fn reset(&self, app: &App) {
        let mut state = self.state.borrow_mut();
        state.generation += 1;
        state.current = Arc::default();
        if let Some(task) = state.task.take() {
            task.abort();
        }
        #[cfg(target_os = "linux")]
        state.listener.take();
        state.candidate = None;
        state.attempt = None;
        app.invoke_reset_signin();
    }

    fn start(&self, app: &App) {
        if app.get_panel() != "account"
            || !app.get_signin_stage().is_empty()
            || app.get_busy()
            || app.get_sending()
            || app.get_editing_id() != 0
            || app.get_manual_signin()
            || ((app.get_connected() || app.get_has_profile()) && !app.get_switching())
        {
            return;
        }
        let mut state = self.state.borrow_mut();
        let generation = state.generation;
        state.owner = self.desktop.signin_owner();
        state.expected = if app.get_needs_reconnect() || app.get_reconnecting() {
            let Some(owner) = state.owner.filter(|id| *id > 0) else {
                app.set_signin_notice("Couldn’t identify the profile to reconnect.".into());
                return;
            };
            Some(owner)
        } else {
            None
        };
        app.set_error(Default::default());
        app.set_signin_notice(Default::default());
        app.set_signin_stage("starting".into());
        let service = self.service.clone();
        let tx = self.tx.clone();
        state.task = Some(self.runtime.spawn(async move {
            let result = service.start().await.map(Box::new);
            let _ = tx.send((generation, Reply::Started(result)));
        }));
    }

    fn deliver(&self, app: &App, reply: &str) {
        if app.get_panel() != "account" || app.get_signin_stage() != "waiting" {
            return;
        }
        let mut state = self.state.borrow_mut();
        let Some(attempt) = state.attempt.as_mut() else {
            return;
        };
        let token = match attempt.accept(reply) {
            Ok(token) => token,
            Err(Failure::Expired) => {
                drop(state);
                self.fail(app, Failure::Expired.message());
                return;
            }
            Err(error) => {
                app.set_signin_notice(error.message().into());
                return;
            }
        };
        let generation = state.generation;
        #[cfg(target_os = "linux")]
        state.listener.take();
        let expected = state.expected;
        app.set_signin_notice(Default::default());
        app.set_signin_stage("checking".into());
        let tx = self.tx.clone();
        let service = self.service.clone();
        state.task = Some(self.runtime.spawn(async move {
            let result = service.verify(token, expected).await;
            let _ = tx.send((generation, Reply::Verified(result)));
        }));
    }

    fn launch_browser(&self, generation: u64, open: impl FnOnce() -> bool + Send + 'static) {
        // A foreground browser may block until it exits. Neither Slint nor
        // shutdown of the sign-in runtime should wait for it.
        let tx = self.tx.clone();
        let launch = std::thread::Builder::new().spawn(move || {
            if !open() {
                let _ = tx.send((generation, Reply::BrowserFailed));
            }
        });
        if launch.is_err() {
            let _ = self.tx.send((generation, Reply::BrowserFailed));
        }
    }

    fn receive(&self, generation: u64, reply: Reply) {
        let Some(ui) = self.ui.upgrade() else { return };
        let app = ui.global::<App>();
        if app.get_panel() != "account" || self.state.borrow().generation != generation {
            return;
        }
        if self
            .state
            .borrow()
            .attempt
            .as_ref()
            .is_some_and(|a| a.expired())
        {
            self.fail(&app, Failure::Expired.message());
            return;
        }
        match reply {
            Reply::Started(Ok(attempt)) => {
                let url = self.service.begin(&attempt);
                app.set_match_number(attempt.number.clone().into());
                self.state.borrow_mut().attempt = Some(attempt);
                #[cfg(target_os = "linux")]
                {
                    let mut state = self.state.borrow_mut();
                    state.listener = wake::Listener::bind();
                    if state.listener.is_none() {
                        app.set_signin_notice(
                            "Automatic return is unavailable. Use copy and paste.".into(),
                        );
                    }
                }
                app.set_signin_stage("waiting".into());
                self.launch_browser(generation, move || webbrowser::open(&url).is_ok());
            }
            Reply::BrowserFailed => {
                if app.get_signin_stage() == "waiting" {
                    self.fail(
                        &app,
                        "Couldn’t open your browser. Check the default browser and retry.",
                    );
                }
            }
            Reply::Verified(Ok(profile)) => {
                app.set_candidate_name(profile.profile().name.clone().unwrap_or_default().into());
                self.state.borrow_mut().candidate = Some(profile);
                app.set_signin_stage("confirm".into());
                window::focus(ui.window());
            }
            Reply::Started(Err(e)) => self.fail(&app, e.message()),
            Reply::Verified(Err(message)) => self.fail(&app, message),
        }
    }

    fn fail(&self, app: &App, message: &str) {
        let reconnect = app.get_reconnecting();
        self.reset(app);
        app.set_reconnecting(reconnect);
        app.set_signin_notice(message.into());
    }

    fn confirm(&self, app: &App) {
        if app.get_panel() != "account" || app.get_signin_stage() != "confirm" {
            return;
        }
        let mut state = self.state.borrow_mut();
        if state.attempt.as_ref().is_none_or(|a| a.expired()) {
            return;
        }
        let Some(profile) = state.candidate.take() else {
            return;
        };
        match profile {
            Candidate::Live(candidate) => {
                let attempt = state.attempt.take().unwrap();
                let job = Job::ConfirmSignin(
                    candidate,
                    state.owner,
                    Arc::downgrade(&state.current),
                    attempt.deadline(),
                );
                drop(state);
                if !self.desktop.confirm_signin(job) {
                    self.fail(app, "Couldn’t save this sign-in. Start again.");
                }
            }
            #[cfg(feature = "signin-trial")]
            Candidate::Sample(profile) => {
                state.profiles.retain(|p| p.id != profile.id);
                state.profiles.push(profile.clone());
                drop(state);
                self.reset(app);
                self.select(Some(profile));
            }
        }
    }

    #[cfg(feature = "signin-trial")]
    fn select(&self, profile: Option<Profile>) {
        let mut state = self.state.borrow_mut();
        state.active = profile.as_ref().and_then(|p| p.id);
        let profiles = state
            .profiles
            .iter()
            .filter_map(|p| {
                Some(SavedProfile {
                    user_id: p.id?,
                    name: p.name.clone(),
                    titles: 0,
                    pending: 0,
                    last_sync: None,
                })
            })
            .collect();
        let owner = state.active;
        drop(state);
        self.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
            entries: vec![],
            owner,
            pending: vec![],
            last_sync: None,
        })));
        self.desktop.receive(Event::Profiles(profiles));
        if let Some(profile) = profile {
            self.desktop.receive(Event::Connected(Ok(profile)));
        } else {
            self.desktop.receive(Event::AccountRestored(None));
        }
        self.ui
            .unwrap()
            .global::<App>()
            .set_message("Local trial · Sync is off".into());
    }
}

#[cfg(feature = "signin-trial")]
pub fn run_trial() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next().unwrap_or_default();
    let arg = arg.to_str().ok_or("Invalid trial argument")?;
    if args.next().is_some() {
        return Err("Expected one trial port".into());
    }
    #[cfg(target_os = "linux")]
    if wake::forward(arg) {
        return Ok(());
    }
    let port = arg
        .parse::<u16>()
        .map_err(|_| "Start the trial with its local port")?;
    if port < 1024 {
        return Err("Invalid trial port".into());
    }
    crate::frame::init()?;
    let (ui, desktop) = Desktop::build(Session::demo(vec![]).map_err(|_| "Could not start demo")?)?;
    run_with(&ui, desktop, Service::trial(port)?)
}

pub fn run(
    ui: &AppWindow,
    desktop: Rc<Desktop>,
    pin: [u8; 32],
) -> Result<(), Box<dyn std::error::Error>> {
    run_with(ui, desktop, Service::live(pin)?)
}

fn run_with(
    ui: &AppWindow,
    desktop: Rc<Desktop>,
    service: Service,
) -> Result<(), Box<dyn std::error::Error>> {
    let (flow, mut rx) = attach(ui, desktop, service)?;
    let weak = Rc::downgrade(&flow);
    slint::spawn_local(async move {
        while let Some((id, reply)) = rx.recv().await {
            let Some(flow) = weak.upgrade() else { break };
            flow.receive(id, reply);
        }
    })?;

    let app = ui.global::<App>();
    #[cfg(target_os = "macos")]
    let take_wake = wake::install();
    let timer = Timer::default();
    let t = flow.clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let ui = t.ui.unwrap();
        let app = ui.global::<App>();
        if t.state
            .borrow()
            .attempt
            .as_ref()
            .is_some_and(|a| a.expired())
        {
            t.fail(&app, Failure::Expired.message());
        }
        #[cfg(target_os = "linux")]
        let reply = t
            .state
            .borrow()
            .listener
            .as_ref()
            .and_then(wake::Listener::take);
        #[cfg(target_os = "macos")]
        let reply = take_wake();
        if let Some(reply) = reply {
            t.deliver(&app, &reply);
        }
    });
    ui.run()?;
    flow.reset(&app);
    Ok(())
}

type Replies = mpsc::UnboundedReceiver<(u64, Reply)>;

fn attach(
    ui: &AppWindow,
    desktop: Rc<Desktop>,
    service: Service,
) -> Result<(Rc<SignIn>, Replies), Box<dyn std::error::Error>> {
    let app = ui.global::<App>();
    app.set_signin_enabled(true);
    let (tx, rx) = mpsc::unbounded_channel();
    let flow = Rc::new(SignIn {
        service,
        ui: ui.as_weak(),
        desktop,
        runtime: tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?,
        tx,
        state: RefCell::default(),
    });
    macro_rules! bind {
        ($name:ident, |$this:ident,$app:ident $(,$arg:ident)*| $body:block) => {{
            let weak = Rc::downgrade(&flow);
            app.$name(move |$($arg),*| {
                let Some($this) = weak.upgrade() else { return };
                let Some(ui) = $this.ui.upgrade() else { return };
                let $app = ui.global::<App>();
                $body
            });
        }};
    }
    bind!(on_start_signin, |t, a| {
        t.start(&a);
    });
    bind!(on_paste_signin, |t, a| {
        if a.get_panel() != "account" || a.get_signin_stage() != "waiting" {
            return;
        }
        let reply = i_slint_core::with_existing_context(|ctx| {
            ctx.platform()
                .clipboard_text(slint::platform::Clipboard::DefaultClipboard)
        })
        .ok()
        .flatten();
        t.deliver(&a, reply.as_deref().unwrap_or_default());
    });
    bind!(on_accept_signin, |t, a| {
        t.confirm(&a);
    });
    bind!(on_cancel_signin, |t, a| {
        t.reset(&a);
        a.set_switching(false);
    });
    #[cfg(feature = "signin-trial")]
    if app.get_demo() {
        app.set_signin_trial(true);
        app.set_version("AniTrack · Sign-in trial".into());
        bind!(on_switch_profile, |t, a, index| {
            if a.get_switching() || a.get_panel() != "account" || !a.get_signin_stage().is_empty() {
                return;
            }
            let state = t.state.borrow();
            let p = state
                .profiles
                .iter()
                .filter(|p| p.id != state.active)
                .nth(index as usize)
                .cloned();
            drop(state);
            if p.is_some() {
                t.select(p);
            }
        });
        flow.select(None);
        app.invoke_open("account".into(), 0);
    }
    Ok((flow, rx))
}

#[cfg(feature = "signin-trial")]
#[test]
fn ignore_canceled_replies_and_switch_only_after_confirmation() {
    use slint::Model;
    let _platform = crate::headless::setup_controller_test();
    let (ui, desktop) = crate::create_with_fixtures(vec![]).unwrap();
    ui.set_offscreen(true);
    // Port zero cannot lead to a listening service. No browser is started.
    let (trial, _rx) = attach(&ui, desktop, Service::trial(0).unwrap()).unwrap();
    let app = ui.global::<App>();
    let verified = |id, name: &str| {
        Reply::Verified(Ok(Candidate::Sample(Profile {
            id: Some(id),
            name: Some(name.into()),
            avatar_url: None,
        })))
    };
    app.invoke_cancel_signin();
    trial.receive(0, verified(7, "Evening Post"));
    assert!(app.get_candidate_name().is_empty());
    assert!(!app.get_connected());

    for (id, name) in [(7, "Evening Post"), (8, "Summer Letters")] {
        app.set_switching(true);
        trial.state.borrow_mut().attempt = Some(Box::new(client::sample_attempt().0));
        let generation = trial.state.borrow().generation;
        trial.receive(generation, verified(id, name));
        assert_eq!(app.get_candidate_name(), name);
        assert_ne!(app.get_account_name(), name);
        app.invoke_accept_signin();
        assert_eq!(app.get_account_name(), name);
        assert!(app.get_connected());
        assert!(!app.get_switching());
    }
    assert!(!app.get_can_sync());
    assert_eq!(app.get_empty_hint(), "Sync is off in this sign-in trial.");
    assert!(!app.get_library_notice().contains("Sync list"));
    assert_eq!(app.get_other_profiles().row_count(), 1);
    app.invoke_switch_profile(0);
    assert_eq!(app.get_account_name(), "Evening Post");
}

#[cfg(feature = "signin-trial")]
#[test]
fn explicit_paste_and_app_link_share_one_attempt() {
    let _platform = crate::headless::setup_controller_test();
    let (ui, desktop) = crate::create_with_fixtures(vec![]).unwrap();
    ui.set_offscreen(true);
    let (trial, _rx) = attach(&ui, desktop, Service::trial(0).unwrap()).unwrap();
    let app = ui.global::<App>();
    let copy = |text: &str| {
        i_slint_core::with_existing_context(|ctx| {
            ctx.platform()
                .set_clipboard_text(text, slint::platform::Clipboard::DefaultClipboard);
        })
        .unwrap();
    };
    for paste in [true, false] {
        let (attempt, reply) = client::sample_attempt();
        trial.state.borrow_mut().attempt = Some(Box::new(attempt));
        app.set_signin_stage("waiting".into());
        copy("unrelated clipboard text");
        app.invoke_paste_signin();
        assert_eq!(app.get_signin_stage(), "waiting");
        assert_eq!(app.get_signin_notice(), Failure::Invalid.message());
        copy(&reply);
        if paste {
            app.invoke_paste_signin();
        } else {
            trial.deliver(&app, &reply);
        }
        assert_eq!(app.get_signin_stage(), "checking");
        assert!(app.get_signin_notice().is_empty());
        trial.deliver(&app, &reply);
        app.invoke_paste_signin();
        assert_eq!(app.get_signin_stage(), "checking");
        app.invoke_cancel_signin();
        trial.deliver(&app, &reply);
        assert!(app.get_signin_stage().is_empty());
        assert!(!app.get_connected());
    }
}

#[test]
fn desktop_confirms_the_current_attempt_before_manual_first_sync_and_editing() {
    use crate::{
        sync,
        worker::{Event, Job, Snapshot},
    };
    use slint::Model;
    let _platform = crate::headless::setup_controller_test();
    let (send, mut jobs) = mpsc::unbounded_channel();
    let (ui, desktop) = Desktop::build(crate::Session::live(send)).unwrap();
    ui.set_offscreen(true);
    let load = |owner| {
        desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
            entries: vec![],
            owner,
            pending: vec![],
            last_sync: None,
        })))
    };
    load(None);
    desktop.receive(Event::AccountRestored(None));
    let (flow, _rx) = attach(&ui, desktop.clone(), Service::live([1; 32]).unwrap()).unwrap();
    let app = ui.global::<App>();
    app.invoke_open("account".into(), 0);
    let profile = sync::Profile {
        id: Some(7),
        name: Some("Evening Post".into()),
        avatar_url: None,
    };
    let checked = || Reply::Verified(Ok(Candidate::Live(sync::sample_signin(profile.clone()))));
    let pending = || {
        app.set_signin_stage("checking".into());
        let mut state = flow.state.borrow_mut();
        state.owner = desktop.signin_owner();
        state.attempt = Some(Box::new(client::sample_attempt().0));
        state.generation
    };
    let previous = pending();
    app.invoke_cancel_signin();
    flow.receive(previous, checked());
    assert!(app.get_candidate_name().is_empty());
    flow.receive(pending(), checked());
    assert_eq!(app.get_candidate_name(), "Evening Post");
    load(Some(8));
    app.invoke_accept_signin();
    assert!(app.get_candidate_name().is_empty());
    assert!(jobs.try_recv().is_err());
    flow.receive(pending(), checked());
    assert!(!app.get_connected());
    assert!(jobs.try_recv().is_err());
    app.invoke_accept_signin();
    let Ok(Job::ConfirmSignin(candidate, Some(8), guard, _)) = jobs.try_recv() else {
        panic!("expected confirmation for the current profile");
    };
    assert!(candidate.profile() == &profile);
    assert!(guard.upgrade().is_some());
    app.invoke_accept_signin();
    // The worker emits the new library and saved profiles before Connected.
    load(Some(7));
    let profiles = |last_sync: Option<String>| {
        Event::Profiles(vec![
            crate::storage::SavedProfile {
                user_id: 7,
                name: profile.name.clone(),
                titles: i64::from(last_sync.is_some()),
                last_sync,
                pending: 0,
            },
            crate::storage::SavedProfile {
                user_id: 8,
                name: Some("Summer Letters".into()),
                titles: 1,
                last_sync: None,
                pending: 1,
            },
        ])
    };
    desktop.receive(profiles(None));
    desktop.receive(Event::Connected(Ok(profile.clone())));
    assert!(guard.upgrade().is_none());
    assert!(app.get_signin_stage().is_empty());
    assert_eq!(app.get_account_name(), "Evening Post");
    assert!(jobs.try_recv().is_err());
    let other = app.get_other_profiles().row_data(0).unwrap();
    assert_eq!(other.name, "Summer Letters");
    assert_eq!(other.summary, "1 title · 1 pending");
    app.invoke_close();
    assert!(app.get_can_sync());
    app.invoke_sync_list();
    assert!(matches!(jobs.try_recv(), Ok(Job::Sync(false))));
    assert!(app.get_show_train());

    let (entry, fields) = crate::fixtures::library()
        .into_iter()
        .find(|(entry, _)| entry.status == "COMPLETED")
        .unwrap();
    let id = entry.id;
    let last_sync = Some("Last synced 2026-01-01 10:00:00 UTC".into());
    desktop.receive(profiles(last_sync.clone()));
    desktop.receive(Event::Synced(
        Ok(true),
        Ok(Snapshot {
            entries: vec![entry],
            owner: Some(7),
            pending: vec![],
            last_sync,
        }),
        Some(profile.clone()),
    ));
    assert!(!app.get_show_train());
    assert!(!app.get_first_sync());
    assert_eq!(app.get_title_count(), 1);
    app.invoke_open("editor".into(), id);
    let Ok(Job::Fields(ticket, 7, requested)) = jobs.try_recv() else {
        panic!("expected editor fields for the confirmed account");
    };
    assert_eq!(requested, id);
    let editor = desktop.child(crate::View::Editor).unwrap();
    let draft = editor.global::<App>();
    assert!(draft.get_loading_fields());
    desktop.receive(Event::Fields(ticket, id, Ok(fields)));
    assert!(!draft.get_loading_fields());
    assert_eq!(draft.get_draft_notes(), "Watch again on a rainy weekend.");
}

#[test]
fn browser_launch_failures_only_affect_the_waiting_attempt() {
    let _platform = crate::headless::setup_controller_test();
    let (send, _jobs) = mpsc::unbounded_channel();
    let (ui, desktop) = Desktop::build(crate::Session::live(send)).unwrap();
    ui.set_offscreen(true);
    desktop.receive(crate::worker::Event::AccountRestored(None));
    let (flow, mut rx) = attach(&ui, desktop, Service::live([1; 32]).unwrap()).unwrap();
    let app = ui.global::<App>();
    app.invoke_open("account".into(), 0);
    app.set_signin_stage("waiting".into());
    let generation = flow.state.borrow().generation;
    let ui_thread = std::thread::current().id();
    flow.launch_browser(generation, move || std::thread::current().id() == ui_thread);
    let (id, failure) = flow.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("browser launch must run off the UI thread")
            .unwrap()
    });
    app.set_signin_stage("checking".into());
    flow.receive(id, failure);
    assert_eq!(app.get_signin_stage(), "checking");
    app.invoke_cancel_signin();
    app.set_signin_stage("waiting".into());
    flow.receive(generation, Reply::BrowserFailed);
    assert_eq!(app.get_signin_stage(), "waiting");
    let current = flow.state.borrow().generation;
    flow.receive(current, Reply::BrowserFailed);
    assert!(app.get_signin_stage().is_empty());
    assert!(app.get_signin_notice().contains("browser"));
}
