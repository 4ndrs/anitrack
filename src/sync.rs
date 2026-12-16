use crate::storage::{self, AppResult, Entry};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use reqwest::{Client, StatusCode, header::HeaderMap};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, sleep_until};

const API: &str = "https://graphql.anilist.co";
#[derive(serde::Serialize, serde::Deserialize)]
struct Account {
    token: String,
    user_id: Option<i64>,
    username: Option<String>,
}

impl Account {
    fn decode(secret: String) -> Self {
        // Older versions and freshly connected accounts store just the token.
        serde_json::from_str(&secret).unwrap_or(Self {
            token: secret,
            user_id: None,
            username: None,
        })
    }
}

fn credentials() -> AppResult<keyring::Entry> {
    Ok(keyring::Entry::new("anitrack", "anilist")?)
}

#[derive(Clone, PartialEq)]
pub struct Profile {
    pub name: Option<String>,
    pub id: Option<i64>,
}

pub fn saved_profile() -> Option<Profile> {
    let account = Account::decode(credentials().ok()?.get_password().ok()?);
    Some(Profile {
        name: account.username,
        id: account.user_id,
    })
}

async fn viewer(api: &mut Api<'_>) -> AppResult<Owner> {
    let response = api
        .request("account", json!({"query":"query { Viewer { id name } }"}))
        .await?;
    let owner: Owner = serde_json::from_value(response["data"]["Viewer"].clone())?;
    if owner.id <= 0 || owner.name.trim().is_empty() {
        return Err("AniList returned incomplete account information".into());
    }
    Ok(owner)
}

pub async fn connect(token: &str, mut report: impl FnMut(String)) -> AppResult<Profile> {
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
    verify_and_save(&mut api, |secret| {
        credentials()?.set_password(secret)?;
        Ok(())
    })
    .await
}

async fn verify_and_save(
    api: &mut Api<'_>,
    save: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<Profile> {
    let owner = viewer(api).await?;
    let account = Account {
        token: api.token.into(),
        user_id: Some(owner.id),
        username: Some(owner.name),
    };
    save(&serde_json::to_string(&account)?)?;
    Ok(Profile {
        name: account.username,
        id: account.user_id,
    })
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

struct Api<'a> {
    endpoint: &'a str,
    client: &'a Client,
    token: &'a str,
    next: Instant,
    report: &'a mut dyn FnMut(String),
}

impl Api<'_> {
    async fn request(&mut self, label: &str, body: Value) -> AppResult<Value> {
        self.send(label, body, 3).await
    }

    async fn send(&mut self, label: &str, body: Value, retries: u32) -> AppResult<Value> {
        for attempt in 0..=retries {
            let wait = self.next.saturating_duration_since(Instant::now());
            if wait >= Duration::from_secs(3) {
                (self.report)(format!(
                    "Rate limited. Waiting {}s before {label}…",
                    wait.as_secs_f64().ceil()
                ));
            }
            sleep_until(self.next).await;
            (self.report)(format!("Fetching {label}…"));
            eprintln!("[sync] Fetching {label}, attempt {}", attempt + 1);
            let response = self
                .client
                .post(self.endpoint)
                .bearer_auth(self.token)
                .json(&body)
                .send()
                .await?;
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
            if !limited {
                let value: Value = response.error_for_status()?.json().await?;
                if value.get("errors").is_some() {
                    return Err(format!("AniList returned a GraphQL error fetching {label}").into());
                }
                return Ok(value);
            }
        }
        Err(format!("AniList is still rate limiting {label}. Please try again later.").into())
    }
}

const SAVE_PROGRESS: &str = r#"mutation ($id: Int!, $progress: Int!) {
    SaveMediaListEntry(id: $id, progress: $progress) { id userId progress }
}"#;

async fn upload(api: &mut Api<'_>, edit: storage::Edit) -> AppResult<()> {
    let response = api
        .send(
            "episode progress",
            json!({
                "query": SAVE_PROGRESS, "variables": {"id":edit.id,"progress":edit.progress}
            }),
            0,
        )
        .await?;
    let saved = &response["data"]["SaveMediaListEntry"];
    if saved["id"] != edit.id
        || saved["userId"] != edit.user_id
        || saved["progress"] != edit.progress
    {
        return Err("AniList did not confirm the requested progress".into());
    }
    Ok(())
}

