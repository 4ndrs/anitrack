use crate::storage::{self, AppResult, Entry};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use reqwest::{Client, StatusCode, header::HeaderMap};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, sleep_until};

const API: &str = "https://graphql.anilist.co";
const LIST: &str = r#"query ($page: Int!, $userId: Int!) {
    Page(page: $page, perPage: 50) {
        pageInfo { hasNextPage }
        mediaList(userId: $userId, type: ANIME) {
            id status progress
            media {
                id title { romaji english } episodes coverImage { large }
                season seasonYear format averageScore genres
            }
        }
    }
}"#;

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

pub async fn refresh(mut report: impl FnMut(String)) -> AppResult<()> {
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
    let old: HashMap<i32, Entry> = storage::load()?.into_iter().map(|e| (e.id, e)).collect();
    let mut all = fetch_pages(&mut api, user_id, &old).await?;
    // Commit list data before downloading covers, so a large library is usable promptly.
    storage::replace(&all)?;
    eprintln!("[sync] Saved {} titles, fetching missing covers", all.len());
    report(format!("{} titles saved. Fetching covers…", all.len()));
    if fetch_covers(&client, &mut all).await > 0 {
        storage::replace(&all)?;
    }
    Ok(())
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

async fn fetch_pages(
    api: &mut Api<'_>,
    user_id: i64,
    old: &HashMap<i32, Entry>,
) -> AppResult<Vec<Entry>> {
    let mut all = Vec::new();
    let mut page = 1;
    loop {
        let response = api
            .request(
                &format!("page {page} ({} titles loaded)", all.len()),
                json!({"query":LIST,"variables":{"page":page,"userId":user_id}}),
            )
            .await?;
        let data = &response["data"]["Page"];
        let list = data["mediaList"]
            .as_array()
            .ok_or("AniList returned an incomplete list")?;
        for item in list {
            let media = &item["media"];
            let id = item["id"].as_i64().ok_or("Missing list entry ID")? as i32;
            let title = media["title"]["romaji"]
                .as_str()
                .or_else(|| media["title"]["english"].as_str())
                .unwrap_or("Untitled")
                .to_string();
            let cover_url = media["coverImage"]["large"].as_str().map(str::to_string);
            let cover_data = old
                .get(&id)
                .filter(|e| e.cover_url == cover_url)
                .and_then(|e| e.cover_data.clone());
            all.push(Entry {
                id,
                status: item["status"].as_str().ok_or("Missing status")?.into(),
                title,
                progress: item["progress"].as_i64().unwrap_or(0) as i32,
                episodes: media["episodes"].as_i64().map(|v| v as i32),
                cover_url,
                cover_data,
                details: media.to_string(),
            });
        }
        match data["pageInfo"]["hasNextPage"].as_bool() {
            Some(true) => page += 1,
            Some(false) => break,
            None => return Err("AniList returned incomplete pagination".into()),
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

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
                assert_eq!(request["variables"]["page"], page);
                let status = if limited {
                    "429 Too Many Requests"
                } else {
                    "200 OK"
                };
                let data = json!({"data":{"Page":{"pageInfo":{"hasNextPage":page==1},"mediaList":[{"id":page,"status":"CURRENT"}]}}});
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
                let entries = tokio::time::timeout(
                    Duration::from_secs(8),
                    fetch_pages(&mut api, 1, &HashMap::new()),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2]);
                assert!(start.elapsed() >= Duration::from_secs(2));
            });
        server.join().unwrap();
    }
}
