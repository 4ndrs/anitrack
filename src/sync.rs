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
}

impl Account {
    fn decode(secret: String) -> Self {
        // Older versions and freshly connected accounts store just the token.
        serde_json::from_str(&secret).unwrap_or(Self {
            token: secret,
            user_id: None,
        })
    }
}

fn credentials() -> AppResult<keyring::Entry> {
    Ok(keyring::Entry::new("anitrack", "anilist")?)
}
pub fn has_token() -> bool {
    credentials().and_then(|e| Ok(e.get_password()?)).is_ok()
}
pub fn save_token(token: &str) -> AppResult<()> {
    let token = token.trim();
    if token.is_empty() || token.starts_with('{') {
        return Err("Please paste an access token".into());
    }
    credentials()?.set_password(token)?;
    Ok(())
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
        for attempt in 0..=3 {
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
        Err(
            format!("AniList is still rate limiting {label} after 3 retries. Try again later.")
                .into(),
        )
    }
}

pub async fn refresh(full: bool, mut report: impl FnMut(String)) -> AppResult<bool> {
    let key = credentials()?;
    let account = Account::decode(key.get_password()?);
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
        let viewer = api
            .request("account", json!({"query":"query { Viewer { id } }"}))
            .await?;
        let id = viewer["data"]["Viewer"]["id"]
            .as_i64()
            .ok_or("AniList returned no user ID")?;
        // Never overwrite a different account connected during the lookup.
        if key.get_password().ok().as_ref() == Some(&account.token) {
            let secret = serde_json::to_string(&Account {
                token: account.token.clone(),
                user_id: Some(id),
            })?;
            if key.set_password(&secret).is_err() {
                eprintln!("[sync] Could not cache user ID");
            }
        }
        id
    };
    let records = fetch_index(&mut api, user_id).await?;
    let (mut changes, needed) = plan(records, storage::states()?, full);
    changes.details = fetch_details(&mut api, &needed).await?;
    let count = changes.details.len() + changes.updated.len() + changes.removed.len();
    eprintln!(
        "[sync] {} details fetched, {} updated, {} removed",
        changes.details.len(),
        changes.updated.len(),
        changes.removed.len()
    );
    storage::apply(&changes)?;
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
        user { id }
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

async fn fetch_index(api: &mut Api<'_>, user_id: i64) -> AppResult<HashMap<i32, Record>> {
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
            return Ok(records);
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
            json!({"user":{"id":1},"lists":[]}),
            json!({"user":{"id":1},"lists":[{"entries":null}],"hasNextChunk":false}),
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
                let data = json!({"data":{"MediaListCollection":{"user":{"id":1},"hasNextChunk":page==1,"lists":[group,group]}}});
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
                let entries =
                    tokio::time::timeout(Duration::from_secs(8), fetch_index(&mut api, 1))
                        .await
                        .unwrap()
                        .unwrap();
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[&1].id, 1);
                assert_eq!(entries[&2].id, 2);
                assert!(start.elapsed() >= Duration::from_secs(2));
            });
        server.join().unwrap();
    }
}