pub async fn send_edit(edit: storage::Edit, next: &mut Instant) -> AppResult<()> {
    let account = Account::decode(credentials()?.get_password()?);
    if account.user_id != Some(edit.user_id) {
        return Err("Sync the correct account first".into());
    }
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
    result?;
    storage::acknowledge(edit)
}

// Reconcile against the fetched snapshot before planning local writes. A response
// lost after a successful mutation needs no second write.
async fn retry_progress(
    api: &mut Api<'_>,
    records: &mut HashMap<i32, Record>,
    edits: Vec<storage::Edit>,
    mut confirm: impl FnMut(storage::Edit) -> AppResult<()>,
) -> AppResult<()> {
    for edit in edits {
        let Some(record) = records.get_mut(&edit.id) else {
            // Never recreate an entry removed on AniList.
            continue;
        };
        if record.progress != edit.progress {
            upload(api, edit).await?;
            record.progress = edit.progress;
        }
        confirm(edit)?;
    }
    Ok(())
}

pub async fn refresh(full: bool, mut report: impl FnMut(String)) -> AppResult<bool> {
    let key = credentials()?;
    let original = key.get_password()?;
    let account = Account::decode(original.clone());
    let client = Client::builder().user_agent("anitrack/0.1").build()?;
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
    let (mut records, name) = fetch_index(&mut api, user_id).await?;
    // Backfill older credentials and pick up renames without another API request.
    if account.username.as_ref() != Some(&name)
        && key.get_password().ok().as_ref() == Some(&original)
    {
        let updated = Account {
            token: account.token.clone(),
            user_id: Some(user_id),
            username: Some(name),
        };
        if key.set_password(&serde_json::to_string(&updated)?).is_err() {
            eprintln!("[sync] Could not update cached profile");
        }
    }
    retry_progress(
        &mut api,
        &mut records,
        storage::pending(user_id)?,
        storage::acknowledge,
    )
    .await?;
    let (mut changes, needed) = plan(records, storage::states()?, full);
    changes.details = fetch_details(&mut api, &needed).await?;
    let count = changes.details.len() + changes.updated.len() + changes.removed.len();
    eprintln!(
        "[sync] {} details fetched, {} updated, {} removed",
        changes.details.len(),
        changes.updated.len(),
        changes.removed.len()
    );
    storage::apply(user_id, &changes)?;
    let mut missing = storage::missing_covers()?;
    if !missing.is_empty() {
        report(format!("Fetching {} missing covers…", missing.len()));
        if fetch_covers(&client, &mut missing).await > 0 {
            storage::save_covers(&missing)?;
            return Ok(true);
        }
    }
    Ok(count > 0)
}

const COVER_CONCURRENCY: usize = 6;

async fn fetch_covers(client: &Client, entries: &mut [Entry]) -> usize {
    let jobs = entries
        .iter_mut()
        .filter(|e| e.cover_data.is_none() && e.cover_url.is_some())
        .map(|entry| async move {
            entry.cover_data = download_cover(client, entry.cover_url.as_deref()?).await;
            entry.cover_data.as_ref().map(|_| ())
        });
    stream::iter(jobs)
        .buffer_unordered(COVER_CONCURRENCY)
        .filter_map(std::future::ready)
        .count()
        .await
}

async fn download_cover(client: &Client, url: &str) -> Option<String> {
    let response = client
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
    let bytes = response.bytes().await.ok()?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

const INDEX: &str = r#"query ($chunk: Int!, $userId: Int!) {
    MediaListCollection(userId: $userId, type: ANIME, chunk: $chunk, perChunk: 500, sort: MEDIA_ID) {
        user { id name }
        hasNextChunk
        lists { entries { id mediaId status progress } }
    }
}"#;

