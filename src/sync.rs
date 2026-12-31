use crate::storage::{self, AppResult, Entry};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use reqwest::{Client, StatusCode, header::HeaderMap};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, sleep_until};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    DiscoveryIncomplete,
    Unauthorized,
    WrongAccount,
    Timeout,
    Offline,
    RateLimited,
    Unavailable,
    Rejected,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DiscoveryIncomplete => "Couldn’t check saved logins at startup. Unlock your credential store and restart AniTrack.",
            Self::Unauthorized => "AniList access expired or was revoked.",
            Self::Timeout => "AniList timed out. Try again later.",
            Self::Offline => "Couldn’t reach AniList. Check your connection.",
            Self::RateLimited => "AniList rate limit reached. Try again later.",
            Self::Unavailable => "AniList is temporarily unavailable. Try again later.",
            Self::Rejected => "AniList couldn’t complete the request.",
            Self::WrongAccount => "AniList returned a different account.",
        })
    }
}

impl std::error::Error for Failure {}

impl Failure {
    pub fn requires_login(self) -> bool {
        matches!(self, Self::Unauthorized | Self::WrongAccount)
    }

    pub fn guidance(self) -> String {
        if self.requires_login() {
            format!("{self} Reconnect in Account.")
        } else {
            self.to_string()
        }
    }

    fn transport(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::Timeout
        } else if error.is_connect() || error.is_body() {
            Self::Offline
        } else {
            Self::Unavailable
        }
    }

    // AniList can reject a token inside an otherwise successful GraphQL response.
    // Never pass through provider text, and don't confuse a private resource with a bad login.
    fn graphql(error: &Value) -> Self {
        let status = error["status"]
            .as_u64()
            .or_else(|| error["extensions"]["status"].as_u64());
        let code = error["extensions"]["code"].as_str();
        let message = error["message"]
            .as_str()
            .unwrap_or("")
            .trim()
            .trim_end_matches('.');
        if status == Some(401)
            || code == Some("UNAUTHENTICATED")
            || matches!(
                message.to_ascii_lowercase().as_str(),
                "invalid token"
                    | "invalid access token"
                    | "unauthenticated"
                    | "token expired"
                    | "token revoked"
                    | "access token has expired"
                    | "access token has been revoked"
            )
        {
            Self::Unauthorized
        } else if status == Some(429) {
            Self::RateLimited
        } else if status.is_some_and(|s| s >= 500) {
            Self::Unavailable
        } else {
            Self::Rejected
        }
    }
}

const API: &str = "https://graphql.anilist.co";
#[derive(serde::Serialize, serde::Deserialize)]
struct Account {
    token: String,
    user_id: Option<i64>,
    username: Option<String>,
    avatar_url: Option<String>,
}

impl Account {
    fn decode(secret: String) -> Self {
        // Older versions could store just the token.
        serde_json::from_str(&secret).unwrap_or(Self {
            token: secret,
            user_id: None,
            username: None,
            avatar_url: None,
        })
    }
}

fn slot_name(user: i64, legacy: Option<i64>) -> String {
    if legacy == Some(user) {
        "anilist".into()
    } else {
        format!("anilist-{user}")
    }
}

fn credentials(user: i64) -> AppResult<keyring::Entry> {
    credentials_in_slot(user, storage::legacy_slot()?)
}

fn credentials_in_slot(user: i64, legacy: Option<i64>) -> AppResult<keyring::Entry> {
    Ok(keyring::Entry::new("anitrack", &slot_name(user, legacy))?)
}

