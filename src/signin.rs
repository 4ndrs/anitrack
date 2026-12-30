//! Explicit local trial. No real worker, application data directory or OS
//! credential access. Only the two sample accounts live in this process.
mod client;
mod wake;

use crate::{
    App, AppWindow, Desktop, Session,
    storage::SavedProfile,
    sync::Profile,
    window,
    worker::{Event, Snapshot},
};
use client::{Attempt, Failure, Service};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::{
    runtime::Runtime,
    sync::mpsc::{self, UnboundedSender},
};

enum Reply {
    Started(Result<(Attempt, tokio::net::TcpListener), Failure>),
    CallbackFailed(Failure),
    Verified(Result<Profile, Failure>),
}

#[derive(Default)]
struct State {
    generation: u64,
    attempt: Option<Attempt>,
    listener: Option<tokio::task::JoinHandle<()>>,
    candidate: Option<Profile>,
    profiles: Vec<Profile>,
    active: Option<i64>,
}

struct Trial {
    service: Service,
    ui: slint::Weak<AppWindow>,
    desktop: Rc<Desktop>,
    runtime: Runtime,
    tx: UnboundedSender<(u64, Reply)>,
    state: RefCell<State>,
}

impl Trial {
    fn reset(&self, app: &App) {
        let mut state = self.state.borrow_mut();
        state.generation += 1;
        state.candidate = None;
        if let Some(task) = state.listener.take() {
            task.abort();
        }
        if let Some(a) = state.attempt.take() {
            let service = self.service.clone();
            self.runtime.spawn(async move {
                service.cancel(a).await;
            });
        }
        app.invoke_reset_signin();
    }

