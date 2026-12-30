mod loopback;

use crate::sync::{self, Profile};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::{Client, StatusCode};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

#[derive(Clone)]
pub struct Attempt {
    pub number: String,
    pub deadline: Instant,
    id: String,
    verifier: String,
    state: String,
}

pub enum Failure {
    Retry,
    Expired,
    WrongAccount,
    Unavailable,
    PortBusy,
}

impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Retry => "Check the code or finish approval in your browser and try again.",
            Self::Expired => "Sign-in ended. Start again to connect.",
            Self::WrongAccount => {
                "That’s a different account. Try again with the original profile."
            }
            Self::PortBusy => {
                "Couldn’t open the local sign-in port. Close any other sign-in trial and try again."
            }
            Self::Unavailable => {
                "Couldn’t reach the local trial. Restart the preview and try again."
            }
        }
    }
}

#[derive(Clone)]
pub struct Service {
    http: Client,
    origin: String,
}

impl Service {
    pub fn new(port: u16) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .build()?,
            origin: format!("http://127.0.0.1:{port}"),
        })
    }

    fn url(&self, route: &str) -> String {
        format!("{}/api/signin/{route}", self.origin)
    }

    pub async fn start(&self) -> Result<(Attempt, TcpListener), Failure> {
        #[derive(Deserialize)]
        struct Start {
            id: String,
            state: String,
            number: String,
        }
        let listener = TcpListener::bind(loopback::ADDRESS)
            .await
            .map_err(|_| Failure::PortBusy)?;
        let mut bytes = [0; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| Failure::Unavailable)?;
        let verifier = B64.encode(bytes);
        let challenge = B64.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
        let deadline = Instant::now() + Duration::from_secs(300);
        let res = self
            .http
            .post(self.url("start"))
            .json(&json!({"challenge":challenge}))
            .send()
            .await
            .map_err(|_| Failure::Unavailable)?;
        if res.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(Failure::Retry);
        }
        if !res.status().is_success() {
            return Err(Failure::Unavailable);
        }
        let Start { id, number, state } = res.json().await.map_err(|_| Failure::Unavailable)?;
        if id.len() != 43
            || B64.decode(&id).is_err()
            || state.len() != 43
            || B64.decode(&state).is_err()
            || number.len() != 6
            || !number.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(Failure::Unavailable);
        }
        Ok((
            Attempt {
                state,
                id,
                verifier,
                number,
                deadline,
            },
            listener,
        ))
    }

    pub fn begin(&self, a: &Attempt) -> String {
        format!("{}?id={}", self.url("browser/begin"), a.id)
    }

    pub async fn cancel(&self, a: Attempt) {
        let _ = self
            .http
            .post(self.url("cancel"))
            .json(&json!({"id":a.id,"verifier":a.verifier}))
            .send()
            .await;
    }

    pub async fn redeem(
        &self,
        a: Attempt,
        code: String,
        expected: Option<i64>,
    ) -> Result<Profile, Failure> {
        #[derive(Deserialize)]
        struct Grant {
            access_token: String,
        }
        if Instant::now() >= a.deadline {
            return Err(Failure::Expired);
        }
        let response = self
            .http
            .post(self.url("redeem"))
            .json(&json!({"id":a.id,"verifier":a.verifier,"code":code}))
            .send()
            .await
            .map_err(|_| Failure::Unavailable)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::FORBIDDEN | StatusCode::CONFLICT | StatusCode::TOO_MANY_REQUESTS => {
                return Err(Failure::Retry);
            }
            _ => return Err(Failure::Expired),
        }
        let grant: Grant = response.json().await.map_err(|_| Failure::Unavailable)?;
        if grant.access_token.is_empty() {
            return Err(Failure::Unavailable);
        }
        // Only a synthetic Viewer is available. Drop the sample grant after verification.
        let profile = sync::verify_trial(
            &self.http,
            &format!("{}/sample/graphql", self.origin),
            &grant.access_token,
        )
        .await
        .map_err(|_| Failure::Unavailable)?;
        check_owner(profile, expected)
    }
}

fn check_owner(profile: Profile, expected: Option<i64>) -> Result<Profile, Failure> {
    if expected.is_some() && profile.id != expected {
        Err(Failure::WrongAccount)
    } else {
        Ok(profile)
    }
}

#[cfg(test)]
pub(super) fn sample_attempt() -> Attempt {
    Attempt {
        deadline: Instant::now() + Duration::from_secs(300),
        number: "123456".into(),
        id: String::new(),
        verifier: String::new(),
        state: String::new(),
    }
}

#[test]
fn reconnect_rejects_another_verified_account() {
    let p = Profile {
        name: Some("Sample".into()),
        avatar_url: None,
        id: Some(7),
    };
    assert!(matches!(
        check_owner(p.clone(), Some(8)),
        Err(Failure::WrongAccount)
    ));
    assert!(check_owner(p.clone(), None).is_ok());
    assert!(check_owner(p, Some(7)).is_ok());
}

#[cfg(test)]
mod contract;