pub fn discover_login() -> AppResult<()> {
    if storage::legacy_slot()?.is_none() {
        let entry = keyring::Entry::new("anitrack", "anilist")?;
        match entry.get_password() {
            Ok(raw) => {
                let account = Account::decode(raw);
                storage::adopt_login(
                    account.user_id.unwrap_or(storage::UNVERIFIED),
                    account.username.as_deref(),
                )?;
            }
            Err(keyring::Error::NoEntry) => storage::adopt_login(0, None)?,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub fn disconnect(user: i64) -> AppResult<()> {
    if user == 0 {
        return Ok(());
    }
    discover_login()?;
    let entry = credentials(user)?;
    match entry.get_password() {
        Ok(raw) => {
            checked_account(user, raw)?;
        }
        Err(keyring::Error::NoEntry) => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    remove_login(&entry)
}

fn checked_account(user: i64, raw: String) -> AppResult<Account> {
    let account = Account::decode(raw);
    if account.user_id.unwrap_or(storage::UNVERIFIED) != user {
        return Err(Failure::WrongAccount.into());
    }
    Ok(account)
}

#[test]
fn login_slots_are_distinct_and_never_accept_a_different_owner() {
    assert_eq!(slot_name(7, Some(7)), "anilist");
    assert_ne!(slot_name(7, Some(7)), slot_name(8, Some(7)));
    assert_ne!(slot_name(7, None), slot_name(8, None));
    let raw = json!({"user_id":7,"token":""}).to_string();
    assert!(checked_account(7, raw.clone()).is_ok());
    assert!(checked_account(8, raw).is_err());
    assert!(checked_account(7, String::new()).is_err());
}

fn remove_login(entry: &keyring::Entry) -> AppResult<()> {
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[test]
fn disconnect_only_removes_the_local_login_and_can_be_retried() {
    use keyring::{Entry, Error, mock::MockCredential};
    let login = Entry::new_with_credential(Box::new(MockCredential::default()));
    login.set_password("test-only").unwrap();
    login
        .get_credential()
        .downcast_ref::<MockCredential>()
        .unwrap()
        .set_error(Error::Invalid("test".into(), "unavailable".into()));
    assert!(remove_login(&login).is_err());
    assert!(login.get_password().is_ok());
    remove_login(&login).unwrap();
    assert!(matches!(login.get_password(), Err(Error::NoEntry)));
    remove_login(&login).unwrap();
}

#[derive(Clone, PartialEq)]
pub struct Profile {
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub id: Option<i64>,
}

pub fn saved_profile(owner: Option<i64>) -> Option<Profile> {
    let user = owner.filter(|u| *u != 0)?;
    let account = checked_account(user, credentials(user).ok()?.get_password().ok()?).ok()?;
    Some(Profile {
        name: account.username,
        avatar_url: account.avatar_url,
        id: account.user_id,
    })
}

async fn viewer(api: &mut Api<'_>) -> AppResult<Owner> {
    let response = api
        .request(
            "account",
            json!({"query":"query { Viewer { id name avatar { medium } } }"}),
        )
        .await?;
    parse_viewer(&response)
}

fn parse_viewer(response: &Value) -> AppResult<Owner> {
    if response["data"].get("Viewer").is_some_and(Value::is_null) {
        return Err(Failure::Unauthorized.into());
    }
    let owner: Owner = serde_json::from_value(response["data"]["Viewer"].clone())?;
    if owner.id <= 0 || owner.name.trim().is_empty() {
        return Err("AniList returned incomplete account information".into());
    }
    Ok(owner)
}

// Keep the credential out of the display model. Only a successful Viewer
// response from the fixed AniList endpoint can construct this one-use value.
pub struct VerifiedSignin {
    profile: Profile,
    token: String,
    reconnect: Option<i64>,
}

#[cfg(test)]
pub fn sample_signin(profile: Profile) -> VerifiedSignin {
    VerifiedSignin {
        profile,
        token: String::new(),
        reconnect: None,
    }
}

const VERIFY_ERROR: &str = "Couldn’t verify your AniList account. Start sign-in again.";

pub async fn verify_signin(
    token: String,
    reconnect: Option<i64>,
) -> Result<VerifiedSignin, &'static str> {
    if token.trim().is_empty() {
        return Err(VERIFY_ERROR);
    }
    let mut response = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| VERIFY_ERROR)?
        .post(API)
        .bearer_auth(&token)
        .json(&json!({"query":"query { Viewer { id name avatar { medium } } }"}))
        .send()
        .await
        .map_err(|_| VERIFY_ERROR)?;
    if !response.status().is_success() {
        return Err(VERIFY_ERROR);
    }
    const MAX_VIEWER_BYTES: usize = 64 * 1024;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| VERIFY_ERROR)? {
        if chunk.len() > MAX_VIEWER_BYTES - bytes.len() {
            return Err(VERIFY_ERROR);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = serde_json::from_slice(&bytes).map_err(|_| VERIFY_ERROR)?;
    signin_candidate(token, &body, reconnect)
}

fn signin_candidate(
    token: String,
    body: &Value,
    reconnect: Option<i64>,
) -> Result<VerifiedSignin, &'static str> {
    if !body["errors"].is_null() && !body["errors"].as_array().is_some_and(Vec::is_empty) {
        return Err(VERIFY_ERROR);
    }
    let owner = parse_viewer(body).map_err(|_| VERIFY_ERROR)?;
    if reconnect.is_some_and(|id| id != owner.id) {
        return Err("That’s a different account. Try again with the original profile.");
    }
    Ok(VerifiedSignin {
        profile: Profile {
            name: Some(owner.name),
            id: Some(owner.id),
            avatar_url: owner.avatar.and_then(|a| a.medium),
        },
        token,
        reconnect,
    })
}

impl VerifiedSignin {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn confirm(
        self,
        expected: Option<i64>,
        current: impl Fn() -> bool,
    ) -> AppResult<(Profile, storage::Snapshot)> {
        self.confirm_with(expected, current, |id| {
            // Startup resolves the legacy slot. Retrying discovery here could
            // change the active library before the confirmation transaction.
            let legacy = storage::legacy_slot()?.ok_or(Failure::DiscoveryIncomplete)?;
            credentials_in_slot(id, Some(legacy))
        })
    }

    fn confirm_with<K: std::borrow::Borrow<keyring::Entry>>(
        self,
        expected: Option<i64>,
        current: impl Fn() -> bool,
        credential: impl FnOnce(i64) -> AppResult<K>,
    ) -> AppResult<(Profile, storage::Snapshot)> {
        if !current() || self.reconnect.is_some_and(|id| expected != Some(id)) {
            return Err("Sign-in changed".into());
        }
        let id = self.profile.id.ok_or("Missing viewer")?;
        let name = self.profile.name.as_deref().ok_or("Missing name")?;
        let account = Account {
            token: self.token,
            user_id: Some(id),
            username: Some(name.into()),
            avatar_url: self.profile.avatar_url.clone(),
        };
        let key = credential(id)?;
        let snapshot = commit_login(
            key.borrow(),
            &serde_json::to_string(&account)?,
            current,
            |write| storage::confirm_profile(expected, id, name, write),
        )?;
        Ok((self.profile, snapshot))
    }
}

// SQLite can reject COMMIT after the credential write. Read the prior value
// only once the profile check and snapshot succeed, inside the transaction.
// Keyring has no compare-and-swap. A crash, a locked store, or a concurrent
// change between the recovery read and write can still prevent restoration.
fn commit_login<T>(
    key: &keyring::Entry,
    secret: &str,
    current: impl Fn() -> bool,
    commit: impl FnOnce(&mut dyn FnMut() -> AppResult<()>) -> AppResult<T>,
) -> AppResult<T> {
    let mut written = None;
    let result = commit(&mut || {
        if !current() {
            return Err("Sign-in ended".into());
        }
        let prior = match key.get_password() {
            Ok(raw) => Some(raw),
            Err(keyring::Error::NoEntry) => None,
            Err(_) => return Err("Could not read credentials".into()),
        };
        // Unlocking the store can outlast the attempt.
        if !current() {
            return Err("Sign-in ended".into());
        }
        if prior.as_deref() != Some(secret) {
            key.set_password(secret)
                .map_err(|_| "Could not save credentials")?;
            written = Some(prior);
            if !current() {
                return Err("Sign-in ended".into());
            }
        }
        Ok(())
    });
    if result.is_err()
        && let Some(prior) = written
    {
        if !key.get_password().is_ok_and(|value| value == secret) {
            return Err("Could not verify credentials after rollback".into());
        }
        match prior {
            Some(raw) => key.set_password(&raw),
            None => key.delete_credential(),
        }
        .map_err(|_| "Could not restore credentials after rollback")?;
    }
    result
}

#[test]
fn browser_signin_cancellation_skips_locked_credentials_and_rechecks_after_prompts() {
    use keyring::{Entry, Error, mock::MockCredential};
    let login = Entry::new_with_credential(Box::new(MockCredential::default()));
    login.set_password("prior").unwrap();
    login
        .get_credential()
        .downcast_ref::<MockCredential>()
        .unwrap()
        .set_error(Error::Invalid("test".into(), "unavailable".into()));
    assert!(commit_login(&login, "replacement", || false, |write| write()).is_err());
    // The failed read is still pending. A real failure must abort the write.
    assert!(commit_login(&login, "replacement", || true, |write| write()).is_err());
    for allowed_checks in [1, 2] {
        let checks = std::cell::Cell::new(0);
        let current = || {
            checks.set(checks.get() + 1);
            checks.get() <= allowed_checks
        };
        assert!(commit_login(&login, "replacement", current, |write| write()).is_err());
        assert!(login.get_password().unwrap() == "prior");
    }
}

#[test]
fn browser_signin_failed_commit_reverts_only_its_own_credential() {
    for (before, intervening) in [(None, false), (Some("prior"), false), (Some("prior"), true)] {
        let login =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        if let Some(value) = before {
            login.set_password(value).unwrap();
        }
        let result: AppResult<()> = commit_login(
            &login,
            "replacement",
            || true,
            |write| {
                write()?;
                assert!(login.get_password().unwrap() == "replacement");
                if intervening {
                    login.set_password("later").unwrap();
                }
                Err("SQLite commit failed".into())
            },
        );
        assert!(result.is_err());
        if intervening {
            assert!(login.get_password().unwrap() == "later");
        } else if let Some(value) = before {
            assert!(login.get_password().unwrap() == value);
        } else {
            assert!(matches!(login.get_password(), Err(keyring::Error::NoEntry)));
        }
    }
}

#[test]
fn browser_signin_restores_the_confirmed_viewer_from_their_credential_slot() {
    let login =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let body = json!({"data":{"Viewer":{"id":7,"name":"First"}}});
    let candidate = signin_candidate("synthetic".into(), &body, None).unwrap();
    let (profile, snapshot) = candidate
        .confirm_with(
            None,
            || true,
            |id| {
                assert_eq!(id, 7);
                Ok(&login)
            },
        )
        .unwrap();
    let account = checked_account(7, login.get_password().unwrap()).unwrap();
    assert_eq!(snapshot.owner, Some(7));
    assert_eq!(account.user_id, profile.id);
    assert_eq!(account.username.as_deref(), Some("First"));
    assert!(account.token == "synthetic");
}

#[test]
fn browser_signin_requires_an_unambiguous_viewer_and_matching_reconnect() {
    let mut body = json!({"data":{"Viewer":{"id":7,"name":"First"}}});
    let verified = signin_candidate(String::new(), &body, Some(7)).unwrap();
    assert_eq!(verified.profile().id, Some(7));
    assert_eq!(verified.profile().name.as_deref(), Some("First"));
    assert!(signin_candidate(String::new(), &body, Some(8)).is_err());
    body["errors"] = json!([{"status":401}]);
    assert!(signin_candidate(String::new(), &body, None).is_err());
    assert!(signin_candidate(String::new(), &Value::Null, None).is_err());
}

pub async fn connect(
    token: &str,
    mut report: impl FnMut(Status),
) -> AppResult<(Profile, storage::Snapshot)> {
    let token = token.trim();
    if token.is_empty() || token.starts_with('{') {
        return Err("Please paste an access token".into());
    }
    let client = Client::builder()
        .user_agent("anitrack/0.1")
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut api = Api {
        endpoint: API,
        client: &client,
        token,
        next: Instant::now(),
        report: &mut report,
    };
    verify_and_save(&mut api, |id, name, secret| {
        discover_login()?;
        let key = credentials(id)?;
        storage::connect_profile(id, name, || {
            key.set_password(secret)?;
            Ok(())
        })
    })
    .await
}

#[cfg(feature = "signin-trial")]
pub async fn verify_trial(client: &Client, endpoint: &str, token: &str) -> AppResult<Profile> {
    let response: Value = client
        .post(endpoint)
        .bearer_auth(token)
        .json(&json!({"query":"query { Viewer { id name } }"}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let owner = parse_viewer(&response)?;
    Ok(Profile {
        id: Some(owner.id),
        name: Some(owner.name),
        avatar_url: None,
    })
}

async fn verify_and_save<T>(
    api: &mut Api<'_>,
    save: impl FnOnce(i64, &str, &str) -> AppResult<T>,
) -> AppResult<(Profile, T)> {
    let owner = viewer(api).await?;
    let account = Account {
        token: api.token.into(),
        user_id: Some(owner.id),
        username: Some(owner.name.clone()),
        avatar_url: owner.avatar.and_then(|a| a.medium),
    };
    let saved = save(owner.id, &owner.name, &serde_json::to_string(&account)?)?;
    Ok((
        Profile {
            name: account.username,
            avatar_url: account.avatar_url,
            id: account.user_id,
        },
        saved,
    ))
}

fn header(headers: &HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.parse().ok()
}

fn cooldown(headers: &HeaderMap, now: u64) -> u64 {
    let retry = header(headers, "retry-after").unwrap_or(0);
    let reset = header(headers, "x-ratelimit-reset")
        .unwrap_or(0)
        .saturating_sub(now);
    match retry.max(reset) {
        0 => 60,
        seconds => seconds,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Message(String),
    Progress {
        done: usize,
        total: usize,
        unit: &'static str,
    },
}

struct Api<'a> {
    endpoint: &'a str,
    client: &'a Client,
    token: &'a str,
    next: Instant,
    report: &'a mut dyn FnMut(Status),
}

impl Api<'_> {
    async fn request(&mut self, label: &str, body: Value) -> AppResult<Value> {
        self.send(label, body, 3).await
    }

    async fn send(&mut self, label: &str, body: Value, retries: u32) -> AppResult<Value> {
        for attempt in 0..=retries {
            let wait = self.next.saturating_duration_since(Instant::now());
            if wait >= Duration::from_secs(3) {
                (self.report)(Status::Message(format!(
                    "Rate limited. Waiting {}s before {label}…",
                    wait.as_secs_f64().ceil()
                )));
            }
            sleep_until(self.next).await;
            (self.report)(Status::Message(format!("Fetching {label}…")));
            eprintln!("[sync] Fetching {label}, attempt {}", attempt + 1);
            let mut request = self.client.post(self.endpoint).json(&body);
            if !self.token.is_empty() {
                request = request.bearer_auth(self.token);
            }
            let response = request.send().await.map_err(Failure::transport)?;
            let headers = response.headers();
            let remaining = header(headers, "x-ratelimit-remaining");
            let limit = header(headers, "x-ratelimit-limit");
            let status = response.status();
            eprintln!("[sync] {label}: HTTP {status}, remaining={remaining:?}, limit={limit:?}");
            let limited = status == StatusCode::TOO_MANY_REQUESTS;
            if limited || remaining == Some(0) {
                let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
                let seconds = cooldown(headers, now);
                eprintln!("[sync] Rate limit cooldown: {seconds}s");
                self.next = Instant::now()
                    .checked_add(Duration::from_secs(seconds))
                    .ok_or("Invalid rate limit delay")?;
            } else {
                // Default to 30 requests/minute if AniList omits the limit.
                let budget = limit.unwrap_or(30).clamp(1, 60);
                self.next = Instant::now() + Duration::from_millis(60_000u64.div_ceil(budget));
            }
            match status {
                StatusCode::TOO_MANY_REQUESTS => continue,
                StatusCode::UNAUTHORIZED => return Err(Failure::Unauthorized.into()),
                StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => {
                    return Err(Failure::Timeout.into());
                }
                _ if status.is_server_error() => return Err(Failure::Unavailable.into()),
                _ => {}
            }
            let value: Value = response.json().await.map_err(Failure::transport)?;
            if let Some(errors) = value.get("errors").filter(|e| !e.is_null()) {
                let failures = errors.as_array().ok_or(Failure::Rejected)?;
                if let Some(first) = failures.first() {
                    let failure = failures
                        .iter()
                        .map(Failure::graphql)
                        .find(|f| *f == Failure::Unauthorized)
                        .unwrap_or_else(|| Failure::graphql(first));
                    return Err(failure.into());
                }
            }
            if !status.is_success() {
                return Err(Failure::Rejected.into());
            }
            return Ok(value);
        }
        Err(Failure::RateLimited.into())
    }
}

const EDIT_FIELDS: &str = "notes repeat scoreRaw: score(format: POINT_100) startedAt { year month day } completedAt { year month day }";

async fn account_request(user: i64, label: &str, body: Value) -> AppResult<Value> {
    let account = checked_account(user, credentials(user)?.get_password()?)?;
    let client = Client::builder()
        .user_agent("anitrack/0.1")
        .timeout(Duration::from_secs(20))
        .build()?;
    let mut api = Api {
        endpoint: API,
        client: &client,
        token: &account.token,
        next: Instant::now(),
        report: &mut |_| {},
    };
    api.send(label, body, 0).await
}

const SEARCH: &str = r#"query ($term: String!, $page: Int!, $connected: Boolean!) {
    Page(page: $page, perPage: 12) {
        pageInfo { hasNextPage }
        media(type: ANIME, search: $term, sort: SEARCH_MATCH) {
            id title { romaji english native } episodes coverImage { large color }
            season seasonYear format averageScore genres status
            startDate { year } description(asHtml: false)
            studios(isMain: true) { nodes { name } }
            mediaListEntry @include(if: $connected) { id status }
        }
    }
}"#;

pub async fn search_anime(
    user: Option<i64>,
    term: &str,
    page: u32,
) -> AppResult<(Vec<Value>, bool)> {
    let body =
        json!({"query":SEARCH,"variables":{"term":term,"page":page,"connected":user.is_some()}});
    let result = if let Some(id) = user {
        account_request(id, "anime search", body).await?
    } else {
        let client = Client::builder()
            .user_agent("anitrack/0.1")
            .timeout(Duration::from_secs(20))
            .build()?;
        let mut api = Api {
            endpoint: API,
            client: &client,
            token: "",
            next: Instant::now(),
            report: &mut |_| {},
        };
        api.send("anime search", body, 0).await?
    };
    let data = &result["data"]["Page"];
    let hits = data["media"].as_array().ok_or("Missing search results")?;
    let more = data["pageInfo"]["hasNextPage"]
        .as_bool()
        .ok_or("Missing search pagination")?;
    Ok((hits.clone(), more))
}

fn added_entry(user: i64, mut media: Value, saved: Value) -> AppResult<(Entry, String)> {
    if saved["userId"] != user || saved["mediaId"] != media["id"] || !media["id"].is_i64() {
        return Err("Unexpected account or anime in response".into());
    }
    let record: Record = serde_json::from_value(saved)?;
    media
        .as_object_mut()
        .ok_or("Invalid anime")?
        .remove("mediaListEntry");
    Ok((
        entry_from_media(&record, &media)?,
        serde_json::to_string(&record.fields)?,
    ))
}

pub async fn add_anime(user: i64, media: Value, status: &str) -> AppResult<Entry> {
    if media.get("mediaListEntry") != Some(&Value::Null) || storage::library_owner() != Some(user) {
        return Err("Check your account and sync your library first.".into());
    }
    let query = format!(
        "mutation ($mediaId: Int!, $status: MediaListStatus!) {{
        SaveMediaListEntry(mediaId: $mediaId, status: $status) {{
            id mediaId userId status progress {EDIT_FIELDS}
        }}
    }}"
    );
    let result = account_request(
        user,
        "adding anime",
        json!({"query":query,"variables":{"mediaId":media["id"],"status":status}}),
    )
    .await?;
    let (mut entry, fields) =
        added_entry(user, media, result["data"]["SaveMediaListEntry"].clone())?;
    storage::insert_entry(user, &entry, &fields)?;
    if let Some(url) = &entry.cover_url {
        entry.cover_data =
            tokio::time::timeout(Duration::from_secs(4), download_cover(&Client::new(), url))
                .await
                .ok()
                .flatten();
        if entry.cover_data.is_some() {
            // A missing cover is retried by the next sync, independent of the add.
            if let Err(e) = storage::save_covers(user, std::slice::from_ref(&entry)) {
                eprintln!("[sync] Could not cache cover: {e}");
            }
        }
    }
    Ok(entry)
}

pub async fn editor_data(user: i64, id: i32) -> AppResult<Value> {
    if let Some(data) = storage::editor_data(user, id)? {
        return Ok(serde_json::from_str(&data)?);
    }
    // Libraries synced before the editor was added have no personal fields yet.
    let query = format!("query ($id:Int!) {{ MediaList(id:$id) {{ userId {EDIT_FIELDS} }} }}");
    let response = account_request(
        user,
        "entry details",
        json!({"query":query,"variables":{"id":id}}),
    )
    .await?;
    let mut data = response["data"]["MediaList"].clone();
    if data["userId"] != user || data.get("notes").is_none() {
        return Err("Missing list entry".into());
    }
    data.as_object_mut()
        .ok_or("Missing list entry")?
        .remove("userId");
    storage::cache_fields(user, id, &data.to_string())?;
    Ok(data)
}

pub async fn delete_entry(user: i64, id: i32) -> AppResult<()> {
    if storage::library_owner() != Some(user) {
        return Err("Sync the correct account first".into());
    }
    let query = "mutation ($id: Int!) { DeleteMediaListEntry(id: $id) { deleted } }";
    let result = account_request(
        user,
        "entry deletion",
        json!({"query":query,"variables":{"id":id}}),
    )
    .await?;
    if result["data"]["DeleteMediaListEntry"]["deleted"] != true {
        return Err("AniList did not confirm deletion".into());
    }
    storage::forget(user, id)
}

fn mutation(edit: &storage::Edit) -> AppResult<Value> {
    let mut variables = edit.values()?;
    let mut defs = String::from("$id: Int!");
    let mut args = String::from("id: $id");
    for key in variables.keys() {
        let ty = match key.as_str() {
            "status" => "MediaListStatus",
            "progress" | "scoreRaw" | "repeat" => "Int",
            "notes" => "String",
            "startedAt" | "completedAt" => "FuzzyDateInput",
            _ => return Err("Unknown edit field".into()),
        };
        defs.push_str(&format!(", ${key}: {ty}"));
        args.push_str(&format!(", {key}: ${key}"));
    }
    variables.insert("id".into(), json!(edit.id));
    let query = format!(
        "mutation ({defs}) {{ SaveMediaListEntry({args}) {{ id userId progress status repeat startedAt {{ year month day }} completedAt {{ year month day }} }} }}"
    );
    Ok(json!({"query":query,"variables":variables}))
}

async fn upload(
    api: &mut Api<'_>,
    edit: &storage::Edit,
) -> AppResult<Option<storage::ProgressResult>> {
    let body = mutation(edit)?;
    let check_progress = body["variables"].get("progress").is_some();
    let response = api.send("list edit", body, 0).await?;
    let saved = &response["data"]["SaveMediaListEntry"];
    if saved["id"] != edit.id
        || saved["userId"] != edit.user_id
        || (check_progress && saved["progress"] != edit.progress)
    {
        return Err("AniList did not confirm the requested edit".into());
    }
    if check_progress {
        return Ok(Some(serde_json::from_value(saved.clone())?));
    }
    Ok(None)
}

pub async fn send_edit(
    edit: &storage::Edit,
    next: &mut Instant,
) -> AppResult<Option<storage::ProgressResult>> {
    let account = checked_account(edit.user_id, credentials(edit.user_id)?.get_password()?)?;
    let client = Client::builder()
        .user_agent("anitrack/0.1")
        .timeout(Duration::from_secs(12))
        .build()?;
    let mut api = Api {
        endpoint: API,
        client: &client,
        token: &account.token,
        next: *next,
        report: &mut |_| {},
    };
    let result = upload(&mut api, edit).await;
    *next = api.next;
    result
}

// Reconcile against the fetched snapshot before planning local writes. A response
// lost after a successful mutation needs no second write.
async fn retry_edits(
    api: &mut Api<'_>,
    records: &mut HashMap<i32, Record>,
    edits: Vec<storage::Edit>,
    conflict: impl FnOnce(&storage::Edit, &serde_json::Map<String, Value>) -> AppResult<()>,
    mut confirm: impl FnMut(&storage::Edit, Option<&storage::ProgressResult>) -> AppResult<()>,
) -> AppResult<()> {
    for edit in edits {
        let Some(record) = records.get_mut(&edit.id) else {
            // Never recreate an entry removed on AniList.
            continue;
        };
        let values = edit.values()?;
        let matches = values.iter().all(|(key, value)| match key.as_str() {
            "progress" => record.progress == edit.progress,
            "status" => value == &record.status,
            _ => record.fields.get(key) == Some(value),
        });
        let saved = if !matches {
            if crate::progress::validate_dates(&record.fields, &values).is_err() {
                conflict(&edit, &record.fields)?;
                return Err("Dates conflict with AniList. Correct the pending entry’s dates in the editor, or on AniList if this account is not cached, then select Sync list again.".into());
            }
            let saved = upload(api, &edit).await?;
            for (key, value) in values {
                match key.as_str() {
                    "progress" => record.progress = edit.progress,
                    "status" => record.status = serde_json::from_value(value)?,
                    _ => {
                        record.fields.insert(key, value);
                    }
                }
            }
            if let Some(saved) = &saved {
                record.status.clone_from(&saved.status);
                saved.update_fields(&mut record.fields);
            }
            saved
        } else if values.contains_key("progress") {
            Some(storage::ProgressResult {
                status: record.status.clone(),
                started_at: record
                    .fields
                    .get("startedAt")
                    .cloned()
                    .ok_or("Missing start date")?,
                completed_at: record
                    .fields
                    .get("completedAt")
                    .cloned()
                    .ok_or("Missing finish date")?,
                repeat: serde_json::from_value(
                    record.fields.get("repeat").cloned().unwrap_or_default(),
                )?,
            })
        } else {
            None
        };
        confirm(&edit, saved.as_ref())?;
    }
    Ok(())
}

pub async fn refresh(user: i64, full: bool, mut report: impl FnMut(Status)) -> AppResult<bool> {
    let key = credentials(user)?;
    let original = key.get_password()?;
    let account = checked_account(user, original.clone())?;
    let client = Client::builder()
        .user_agent("anitrack/0.1")
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut api = Api {
        endpoint: API,
        client: &client,
        token: &account.token,
        next: Instant::now(),
        report: &mut report,
    };
    let user_id = if let Some(id) = account.user_id {
        eprintln!("[sync] Using cached AniList user ID");
        id
    } else {
        viewer(&mut api).await?.id
    };
    let (mut records, owner) = fetch_index(&mut api, user_id).await?;
    let avatar_url = owner.avatar.and_then(|a| a.medium);
    let updated = Account {
        token: account.token.clone(),
        user_id: Some(user_id),
        username: Some(owner.name.clone()),
        avatar_url,
    };
    if account.user_id.is_none() {
        // A bare legacy token has no trusted ID until the viewer is verified.
        if storage::legacy_slot()? != Some(storage::UNVERIFIED)
            || key.get_password()? != original
            || !matches!(
                credentials(user_id)?.get_password(),
                Err(keyring::Error::NoEntry)
            )
        {
            return Err(Failure::WrongAccount.into());
        }
        storage::resolve_legacy(user_id, &owner.name, || {
            key.set_password(&serde_json::to_string(&updated)?)?;
            Ok(())
        })?;
    } else {
        storage::register(user_id, Some(&owner.name))?;
        if (account.username != updated.username || account.avatar_url != updated.avatar_url)
            && key.get_password().ok().as_ref() == Some(&original)
            && key.set_password(&serde_json::to_string(&updated)?).is_err()
        {
            eprintln!("[sync] Could not update cached profile");
        }
    }
    // A later upload or detail request can fail. Persist each success immediately.
    let same_library = storage::library_owner() == Some(user_id);
    retry_edits(
        &mut api,
        &mut records,
        storage::pending(user_id)?,
        storage::cache_conflict,
        |edit, saved| {
            if !storage::acknowledge(edit, saved.filter(|_| same_library))? {
                return Err("Pending edit changed during sync".into());
            }
            Ok(())
        },
    )
    .await?;
    let (mut changes, needed) = plan(records, storage::states(user_id)?, full);
    changes.details = fetch_details(&mut api, &needed).await?;
    let count = changes.details.len() + changes.updated.len() + changes.removed.len();
    eprintln!(
        "[sync] {} details fetched, {} updated, {} removed",
        changes.details.len(),
        changes.updated.len(),
        changes.removed.len()
    );
    storage::apply(user_id, &changes)?;
    let mut missing = storage::missing_covers(user_id)?;
    if !missing.is_empty() {
        report(Status::Message("Loading covers…".into()));
        if fetch_covers(&client, &mut missing, report).await > 0 {
            storage::save_covers(user_id, &missing)?;
            return Ok(true);
        }
    }
    Ok(count > 0)
}

const COVER_CONCURRENCY: usize = 6;

async fn fetch_covers(
    client: &Client,
    entries: &mut [Entry],
    mut report: impl FnMut(Status),
) -> usize {
    let jobs = entries
        .iter_mut()
        .filter(|e| e.cover_data.is_none())
        .filter_map(|e| Some((e.cover_url.as_deref()?, &mut e.cover_data)))
        .collect::<Vec<_>>();
    let total = jobs.len();
    if total == 0 {
        return 0;
    }
    let mut pending = stream::iter(jobs)
        .map(|(url, data)| async move {
            *data = download_cover(client, url).await;
            data.is_some()
        })
        .buffer_unordered(COVER_CONCURRENCY);
    // Count finished requests, including missing images, but only persist successes.
    // Keep a large library from flooding the UI with individual cover events.
    let stride = total.div_ceil(100);
    let mut progress = |done| {
        report(Status::Progress {
            done,
            total,
            unit: "cover",
        })
    };
    progress(0);
    let mut saved = 0;
    let mut done = 0;
    while let Some(downloaded) = pending.next().await {
        saved += usize::from(downloaded);
        done += 1;
        if done == total || done % stride == 0 {
            progress(done);
        }
    }
    saved
}

pub async fn download_cover(client: &Client, url: &str) -> Option<String> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_owned();
    if !mime.starts_with("image/") {
        return None;
    }
    // Keep in sync with the raster decoder's encoded size limit.
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 6 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

const INDEX: &str = r#"query ($chunk: Int!, $userId: Int!) {
    Viewer { id }
    MediaListCollection(userId: $userId, type: ANIME, chunk: $chunk, perChunk: 500, sort: MEDIA_ID) {
        user { id name avatar { medium } }
        hasNextChunk
        lists { entries { id mediaId status progress EDIT_FIELDS } }
    }
}"#;

