use crate::{Anime, App, TABS, covers, details, storage::Entry};
use serde_json::Value;
use slint::{Model, VecModel};
use std::{collections::HashMap, rc::Rc};

pub type Membership = HashMap<i64, String>;

pub fn membership(entries: &[Rc<Entry>]) -> Membership {
    entries
        .iter()
        .filter_map(|entry| {
            let media: Value = serde_json::from_str(&entry.details).ok()?;
            Some((media["id"].as_i64()?, entry.status.clone()))
        })
        .collect()
}

pub(super) fn label(status: &str) -> &str {
    TABS.iter()
        .find(|(key, _)| *key == status)
        .map(|(_, name)| *name)
        .unwrap_or("In your list")
}

fn synopsis(text: &str) -> String {
    // AniList includes some formatting in its plain descriptions. Render as text only.
    text.replace("<br>", "\n")
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<i>", "")
        .replace("</i>", "")
        .replace("<b>", "")
        .replace("</b>", "")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

#[derive(Clone, PartialEq)]
pub(super) struct Hit {
    pub id: i64,
    title: String,
    pub(super) alternate: String,
    pub(super) meta: String,
    cover: slint::Image,
    genres: String,
    pub(super) studio: String,
    pub(super) description: String,
    pub(super) status: String,
    pub media: Value,
}

impl Hit {
    pub(super) fn new(media: Value) -> Option<Self> {
        let id = media["id"].as_i64()?;
        if !(1..=i32::MAX as i64).contains(&id) {
            return None;
        }
        let title = media["title"]["romaji"]
            .as_str()
            .or_else(|| media["title"]["english"].as_str())?
            .to_owned();
        let alternate = ["english", "native"]
            .iter()
            .filter_map(|key| media["title"][key].as_str())
            .find(|s| *s != title)
            .unwrap_or_default()
            .to_owned();
        let year = media["seasonYear"]
            .as_i64()
            .or_else(|| media["startDate"]["year"].as_i64());
        let meta = [
            media["format"].as_str().map(|s| s.replace('_', " ")),
            year.map(|n| n.to_string()),
            media["episodes"].as_i64().map(|n| format!("{n} ep")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let genres = media["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let studio = media["studios"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let description = synopsis(media["description"].as_str().unwrap_or_default());
        let status = match media["status"].as_str() {
            Some("RELEASING") => "Airing",
            Some("FINISHED") => "Finished",
            Some("NOT_YET_RELEASED") => "Upcoming",
            Some("CANCELLED") => "Cancelled",
            Some("HIATUS") => "On hiatus",
            _ => "",
        }
        .to_owned();
        Some(Self {
            id,
            title,
            alternate,
            meta,
            genres,
            studio,
            description,
            cover: Default::default(),
            status,
            media,
        })
    }

    pub fn listed<'a>(&'a self, local: &'a Membership) -> Option<&'a str> {
        local
            .get(&self.id)
            .map(String::as_str)
            .or_else(|| self.media["mediaListEntry"]["status"].as_str())
            .or_else(|| self.media["mediaListEntry"].is_object().then_some(""))
    }
}

fn reconcile(hits: &mut [Hit], previous: &Membership, current: &Membership) {
    for hit in hits {
        if previous.contains_key(&hit.id) && !current.contains_key(&hit.id) {
            hit.media["mediaListEntry"] = Value::Null;
        }
    }
}

impl Hit {
    pub fn anime(&self, known: &Membership) -> Anime {
        let status = self.listed(known);
        Anime {
            id: self.id as i32,
            title: self.title.as_str().into(),
            alternate: self.alternate.as_str().into(),
            meta: self.meta.as_str().into(),
            genres: self.genres.as_str().into(),
            studio: self.studio.as_str().into(),
            synopsis: self.description.as_str().into(),
            accent: details::accent(&self.media),
            release_status: self.status.as_str().into(),
            average: self.media["averageScore"]
                .as_i64()
                .filter(|n| (1..=100).contains(n))
                .unwrap_or_default() as i32,
            total: self.media["episodes"].as_i64().unwrap_or_default() as i32,
            season: self.media["season"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .into(),
            listed: status.is_some(),
            local: known.contains_key(&self.id),
            status: status.map(label).unwrap_or("Not on your list").into(),
            cover: self.cover.clone(),
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub struct Catalog {
    pub term: String,
    pub hits: Vec<Hit>,
    pub known: Membership,
    rows: Rc<VecModel<Anime>>,
}

impl Catalog {
    pub fn update(&mut self, app: &App, known: Membership) {
        reconcile(&mut self.hits, &self.known, &known);
        self.known = known;
        self.rows.set_vec(
            self.hits
                .iter()
                .map(|h| h.anime(&self.known))
                .collect::<Vec<_>>(),
        );
        app.set_catalog(self.rows.clone().into());
        if app.get_previewing()
            && let Some(hit) = self.hit(app.get_selected().id)
        {
            app.set_selected(hit.anime(&self.known));
        }
    }

    pub fn hit(&self, id: i32) -> Option<&Hit> {
        self.hits.iter().find(|h| h.id == i64::from(id))
    }

    pub fn cover(&mut self, app: &App, id: i32, data: String) {
        let Some((index, hit)) = self
            .hits
            .iter_mut()
            .enumerate()
            .find(|(_, h)| h.id == i64::from(id))
        else {
            return;
        };
        hit.cover = covers::image(&data).unwrap_or_default();
        let anime = hit.anime(&self.known);
        self.rows.set_row_data(index, anime.clone());
        if app.get_panel() == "catalog" && app.get_previewing() && app.get_selected().id == id {
            app.set_selected(anime);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reopening_search_clears_deleted_membership_but_keeps_remote_only_entries() {
        let mut hits = [1, 2, 3].map(|id| {
            Hit::new(json!({
                "id": id, "title": {"romaji":"Example"},
                "mediaListEntry": {"status":"CURRENT"}
            }))
            .unwrap()
        });
        let previous = Membership::from([(1, "CURRENT".into()), (2, "CURRENT".into())]);
        let current = Membership::from([(2, "COMPLETED".into())]);
        reconcile(&mut hits, &previous, &current);
        assert_eq!(hits[0].listed(&current), None);
        assert_eq!(hits[1].listed(&current), Some("COMPLETED"));
        assert_eq!(hits[2].listed(&current), Some("CURRENT"));
    }

    #[test]
    fn library_details_support_old_and_refreshed_media() {
        let mut media = json!({"id":93,"title":{"romaji":"Example","english":"Other title"},
            "seasonYear":2025,"episodes":12,"format":"TV","averageScore":82});
        let cached = Hit::new(media.clone()).unwrap();
        assert_eq!(cached.meta, "TV · 2025 · 12 ep");
        assert_eq!(cached.alternate, "Other title");
        assert!(cached.description.is_empty() && cached.studio.is_empty());
        media["studios"] = json!({"nodes":[{"name":"Studio A"},{"name":"Studio B"}]});
        media["description"] = json!("An <i>adventure</i>.");
        media["status"] = json!("FINISHED");
        let refreshed = Hit::new(media).unwrap();
        assert_eq!(refreshed.studio, "Studio A, Studio B");
        assert_eq!(refreshed.status, "Finished");
        assert_eq!(refreshed.description, "An adventure.");
    }

    #[test]
    fn preview_handles_incomplete_metadata_and_existing_entries() {
        let media = json!({"id":93,"title":{"english":"Example"},"startDate":{"year":2024},
            "description":"First line<br><i>Second</i>","mediaListEntry":{"id":12,"status":"COMPLETED"}});
        let hit = Hit::new(media).unwrap();
        assert_eq!(hit.title, "Example");
        assert_eq!(hit.meta, "2024");
        assert_eq!(hit.description, "First line\nSecond");
        assert_eq!(hit.listed(&Membership::new()), Some("COMPLETED"));
        let local = Membership::from([(93, "CURRENT".into())]);
        assert_eq!(hit.listed(&local), Some("CURRENT"));
        let unlisted =
            Hit::new(json!({"id":94,"title":{"romaji":"Example II"},"mediaListEntry":null}))
                .unwrap();
        assert_eq!(unlisted.listed(&local), None);
    }
}
