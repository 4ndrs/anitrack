use base64::{Engine, engine::general_purpose::STANDARD};
use dioxus::desktop::wry::http::Response;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

#[derive(Default)]
pub struct Covers(HashMap<String, Arc<String>>);

impl Covers {
    pub fn insert(&mut self, id: i32, data: String) -> String {
        // A changed image must get a new URL even when the list entry ID stays the same.
        let mut hash = DefaultHasher::new();
        data.hash(&mut hash);
        let path = format!("/covers/{id}/{:016x}", hash.finish());
        self.0.insert(path.clone(), Arc::new(data));
        path
    }

    pub fn get(&self, path: &str) -> Option<Arc<String>> {
        self.0.get(path).cloned()
    }
}

fn decode(data: &str) -> Option<(&str, Vec<u8>)> {
    let (mime, encoded) = data.strip_prefix("data:")?.split_once(";base64,")?;
    let mime = mime.split(';').next()?.trim();
    // Only serve raster images from the app's origin.
    match mime {
        "image/jpeg" | "image/png" | "image/webp" | "image/avif" | "image/gif" => {}
        _ => return None,
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    (!bytes.is_empty()).then_some((mime, bytes))
}

pub fn response(data: Option<&String>) -> Response<Vec<u8>> {
    let builder = Response::builder().header("X-Content-Type-Options", "nosniff");
    match data.and_then(|s| decode(s)) {
        Some((mime, bytes)) => builder
            .header("Content-Type", mime)
            .header("Cache-Control", "private, max-age=31536000, immutable")
            .body(bytes)
            .unwrap(),
        None => builder
            .status(404)
            .header("Cache-Control", "no-store")
            .body(Vec::new())
            .unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_urls_serve_binary_and_change_with_content() {
        let mut covers = Covers::default();
        let data = format!("data:image/png;base64,{}", STANDARD.encode([42; 65536]));
        let path = covers.insert(17, data.clone());
        assert!(path.starts_with("/covers/17/") && path.len() < 48);
        assert_eq!(path, covers.insert(17, data));
        let res = response(covers.get(&path).as_deref());
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["Content-Type"], "image/png");
        assert_eq!(res.body(), &[42; 65536]);
        assert_ne!(path, covers.insert(17, "data:image/png;base64,YQ==".into()));
    }

    #[test]
    fn unknown_invalid_and_active_content_are_rejected() {
        assert_eq!(
            response(Covers::default().get("/covers/../other").as_deref()).status(),
            404
        );
        for data in [
            "data:image/png;base64,?",
            "data:image/svg+xml;base64,YQ==",
            "data:text/html;base64,YQ==",
        ] {
            assert_eq!(response(Some(&data.to_owned())).status(), 404);
        }
    }
}