    fn start(&self, app: &App) {
        if app.get_panel() != "account" || !app.get_signin_stage().is_empty() {
            return;
        }
        let generation = self.state.borrow().generation;
        app.set_signin_notice(Default::default());
        app.set_signin_stage("starting".into());
        let service = self.service.clone();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = service.start().await;
            let _ = tx.send((generation, Reply::Started(result)));
        });
    }

    fn redeem(&self, app: &App, manual: bool) {
        if app.get_panel() != "account" || app.get_signin_stage() != "waiting" {
            return;
        }
        let state = self.state.borrow();
        let Some(a) = state.attempt.clone() else {
            return;
        };
        let generation = state.generation;
        let expected = if app.get_reconnecting() {
            state.active
        } else {
            None
        };
        let code = if manual {
            let code = app.get_signin_code().trim().to_ascii_uppercase();
            if code.len() != 8 || !code.bytes().all(|c| c.is_ascii_alphanumeric()) {
                app.set_signin_notice("Enter the eight characters shown in your browser.".into());
                return;
            }
            code
        } else {
            String::new()
        };
        app.set_signin_code(Default::default());
        app.set_signin_notice(Default::default());
        app.set_signin_stage("checking".into());
        let service = self.service.clone();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = service.redeem(a, code, expected).await;
            let _ = tx.send((generation, Reply::Verified(result)));
        });
    }

    fn receive(&self, generation: u64, reply: Reply) {
        let Some(ui) = self.ui.upgrade() else { return };
        let app = ui.global::<App>();
        if app.get_panel() != "account" || self.state.borrow().generation != generation {
            if let Reply::Started(Ok((a, _))) = reply {
                let service = self.service.clone();
                self.runtime.spawn(async move {
                    service.cancel(a).await;
                });
            }
            return;
        }
        match reply {
            Reply::Started(Ok((attempt, listener))) => {
                let service = self.service.clone();
                let tx = self.tx.clone();
                let pending = attempt.clone();
                self.state.borrow_mut().listener = Some(self.runtime.spawn(async move {
                    if let Err(e) = service.receive_callback(listener, pending).await {
                        let _ = tx.send((generation, Reply::CallbackFailed(e)));
                    }
                }));
                let url = self.service.begin(&attempt);
                app.set_match_number(attempt.number.clone().into());
                self.state.borrow_mut().attempt = Some(attempt);
                app.set_signin_stage("waiting".into());
                if webbrowser::open(&url).is_err() {
                    self.fail(
                        &app,
                        "Couldn’t open your browser. Check the default browser and retry.",
                    );
                }
            }
            Reply::Verified(Ok(profile)) => {
                app.set_candidate_name(profile.name.clone().unwrap_or_default().into());
                self.state.borrow_mut().candidate = Some(profile);
                app.set_signin_stage("confirm".into());
                window::focus(ui.window());
            }
            Reply::Verified(Err(Failure::Retry)) => {
                app.set_signin_stage("waiting".into());
                app.set_signin_notice(Failure::Retry.message().into());
            }
            Reply::Started(Err(Failure::Retry)) => {
                self.fail(&app, "Too many tries. Wait a minute before starting again.")
            }
            Reply::CallbackFailed(e) | Reply::Started(Err(e)) | Reply::Verified(Err(e)) => {
                self.fail(&app, e.message())
            }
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
        if state
            .attempt
            .as_ref()
            .is_none_or(|a| Instant::now() >= a.deadline)
        {
            return;
        }
        let Some(profile) = state.candidate.take() else {
            return;
        };
        state.profiles.retain(|p| p.id != profile.id);
        state.profiles.push(profile.clone());
        drop(state);
        self.reset(app);
        self.select(Some(profile));
    }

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
        self.desktop.receive(Event::LibraryLoaded(Ok(Snapshot {
            entries: vec![],
            owner: state.active,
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

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let arg = args.next().unwrap_or_default();
    if args.next().is_some() {
        return Err("Expected one trial port".into());
    }
    #[cfg(target_os = "linux")]
    if wake::forward(&arg) {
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
    let (trial, mut rx) = attach(&ui, desktop, port)?;
    let weak = Rc::downgrade(&trial);
    slint::spawn_local(async move {
        while let Some((id, reply)) = rx.recv().await {
            let Some(trial) = weak.upgrade() else { break };
            trial.receive(id, reply);
        }
    })?;

    let app = ui.global::<App>();
    let take_wake = wake::install();
    let timer = Timer::default();
    let t = trial.clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let ui = t.ui.unwrap();
        let app = ui.global::<App>();
        if t.state
            .borrow()
            .attempt
            .as_ref()
            .is_some_and(|a| Instant::now() >= a.deadline)
        {
            t.fail(&app, Failure::Expired.message());
        }
        if take_wake() {
            t.redeem(&app, false);
        }
    });
    ui.run()?;
    trial.reset(&app);
    Ok(())
}

type Replies = mpsc::UnboundedReceiver<(u64, Reply)>;

fn attach(
    ui: &AppWindow,
    desktop: Rc<Desktop>,
    port: u16,
) -> Result<(Rc<Trial>, Replies), Box<dyn std::error::Error>> {
    let app = ui.global::<App>();
    app.set_signin_trial(true);
    app.set_version("AniTrack · Sign-in trial".into());
    let (tx, rx) = mpsc::unbounded_channel();
    let trial = Rc::new(Trial {
        service: Service::new(port)?,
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
            let weak = Rc::downgrade(&trial);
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
    bind!(on_redeem_signin, |t, a| {
        t.redeem(&a, true);
    });
    bind!(on_accept_signin, |t, a| {
        t.confirm(&a);
    });
    bind!(on_cancel_signin, |t, a| {
        t.reset(&a);
        a.set_switching(false);
    });
    bind!(on_switch_profile, |t, a, index| {
        if a.get_switching() || a.get_panel() != "account" {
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
    trial.select(None);
    app.invoke_open("account".into(), 0);
    Ok((trial, rx))
}

#[test]
fn ignore_canceled_replies_and_switch_only_after_confirmation() {
    use slint::Model;
    let _platform = crate::headless::setup_controller_test();
    let (ui, desktop) = crate::create_with_fixtures(vec![]).unwrap();
    ui.set_offscreen(true);
    // Port zero cannot lead to a listening service. No browser is started.
    let (trial, _rx) = attach(&ui, desktop, 0).unwrap();
    let app = ui.global::<App>();
    let verified = |id, name: &str| {
        Reply::Verified(Ok(Profile {
            id: Some(id),
            name: Some(name.into()),
            avatar_url: None,
        }))
    };
    app.invoke_cancel_signin();
    trial.receive(0, verified(7, "Evening Post"));
    assert!(app.get_candidate_name().is_empty());
    assert!(!app.get_connected());

    for (id, name) in [(7, "Evening Post"), (8, "Summer Letters")] {
        app.set_switching(true);
        trial.state.borrow_mut().attempt = Some(client::sample_attempt());
        let generation = trial.state.borrow().generation;
        trial.receive(generation, verified(id, name));
        assert_eq!(app.get_candidate_name(), name);
        assert_ne!(app.get_account_name(), name);
        app.invoke_accept_signin();
        assert_eq!(app.get_account_name(), name);
        assert!(app.get_connected());
        assert!(!app.get_switching());
    }
    assert_eq!(app.get_other_profiles().row_count(), 1);
    app.invoke_switch_profile(0);
    assert_eq!(app.get_account_name(), "Evening Post");
}