const DETAILS: &str = r#"query ($ids: [Int]) {
    Page(page: 1, perPage: 50) {
        media(type: ANIME, id_in: $ids) {
            id title { romaji english } episodes coverImage { large }
            season seasonYear format averageScore genres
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
struct Owner {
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
    id: i32,
    media_id: i32,
    status: String,
    progress: i32,
}

async fn fetch_index(api: &mut Api<'_>, user_id: i64) -> AppResult<(HashMap<i32, Record>, String)> {
    let mut records = HashMap::new();
    for chunk in 1.. {
        let response = api
            .request(
                &format!("list chunk {chunk} ({} titles checked)", records.len()),
                json!({"query":INDEX,"variables":{"chunk":chunk,"userId":user_id}}),
            )
            .await?;
        let collection: Collection =
            serde_json::from_value(response["data"]["MediaListCollection"].clone())?;
        if collection.user.id != user_id {
            return Err("Unexpected AniList account".into());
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
            return Ok((records, collection.user.name));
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
    for batch in needed.chunks(50) {
        let ids: Vec<_> = batch.iter().map(|r| r.media_id).collect();
        let response = api
            .request(
                &format!("details for {} titles", ids.len()),
                json!({"query":DETAILS,"variables":{"ids":ids}}),
            )
            .await?;
        let media = response["data"]["Page"]["media"]
            .as_array()
            .ok_or("Missing anime details")?;
        for record in batch {
            let item = media
                .iter()
                .find(|m| m["id"] == record.media_id)
                .ok_or("Incomplete anime details")?;
            let title = item["title"]["romaji"]
                .as_str()
                .or_else(|| item["title"]["english"].as_str())
                .ok_or("Missing anime title")?;
            let cover_url = item["coverImage"]["large"].as_str().map(str::to_string);
            updates.push(Entry {
                id: record.id,
                status: record.status.clone(),
                progress: record.progress,
                title: title.into(),
                episodes: item["episodes"].as_i64().map(|n| n as i32),
                cover_url,
                cover_data: None,
                details: item.to_string(),
            });
        }
    }
    Ok(updates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn failed_progress_is_retried_without_changing_other_fields() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for result in [
                json!({"errors":[{"message":"unavailable"}]}),
                json!({"data":{"SaveMediaListEntry":{"id":17,"userId":4,"progress":6}}}),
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
                let mut body = vec![0; size];
                reader.read_exact(&mut body).unwrap();
                let request: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(request["variables"], json!({"id":17,"progress":6}));
                assert!(!request["query"].as_str().unwrap().contains("status"));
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
                    user_id: 4,
                    id: 17,
                    progress: 6,
                };
                let mut records = HashMap::from([(
                    17,
                    Record {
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
                assert!(
                    retry_progress(&mut api, &mut records, vec![edit], |e| {
                        confirmed.push(e);
                        Ok(())
                    })
                    .await
                    .is_err()
                );
                assert!(confirmed.is_empty());
                assert_eq!(records[&17].progress, 5);
                api.next = Instant::now();
                retry_progress(&mut api, &mut records, vec![edit], |e| {
                    confirmed.push(e);
                    Ok(())
                })
                .await
                .unwrap();
                assert_eq!(confirmed, [edit]);
                assert_eq!(records[&17].progress, 6);
                // After a lost response, an already matching snapshot needs no network call.
                retry_progress(&mut api, &mut records, vec![edit], |_| Ok(()))
                    .await
                    .unwrap();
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
            for viewer in [Value::Null, json!({"id":8,"name":"Example"})] {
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
                    let result = verify_and_save(&mut api, |secret| {
                        let account = Account::decode(secret.into());
                        assert_eq!(account.username.as_deref(), Some("Example"));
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
                let count = tokio::time::timeout(
                    Duration::from_secs(5),
                    fetch_covers(&client, &mut entries),
                )
                .await
                .unwrap();
                assert_eq!(count, COVER_CONCURRENCY);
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
        };
        assert_eq!(
            Account::decode(serde_json::to_string(&cached).unwrap()).user_id,
            Some(42)
        );
        assert_eq!(Account::decode(String::new()).user_id, None);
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
                let data = json!({"data":{"MediaListCollection":{"user":{"id":1,"name":"Example"},"hasNextChunk":page==1,"lists":[group,group]}}});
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
                let (entries, name) =
                    tokio::time::timeout(Duration::from_secs(8), fetch_index(&mut api, 1))
                        .await
                        .unwrap()
                        .unwrap();
                assert_eq!(name, "Example");
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[&1].id, 1);
                assert_eq!(entries[&2].id, 2);
                assert!(start.elapsed() >= Duration::from_secs(2));
            });
        server.join().unwrap();
    }
}
