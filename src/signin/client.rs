#[cfg(feature = "signin-trial")]
use crate::sync::{self, Profile};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use crypto_box::{SecretKey, aead::OsRng};
use reqwest::{Client, StatusCode};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, UnparsedPublicKey},
};
use serde::Deserialize;
use serde_json::json;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WEBSITE: &str = "https://anitrack.4ndrs.dev";
const LIFETIME: Duration = Duration::from_secs(300);

pub struct Attempt {
    pub number: String,
    ticket: String,
    deadline: Instant,
    issuer: &'static str,
    expires: u64,
    id: String,
    secret: Option<SecretKey>,
    signing_key: [u8; 32],
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Attempt {
    pub fn deadline(&self) -> crate::worker::SigninDeadline {
        crate::worker::SigninDeadline {
            monotonic: self.deadline,
            wall: UNIX_EPOCH + Duration::from_secs(self.expires),
        }
    }

    pub fn expired(&self) -> bool {
        self.deadline().expired()
    }

    // Both delivery methods come here on the UI thread. Discard the key only
    // after authentication, before sending a single request to Viewer.
    pub fn accept(&mut self, reply: &str) -> Result<String, Failure> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Grant {
            iss: String,
            aud: String,
            id: String,
            key: String,
            exp: u64,
            token: String,
        }

        if self.expired() {
            return Err(Failure::Expired);
        }
        let secret = self.secret.as_ref().ok_or(Failure::Invalid)?;
        if reply.len() > 32_768 {
            return Err(Failure::Invalid);
        }
        let sealed = B64.decode(reply).map_err(|_| Failure::Invalid)?;
        if sealed.len() <= crypto_box::SEALBYTES + 64 {
            return Err(Failure::Invalid);
        }
        let signed = secret.unseal(&sealed).map_err(|_| Failure::Invalid)?;
        let (signature, message) = signed.split_at_checked(64).ok_or(Failure::Invalid)?;
        UnparsedPublicKey::new(&ED25519, self.signing_key)
            .verify(message, signature)
            .map_err(|_| Failure::Invalid)?;
        let grant: Grant = serde_json::from_slice(message).map_err(|_| Failure::Invalid)?;
        let time = now();
        if grant.iss != self.issuer
            || grant.aud != "anitrack-desktop"
            || grant.id != self.id
            || grant.key != B64.encode(secret.public_key())
            || grant.exp > self.expires
            || grant.exp > time + 60
            || grant.token.len() > 16_384
            || grant.token.trim().is_empty()
        {
            return Err(Failure::Invalid);
        }
        if grant.exp <= time {
            return Err(Failure::Stale);
        }
        self.secret = None;
        Ok(grant.token)
    }
}

#[derive(Debug)]
pub enum Failure {
    Invalid,
    Stale,
    Expired,
    Throttled,
    #[cfg(feature = "signin-trial")]
    WrongAccount,
    Unavailable,
}

impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Invalid => "That response didn’t match. Copy it again from this sign-in.",
            Self::Stale => "That response expired. Cancel and start again.",
            Self::Expired => "Sign-in ended. Start again to connect.",
            Self::Throttled => "Too many tries. Wait a minute before starting again.",
            #[cfg(feature = "signin-trial")]
            Self::WrongAccount => {
                "That’s a different account. Try again with the original profile."
            }
            Self::Unavailable => "Couldn’t reach or verify the sign-in service. Try again later.",
        }
    }
}

#[derive(Clone)]
enum Provider {
    AniList([u8; 32]),
    #[cfg(any(test, feature = "signin-trial"))]
    Trial(u16),
}

#[derive(Clone)]
pub struct Service {
    http: Client,
    provider: Provider,
}

impl Service {
    pub fn live(pin: [u8; 32]) -> Result<Self, reqwest::Error> {
        Self::build(Provider::AniList(pin))
    }

    #[cfg(any(test, feature = "signin-trial"))]
    pub fn trial(port: u16) -> Result<Self, reqwest::Error> {
        Self::build(Provider::Trial(port))
    }

