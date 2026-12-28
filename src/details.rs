use crate::{Anime, catalog, covers, storage::Entry};
use serde_json::Value;
use slint::Color;

fn native_title<'a>(media: &'a Value, heading: &str) -> Option<&'a str> {
    media["title"]["native"]
        .as_str()
        .map(str::trim)
        .filter(|title| !title.is_empty() && *title != heading.trim())
}

pub fn accent(media: &Value) -> Color {
    let Some(color) = media["coverImage"]["color"]
        .as_str()
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|s| u32::from_str_radix(s, 16).ok())
    else {
        return Color::from_rgb_u8(0x3d, 0xb4, 0xf2);
    };

    // Use 76% lightness for readability. Scale the
    // distance of each RGB channel from the midpoint to preserve saturation.
    let rgb = Color::from_argb_encoded(0xff00_0000 | color).to_argb_f32();
    let min = rgb.red.min(rgb.green).min(rgb.blue);
    let max = rgb.red.max(rgb.green).max(rgb.blue);
    let lightness = (min + max) / 2.;
    let scale = 0.24 / lightness.min(1. - lightness).max(f32::EPSILON);
    let channel = |x: f32| 0.76 + (x - lightness) * scale;
    Color::from_rgb_f32(channel(rgb.red), channel(rgb.green), channel(rgb.blue))
}

pub fn personal(row: &mut Anime, data: &Value) {
    row.notes = data["notes"].as_str().unwrap_or_default().into();
    row.score = (data["scoreRaw"].as_f64().unwrap_or_default() / 10.)
        .to_string()
        .into();
}

pub fn anime(entry: &Entry, cache: &covers::Covers, pending: bool) -> Anime {
    let media: Value = serde_json::from_str(&entry.details).unwrap_or_default();
    let native = native_title(&media, &entry.title)
        .unwrap_or_default()
        .into();
    let mut anime = catalog::Hit::new(media)
        .map(|hit| hit.anime(&Default::default()))
        .unwrap_or_default();
    anime.id = entry.id;
    anime.title = entry.title.as_str().into();
    anime.native_title = native;
    anime.status = catalog::label(&entry.status).into();
    anime.progress = entry.progress;
    anime.total = entry.episodes.unwrap_or_default().max(0);
    anime.listed = true;
    anime.local = true;
    anime.pending = pending;
    anime.cover = cache.get(entry.id, entry.cover_data.as_deref());
    anime
}

#[test]
fn only_hex_cover_colors_become_readable_accents() {
    let accent_for = |s: &str| accent(&serde_json::json!({"coverImage":{"color":s}}));
    let fallback = Color::from_rgb_u8(0x3d, 0xb4, 0xf2);
    assert_ne!(accent_for("#Af027b"), fallback);
    assert_eq!(accent(&serde_json::json!({})), fallback);
    assert_eq!(
        accent(&serde_json::json!({"coverImage":{"color":null}})),
        fallback
    );
    assert_eq!(accent_for("#fff;x:y"), fallback);
    assert_eq!(accent_for("#000020"), Color::from_rgb_f32(0.52, 0.52, 1.));
}

#[test]
fn subtitle_only_shows_a_distinct_native_title() {
    let mut media = serde_json::json!({"title":{"english":"The Sky","native":"空"}});
    assert_eq!(native_title(&media, "Sora"), Some("空"));
    assert_eq!(native_title(&media, "空"), None);
    media["title"]["native"] = Value::Null;
    assert_eq!(native_title(&media, "Sora"), None);
}