const DETAILS: &str = r#"query ($ids: [Int]) {
    Page(page: 1, perPage: 50) {
        media(type: ANIME, id_in: $ids) {
            id title { romaji english native } episodes coverImage { large color }
            season seasonYear format averageScore genres status
            startDate { year } description(asHtml: false)
            studios(isMain: true) { nodes { name } }
        }
    }
}"#;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Collection {
    user: Owner,
    has_next_chunk: bool,
    lists: Vec<Group>,
}

#[derive(serde::Deserialize)]
struct Avatar {
    medium: Option<String>,
}

#[derive(serde::Deserialize)]
struct Owner {
    avatar: Option<Avatar>,
    id: i64,
    name: String,
}

#[derive(serde::Deserialize)]
struct Group {
    entries: Vec<Record>,
}

#[derive(serde::Deserialize, PartialEq, Debug, Clone)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
    id: i32,
    media_id: i32,
    status: String,
    progress: i32,
}

async fn fetch_index(api: &mut Api<'_>, user_id: i64) -> AppResult<(HashMap<i32, Record>, Owner)> {
    let mut records = HashMap::new();
    for chunk in 1.. {
        let response = api
            .request(
                &format!("list chunk {chunk} ({} titles checked)", records.len()),
                json!({"query":INDEX.replace("EDIT_FIELDS",EDIT_FIELDS),"variables":{"chunk":chunk,"userId":user_id}}),
            )
            .await?;
        // The list may be public. Its owner alone cannot identify the token holder.
        let viewer = response["data"].get("Viewer").ok_or("Missing viewer")?;
        if viewer.is_null() {
            return Err(Failure::Unauthorized.into());
        }
        let viewer_id = viewer["id"].as_i64().ok_or("Missing viewer ID")?;
        if viewer_id != user_id {
            return Err(Failure::WrongAccount.into());
        }
        let collection: Collection =
            serde_json::from_value(response["data"]["MediaListCollection"].clone())?;
        if collection.user.id != user_id {
            return Err(Failure::WrongAccount.into());
        }
        let before = records.len();
        for record in collection.lists.into_iter().flat_map(|group| group.entries) {
            // Custom lists can repeat an entry already present in a status list.
            if let Some(previous) = records.get(&record.id) {
                if previous != &record {
                    return Err("List changed during sync. Please retry.".into());
                }
            } else {
                records.insert(record.id, record);
            }
        }
        if !collection.has_next_chunk {
            return Ok((records, collection.user));
        }
        if before == records.len() {
            return Err("AniList pagination did not advance".into());
        }
    }
    unreachable!()
}