    fn build(provider: Provider) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: Client::builder()
                .https_only(matches!(provider, Provider::AniList(_)))
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(Duration::from_secs(8))
                .build()?,
            provider,
        })
    }

    fn issuer(&self) -> &'static str {
        match self.provider {
            Provider::AniList(_) => WEBSITE,
            #[cfg(any(test, feature = "signin-trial"))]
            Provider::Trial(_) => "anitrack-trial",
        }
    }

    fn signer(&self, encoded: &str) -> Result<[u8; 32], Failure> {
        match self.provider {
            Provider::AniList(pin) if encoded == B64.encode(pin) => Ok(pin),
            Provider::AniList(_) => Err(Failure::Unavailable),
            #[cfg(any(test, feature = "signin-trial"))]
            Provider::Trial(_) => B64
                .decode(encoded)
                .ok()
                .and_then(|b| b.try_into().ok())
                .ok_or(Failure::Unavailable),
        }
    }

    fn url(&self, route: &str) -> String {
        match self.provider {
            Provider::AniList(_) => format!("{WEBSITE}/api/signin/{route}"),
            #[cfg(any(test, feature = "signin-trial"))]
            Provider::Trial(port) => format!("http://127.0.0.1:{port}/api/signin/{route}"),
        }
    }

    pub async fn start(&self) -> Result<Attempt, Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Start {
            ticket: String,
            number: String,
            signing_key: String,
        }
        let mut bytes = [0; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| Failure::Unavailable)?;
        let id = B64.encode(bytes);
        let secret = SecretKey::generate(&mut OsRng);
        let key = B64.encode(secret.public_key());
        let deadline = Instant::now() + LIFETIME;
        let mut res = self
            .http
            .post(self.url("start"))
            .json(&json!({"id":id, "key":key}))
            .send()
            .await
            .map_err(|_| Failure::Unavailable)?;
        if res.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(Failure::Throttled);
        }
        if !res.status().is_success() {
            return Err(Failure::Unavailable);
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| Failure::Unavailable)? {
            if body.len() + chunk.len() > 4096 {
                return Err(Failure::Unavailable);
            }
            body.extend_from_slice(&chunk);
        }
        let Start {
            ticket,
            number,
            signing_key,
        } = serde_json::from_slice(&body).map_err(|_| Failure::Unavailable)?;
        if ticket.is_empty()
            || ticket.len() > 1024
            || !ticket
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            || number.len() != 6
            || !number.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(Failure::Unavailable);
        }
        Ok(Attempt {
            id,
            secret: Some(secret),
            number,
            deadline,
            expires: now() + LIFETIME.as_secs(),
            ticket,
            issuer: self.issuer(),
            signing_key: self.signer(&signing_key)?,
        })
    }

    pub fn begin(&self, a: &Attempt) -> String {
        format!("{}#{}", self.url("browser/begin"), a.ticket)
    }

    pub(super) async fn verify(
        &self,
        token: String,
        expected: Option<i64>,
    ) -> Result<super::Candidate, &'static str> {
        match self.provider {
            Provider::AniList(_) => crate::sync::verify_signin(token, expected)
                .await
                .map(super::Candidate::Live),
            #[cfg(feature = "signin-trial")]
            Provider::Trial(_) => self
                .verify_trial(token, expected)
                .await
                .map(super::Candidate::Sample)
                .map_err(|e| e.message()),
            #[cfg(all(test, not(feature = "signin-trial")))]
            Provider::Trial(_) => Err(Failure::Unavailable.message()),
        }
    }

    #[cfg(feature = "signin-trial")]
    pub async fn verify_trial(
        &self,
        token: String,
        expected: Option<i64>,
    ) -> Result<Profile, Failure> {
        let Provider::Trial(port) = self.provider else {
            return Err(Failure::Unavailable);
        };
        let profile = sync::verify_trial(
            &self.http,
            &format!("http://127.0.0.1:{port}/sample/graphql"),
            &token,
        )
        .await
        .map_err(|_| Failure::Unavailable)?;
        check_owner(profile, expected)
    }
}

#[cfg(feature = "signin-trial")]
fn check_owner(profile: Profile, expected: Option<i64>) -> Result<Profile, Failure> {
    if expected.is_some() && profile.id != expected {
        Err(Failure::WrongAccount)
    } else {
        Ok(profile)
    }
}

#[cfg(test)]
pub(super) use contract::sample_attempt;

#[cfg(feature = "signin-trial")]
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
