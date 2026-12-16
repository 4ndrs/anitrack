use crate::storage::{self, AppResult, Entry};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::collections::HashMap;

fn credentials() -> AppResult<keyring::Entry> { Ok(keyring::Entry::new("anitrack", "anilist")?) }
pub fn has_token() -> bool { credentials().and_then(|e| Ok(e.get_password()?)).is_ok() }
pub fn save_token(token: &str) -> AppResult<()> {
    if token.trim().is_empty() { return Err("Please paste an access token".into()); }
    credentials()?.set_password(token.trim())?; Ok(())
}
pub async fn refresh() -> AppResult<()> {
    let token = credentials()?.get_password()?;
    let client = reqwest::Client::builder().user_agent("anitrack/0.1").build()?;
    let query = r#"query ($page: Int!) { Viewer { id } Page(page: $page, perPage: 50) { pageInfo { hasNextPage } mediaList(userId: null, type: ANIME) { id status progress media { id title { romaji english } episodes coverImage { large } season seasonYear format averageScore genres } } } }"#;
    // AniList requires an explicit user ID even for authenticated list queries.
    let viewer: Value = client.post("https://graphql.anilist.co").bearer_auth(&token).json(&json!({"query":"query { Viewer { id } }"})).send().await?.error_for_status()?.json().await?;
    if viewer.get("errors").is_some() { return Err("AniList could not authenticate this account".into()); }
    let user_id = viewer["data"]["Viewer"]["id"].as_i64().ok_or("AniList returned no user ID")?;
    let query = query.replace("userId: null", "userId: $userId").replace("$page: Int!", "$page: Int!, $userId: Int!");
    let old: HashMap<i32, Entry> = storage::load()?.into_iter().map(|e| (e.id,e)).collect();
    let mut all = Vec::new();
    let mut page = 1;
    loop {
        let response: Value = client.post("https://graphql.anilist.co").bearer_auth(&token).json(&json!({"query":query,"variables":{"page":page,"userId":user_id}})).send().await?.error_for_status()?.json().await?;
        if let Some(errors) = response.get("errors") { return Err(format!("AniList returned an error: {errors}").into()); }
        let data = &response["data"]["Page"];
        let list = data["mediaList"].as_array().ok_or("AniList returned an incomplete list")?;
        for item in list {
            let media = &item["media"];
            let id = item["id"].as_i64().ok_or("Missing list entry ID")? as i32;
            let title = media["title"]["romaji"].as_str().or_else(|| media["title"]["english"].as_str()).unwrap_or("Untitled").to_string();
            let cover_url = media["coverImage"]["large"].as_str().map(str::to_string);
            let cover_data = old.get(&id).filter(|e| e.cover_url == cover_url).and_then(|e| e.cover_data.clone());
            all.push(Entry { id, status: item["status"].as_str().ok_or("Missing status")?.into(), title, progress: item["progress"].as_i64().unwrap_or(0) as i32, episodes: media["episodes"].as_i64().map(|v| v as i32), cover_url, cover_data, details: media.to_string() });
        }
        match data["pageInfo"]["hasNextPage"].as_bool() { Some(true) => page += 1, Some(false) => break, None => return Err("AniList returned incomplete pagination".into()) }
    }
    // Commit list data before downloading covers, so a large library is usable promptly.
    storage::replace(&all)?;
    for entry in &mut all {
        if entry.cover_data.is_none() {
            if let Some(url) = &entry.cover_url {
                if let Ok(response) = client.get(url).send().await {
                    if response.status().is_success() {
                        let mime = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("image/jpeg").to_string();
                        if mime.starts_with("image/") { if let Ok(bytes) = response.bytes().await { entry.cover_data = Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes))); } }
                    }
                }
            }
        }
    }
    storage::replace(&all)?;
    Ok(())
}