fn plan(
    mut records: HashMap<i32, Record>,
    local: Vec<storage::State>,
    full: bool,
) -> (storage::Changes, Vec<Record>) {
    let mut changes = storage::Changes::default();
    changes.fields = records
        .values()
        .map(|r| (r.id, Value::Object(r.fields.clone()).to_string()))
        .collect();
    for state in local {
        if !records.contains_key(&state.id) {
            changes.removed.push(state.id);
        } else if !full {
            if let Some(record) = records.remove(&state.id)
                && (state.status != record.status || state.progress != record.progress)
            {
                changes.updated.push(storage::State {
                    id: record.id,
                    status: record.status,
                    progress: record.progress,
                });
            }
        }
    }
    (changes, records.into_values().collect())
}

async fn fetch_details(api: &mut Api<'_>, needed: &[Record]) -> AppResult<Vec<Entry>> {
    let mut updates = Vec::new();
    let total = needed.len();
    if total > 0 {
        (api.report)(Status::Progress {
            done: 0,
            total,
            unit: "title",
        });
    }
    for batch in needed.chunks(50) {
        let ids: Vec<_> = batch.iter().map(|r| r.media_id).collect();
        let response = api
            .request("details", json!({"query":DETAILS,"variables":{"ids":ids}}))
            .await?;
        let media = response["data"]["Page"]["media"]
            .as_array()
            .ok_or("Missing anime details")?;
        for record in batch {
            let item = media
                .iter()
                .find(|m| m["id"] == record.media_id)
                .ok_or("Incomplete anime details")?;
            updates.push(entry_from_media(record, item)?);
        }
        (api.report)(Status::Progress {
            done: updates.len(),
            total,
            unit: "title",
        });
    }
    Ok(updates)
}

fn entry_from_media(record: &Record, item: &Value) -> AppResult<Entry> {
    let title = item["title"]["romaji"]
        .as_str()
        .or_else(|| item["title"]["english"].as_str())
        .ok_or("Missing anime title")?;
    let cover_url = item["coverImage"]["large"].as_str().map(str::to_string);
    Ok(Entry {
        id: record.id,
        status: record.status.clone(),
        progress: record.progress,
        title: title.into(),
        episodes: item["episodes"].as_i64().map(|n| n as i32),
        cover_url,
        cover_data: None,
        details: item.to_string(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn added_title_uses_list_id_and_rejects_mismatched_confirmations() {
        let media = json!({"id":93,"title":{"romaji":"Test"},"mediaListEntry":null,"episodes":12,"coverImage":{"large":"cover","color":"#e04789"}});
        let saved =
            json!({"id":17,"userId":4,"mediaId":93,"status":"PLANNING","progress":0,"notes":null});
        assert!(added_entry(5, media.clone(), saved.clone()).is_err());
        assert!(added_entry(4, json!({"id":92}), saved.clone()).is_err());
        let (entry, fields) = added_entry(4, media, saved).unwrap();
        assert_eq!(entry.id, 17);
        assert_eq!(entry.cover_url.as_deref(), Some("cover"));
        assert_eq!(entry.episodes, Some(12));
        let details: Value = serde_json::from_str(&entry.details).unwrap();
        assert_eq!(details["id"], 93);
        assert_eq!(details["coverImage"]["color"], "#e04789");
        assert!(details.get("mediaListEntry").is_none());
        assert!(
            serde_json::from_str::<Value>(&fields)
                .unwrap()
                .get("notes")
                .is_some()
        );
    }

    #[test]
    fn queued_notes_merge_with_progress_in_both_orders() {
        let mut note = storage::Edit {
            user_id: 1,
            id: 2,
            progress: 3,
            patch: Some(json!({"notes":"A new note"}).to_string()),
        };
        let body = mutation(&note).unwrap();
        assert_eq!(body["variables"], json!({"id":2,"notes":"A new note"}));
        let query = body["query"].as_str().unwrap();
        assert!(query.contains("notes: $notes"));
        assert!(!query.contains("A new note"));
        let mut progress = storage::Edit {
            patch: None,
            ..note.clone()
        };
        note.merge(progress.values().unwrap()).unwrap();
        assert_eq!(mutation(&note).unwrap()["variables"]["progress"], 3);
        progress.progress = 4;
        progress.merge(note.values().unwrap()).unwrap();
        assert_eq!(
            mutation(&progress).unwrap()["variables"],
            json!({"id":2,"notes":"A new note","progress":4})
        );
    }

    fn no_conflict(_: &storage::Edit, _: &serde_json::Map<String, Value>) -> AppResult<()> {
        panic!("unexpected conflict")
    }

    pub(crate) fn retry_conflict(
        edit: storage::Edit,
        conflict: impl FnOnce(&storage::Edit, &serde_json::Map<String, Value>) -> AppResult<()>,
    ) {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let mut api = Api {
                    endpoint: "http://127.0.0.1:0",
                    client: &client,
                    token: "",
                    next: Instant::now(),
                    report: &mut |_| {},
                };
                let mut records = HashMap::from([(
                    17,
                    Record {
                        id: 17,
                        media_id: 93,
                        status: "CURRENT".into(),
                        progress: 5,
                        fields: serde_json::from_value(
                            json!({"startedAt":{"year":2026,"month":12,"day":28}}),
                        )
                        .unwrap(),
                    },
                )]);
                let error = retry_edits(&mut api, &mut records, vec![edit], conflict, |_, _| {
                    panic!("must remain pending")
                })
                .await
                .unwrap_err();
                assert!(error.to_string().contains("pending"));
                assert_eq!(records[&17].progress, 5);
            });
    }

    #[test]
    fn retried_progress_applies_anilist_completion_and_rewatch_count() {
        // A legacy progress-only edit can still be completed by AniList.
        retry_completion(None, json!({"id":17,"progress":6}));
        retry_completion(
            Some(json!({"progress":6,"status":"COMPLETED","repeat":3})),
            json!({"id":17,"progress":6,"status":"COMPLETED","repeat":3}),
        );
        retry_completion(
            Some(
                json!({"progress":6,"status":"COMPLETED","completedAt":{"year":2026,"month":12,"day":26}}),
            ),
            json!({"id":17,"progress":6,"status":"COMPLETED","completedAt":{"year":2026,"month":12,"day":26}}),
        );
    }

    fn read_request(socket: &std::net::TcpStream) -> Value {
        let mut reader = BufReader::new(socket);
        let mut size = 0;
        for line in reader.by_ref().lines() {
            let line = line.unwrap().to_lowercase();
            if line.is_empty() {
                break;
            }
            if let Some(len) = line.strip_prefix("content-length: ") {
                size = len.parse().unwrap();
            }
        }
        let mut body = vec![0; size];
        reader.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    pub(crate) fn retry_movie(
        edit: storage::Edit,
        confirm: impl FnMut(&storage::Edit, Option<&storage::ProgressResult>) -> AppResult<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let request = read_request(&socket);
            let day = json!({"year":2026,"month":12,"day":27});
            assert_eq!(
                request["variables"],
                json!({"id":1,"progress":1,"status":"COMPLETED","startedAt":day,"completedAt":day})
            );
            // Only apply fields actually supplied to the mutation.
            let mut saved = json!({"id":1,"userId":7,"progress":0,"status":"PLANNING","repeat":0,"startedAt":null,"completedAt":null});
            let query = request["query"].as_str().unwrap();
            for key in ["progress", "status", "startedAt", "completedAt"] {
                if query.contains(&format!("{key}: ${key}")) {
                    saved[key] = request["variables"][key].clone();
                }
            }
            let result = json!({"data":{"SaveMediaListEntry":saved}});
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{result}"
            )
            .unwrap();
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let mut api = Api {
                    endpoint: &endpoint,
                    client: &client,
                    token: "",
                    next: Instant::now(),
                    report: &mut |_| {},
                };
                let mut records = HashMap::from([(
                    1,
                    Record {
                        id: 1,
                        media_id: 93,
                        status: "PLANNING".into(),
                        progress: 0,
                        fields: Default::default(),
                    },
                )]);
                retry_edits(&mut api, &mut records, vec![edit], no_conflict, confirm)
                    .await
                    .unwrap();
                assert_eq!(records[&1].status, "COMPLETED");
            });
        server.join().unwrap();
    }

    fn retry_completion(patch: Option<Value>, expected: Value) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for result in [
                json!({"errors":[{"message":"unavailable"}]}),
                json!({"data":{"SaveMediaListEntry":{"id":17,"userId":4,"progress":6,"status":"COMPLETED","repeat":3,"completedAt":{"year":2026,"month":12,"day":26},"startedAt":null}}}),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let request = read_request(&socket);
                assert_eq!(request["variables"], expected);
                assert!(
                    request["query"]
                        .as_str()
                        .unwrap()
                        .contains("completedAt { year month day }")
                );
                assert!(request["query"].as_str().unwrap().contains("status repeat"));
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{result}"
                )
                .unwrap();
            }
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let edit = storage::Edit {
                    patch: patch.map(|value| value.to_string()),
                    user_id: 4,
                    id: 17,
                    progress: 6,
                };
                let mut records = HashMap::from([(
                    17,
                    Record {
                        fields: Default::default(),
                        id: 17,
                        media_id: 93,
                        status: "CURRENT".into(),
                        progress: 5,
                    },
                )]);
                let mut api = Api {
                    endpoint: &endpoint,
                    client: &client,
                    token: "",
                    next: Instant::now(),
                    report: &mut |_| {},
                };
                let mut confirmed = vec![];
                let mut confirm = |e: &storage::Edit, result: Option<&storage::ProgressResult>| {
                    let result = result.unwrap();
                    confirmed.push((e.id, result.status.clone(), result.repeat));
                    Ok(())
                };
                assert!(
                    retry_edits(
                        &mut api,
                        &mut records,
                        vec![edit.clone()],
                        no_conflict,
                        &mut confirm
                    )
                    .await
                    .is_err()
                );
                assert_eq!(records[&17].progress, 5);
                api.next = Instant::now();
                retry_edits(
                    &mut api,
                    &mut records,
                    vec![edit.clone()],
                    no_conflict,
                    &mut confirm,
                )
                .await
                .unwrap();
                assert_eq!(records[&17].progress, 6);
                assert_eq!(records[&17].status, "COMPLETED");
                assert_eq!(records[&17].fields["repeat"], 3);
                assert_eq!(records[&17].fields["completedAt"]["day"], 26);
                // After a lost response, an already matching snapshot needs no network call.
                retry_edits(
                    &mut api,
                    &mut records,
                    vec![edit],
                    no_conflict,
                    &mut confirm,
                )
                .await
                .unwrap();
                assert_eq!(
                    confirmed,
                    [(17, "COMPLETED".into(), 3), (17, "COMPLETED".into(), 3)]
                );
            });
        server.join().unwrap();
    }

    #[test]
    fn legacy_credentials_keep_the_id_without_a_name() {
        let old = json!({"user_id":42,"token":""});
        let account = Account::decode(old.to_string());
        assert_eq!(account.user_id, Some(42));
        assert_eq!(account.username, None);
    }

    #[test]
    fn only_a_verified_viewer_replaces_saved_credentials() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for viewer in [
                Value::Null,
                json!({"id":8,"name":"Example","avatar":{"medium":"https://example.org/avatar.jpg"}}),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut size = 0;
                for line in reader.by_ref().lines() {
                    let line = line.unwrap().to_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(len) = line.strip_prefix("content-length: ") {
                        size = len.parse().unwrap();
                    }
                }
                reader.read_exact(&mut vec![0; size]).unwrap();
                let data = json!({"data":{"Viewer":viewer}});
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{data}").unwrap();
            }
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let mut stored_id = Some(42);
                for expected in [42, 8] {
                    let mut api = Api {
                        endpoint: &endpoint,
                        client: &client,
                        token: "",
                        next: Instant::now(),
                        report: &mut |_| {},
                    };
                    let result = verify_and_save(&mut api, |_, _, secret| {
                        let account = Account::decode(secret.into());
                        assert_eq!(account.username.as_deref(), Some("Example"));
                        assert_eq!(
                            account.avatar_url.as_deref(),
                            Some("https://example.org/avatar.jpg")
                        );
                        stored_id = account.user_id;
                        Ok(())
                    })
                    .await;
                    assert_eq!(result.is_ok(), expected == 8);
                    assert_eq!(stored_id, Some(expected));
                }
            });
        server.join().unwrap();
    }

    #[test]
    fn incremental_plan_only_downloads_new_titles() {
        let records: HashMap<_, _> = (1..=3)
            .map(|id| {
                (
                    id,
                    Record {
                        fields: Default::default(),
                        id,
                        media_id: id + 10,
                        status: "CURRENT".into(),
                        progress: 3,
                    },
                )
            })
            .collect();
        let local = || {
            vec![
                storage::State {
                    id: 1,
                    status: "CURRENT".into(),
                    progress: 3,
                },
                storage::State {
                    id: 2,
                    status: "PAUSED".into(),
                    progress: 1,
                },
                storage::State {
                    id: 4,
                    status: "PLANNING".into(),
                    progress: 0,
                },
            ]
        };
        let (delta, needed) = plan(records.clone(), local(), false);
        assert_eq!(delta.removed, [4]);
        assert_eq!(delta.updated.len(), 1);
        assert_eq!(delta.updated[0].id, 2);
        assert_eq!(delta.updated[0].progress, 3);
        assert_eq!(needed, [records[&3].clone()]);
        let (delta, needed) = plan(records, local(), true);
        assert_eq!(delta.removed, [4]);
        assert_eq!(needed.len(), 3);
    }

    #[test]
    fn incomplete_chunk_cannot_be_treated_as_an_empty_list() {
        for value in [
            json!({"user":{"id":1,"name":"Example"},"lists":[]}),
            json!({"user":{"id":1,"name":"Example"},"lists":[{"entries":null}],"hasNextChunk":false}),
        ] {
            assert!(serde_json::from_value::<Collection>(value).is_err());
        }
    }

    #[test]
    fn detail_progress_counts_complete_batches_including_the_last_partial_batch() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for mut socket in listener.incoming().take(2).map(Result::unwrap) {
                let request = read_request(&socket);
                let media: Vec<_> = request["variables"]["ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| json!({"id":id,"title":{"romaji":"Example"}}))
                    .collect();
                let body = json!({"data":{"Page":{"media":media}}});
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nX-RateLimit-Limit: 60\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        let needed: Vec<_> = (1..=53)
            .map(|id| Record {
                id,
                media_id: id,
                progress: 0,
                status: "PLANNING".into(),
                fields: Default::default(),
            })
            .collect();
        let mut counts = Vec::new();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let mut api = Api {
                    endpoint: &endpoint,
                    token: "",
                    client: &client,
                    next: Instant::now(),
                    report: &mut |status| {
                        if let Status::Progress { done, total, unit } = status {
                            counts.push((done, total, unit));
                        }
                    },
                };
                assert_eq!(fetch_details(&mut api, &needed).await.unwrap().len(), 53);
            });
        server.join().unwrap();
        assert_eq!(
            counts,
            [(0, 53, "title"), (50, 53, "title"), (53, 53, "title")]
        );
    }

    #[test]
    fn missing_covers_download_together_and_cached_covers_are_skipped() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let mut entries: Vec<_> = (0..=COVER_CONCURRENCY)
            .map(|id| Entry {
                id: id as i32,
                status: String::new(),
                title: String::new(),
                progress: 0,
                episodes: None,
                cover_url: Some(url.clone()),
                cover_data: None,
                details: String::new(),
            })
            .collect();
        entries[0].cover_data = Some("cached".into());
        let server = std::thread::spawn(move || {
            // Withhold all responses until the whole batch is in flight.
            let sockets: Vec<_> = listener
                .incoming()
                .take(COVER_CONCURRENCY)
                .map(Result::unwrap)
                .collect();
            for mut socket in sockets {
                for line in BufReader::new(&socket).lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx").unwrap();
            }
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let mut progress = Vec::new();
                let count = tokio::time::timeout(
                    Duration::from_secs(5),
                    fetch_covers(&client, &mut entries, |s| progress.push(s)),
                )
                .await
                .unwrap();
                assert_eq!(count, COVER_CONCURRENCY);
                assert_eq!(
                    progress,
                    (0..=COVER_CONCURRENCY)
                        .map(|done| Status::Progress {
                            done,
                            total: COVER_CONCURRENCY,
                            unit: "cover"
                        })
                        .collect::<Vec<_>>()
                );
            });
        server.join().unwrap();
        assert_eq!(entries[0].cover_data.as_deref(), Some("cached"));
        assert!(
            entries[1..]
                .iter()
                .all(|e| e.cover_data.as_deref() == Some("data:image/png;base64,eA=="))
        );
    }

    #[test]
    fn cooldown_respects_server_and_handles_missing_headers() {
        let mut headers = HeaderMap::new();
        assert_eq!(cooldown(&headers, 100), 60);
        headers.insert("retry-after", "8".parse().unwrap());
        assert_eq!(cooldown(&headers, 100), 8);
        headers.insert("x-ratelimit-reset", "115".parse().unwrap());
        assert_eq!(cooldown(&headers, 100), 15);
    }

    #[test]
    fn reconnecting_with_plain_token_clears_cached_id() {
        let cached = Account {
            token: String::new(),
            user_id: Some(42),
            username: None,
            avatar_url: None,
        };
        assert_eq!(
            Account::decode(serde_json::to_string(&cached).unwrap()).user_id,
            Some(42)
        );
        assert_eq!(Account::decode(String::new()).user_id, None);
    }

    #[test]
    fn offline_and_timeout_do_not_reject_saved_access() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_millis(500))
                    .build()
                    .unwrap();
                let mut api = Api {
                    endpoint: &endpoint,
                    client: &client,
                    token: "",
                    next: Instant::now(),
                    report: &mut |_| {},
                };
                // The socket listens but never responds. Closing it then refuses the next request.
                let timeout = viewer(&mut api).await.err().unwrap();
                assert_eq!(timeout.downcast_ref::<Failure>(), Some(&Failure::Timeout));
                drop(listener);
                let offline = viewer(&mut api).await.err().unwrap();
                assert_eq!(offline.downcast_ref::<Failure>(), Some(&Failure::Offline));
            });
    }

    #[test]
    fn only_authorization_failures_ask_for_reconnection() {
        let cases = [
            (401, json!({}), "Reconnect"),
            (
                200,
                json!({"errors":[{"message":"Access token has been revoked."}]}),
                "Reconnect",
            ),
            (
                200,
                json!({"errors":[{"message":"Access token has expired."}]}),
                "Reconnect",
            ),
            (200, json!({"errors":[{"status":429}]}), "rate limit"),
            (
                200,
                json!({"errors":[{"status":401,"message":"private response"}]}),
                "Reconnect",
            ),
            (
                200,
                json!({"errors":[{"message":"Invalid token."}]}),
                "Reconnect",
            ),
            (
                400,
                json!({"errors":[{"extensions":{"code":"UNAUTHENTICATED"}}]}),
                "Reconnect",
            ),
            (403, json!({"errors":[{"message":"Forbidden"}]}), "request"),
            (
                200,
                json!({"errors":[{"message":"private response"}]}),
                "request",
            ),
            (408, json!({}), "timed out"),
            (429, json!({}), "rate limit"),
            (503, json!({"errors":[{"status":401}]}), "unavailable"),
        ];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let count = cases.len();
        let server = std::thread::spawn(move || {
            for (status, data, _) in &cases {
                let (mut socket, _) = listener.accept().unwrap();
                read_request(&socket);
                write!(
                    socket,
                    "HTTP/1.1 {status} Test\r\nConnection: close\r\n\r\n{data}"
                )
                .unwrap();
            }
            cases
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let mut messages = vec![];
                for _ in 0..count {
                    let mut api = Api {
                        endpoint: &endpoint,
                        client: &client,
                        token: "",
                        next: Instant::now(),
                        report: &mut |_| {},
                    };
                    messages.push(
                        api.send("fixture", json!({}), 0)
                            .await
                            .unwrap_err()
                            .downcast::<Failure>()
                            .unwrap()
                            .guidance(),
                    );
                }
                for ((status, _, expected), message) in
                    server.join().unwrap().into_iter().zip(messages)
                {
                    assert!(message.contains(expected), "HTTP {status}: {message}");
                    assert!(!message.contains("private response"));
                }
            });
    }

    #[test]
    fn public_list_requires_the_authenticated_viewer_before_retrying_edits() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for identity in [Value::Null, json!({"id":8}), json!({"id":7})] {
                let (mut socket, _) = listener.accept().unwrap();
                let request = read_request(&socket);
                assert_eq!(request["variables"]["userId"], 7);
                let data = json!({"data":{"Viewer":identity,"MediaListCollection":{
                    "user":{"id":7,"name":"Example"},"hasNextChunk":false,"lists":[]
                }}});
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{data}").unwrap();
                assert!(request["query"].as_str().unwrap().contains("Viewer"));
            }
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                for allowed in [false, false, true] {
                    let mut api = Api {
                        endpoint: &endpoint,
                        client: &client,
                        token: "",
                        next: Instant::now(),
                        report: &mut |_| {},
                    };
                    assert_eq!(fetch_index(&mut api, 7).await.is_ok(), allowed);
                }
            });
        server.join().unwrap();
    }

    #[test]
    fn rate_limit_retries_only_the_interrupted_page() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (page, limited) in [(1, false), (2, true), (2, false)] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut size = 0;
                for line in reader.by_ref().lines() {
                    let line = line.unwrap().to_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(len) = line.strip_prefix("content-length: ") {
                        size = len.parse().unwrap();
                    }
                }
                let mut body = vec![0; size];
                reader.read_exact(&mut body).unwrap();
                let request: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(request["variables"]["chunk"], page);
                let status = if limited {
                    "429 Too Many Requests"
                } else {
                    "200 OK"
                };
                let group =
                    json!({"entries":[{"id":page,"mediaId":page,"progress":2,"status":"CURRENT"}]});
                let data = json!({"data":{"Viewer":{"id":1},"MediaListCollection":{"user":{"id":1,"name":"Example"},"hasNextChunk":page==1,"lists":[group,group]}}});
                write!(socket,"HTTP/1.1 {status}\r\nConnection: close\r\nRetry-After: 1\r\nX-RateLimit-Limit: 60\r\n\r\n{data}").unwrap();
            }
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = Client::builder().no_proxy().build().unwrap();
                let start = Instant::now();
                let mut api = Api {
                    client: &client,
                    endpoint: &endpoint,
                    token: "",
                    next: start,
                    report: &mut |_| {},
                };
                let (entries, owner) =
                    tokio::time::timeout(Duration::from_secs(8), fetch_index(&mut api, 1))
                        .await
                        .unwrap()
                        .unwrap();
                assert_eq!(owner.name, "Example");
                assert!(owner.avatar.is_none());
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[&1].id, 1);
                assert_eq!(entries[&2].id, 2);
                assert!(start.elapsed() >= Duration::from_secs(2));
            });
        server.join().unwrap();
    }
}
