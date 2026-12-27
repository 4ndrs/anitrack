//! An opt-in, read-only snapshot. No production storage initialization, migrations,
//! credentials, network requests or editable session are involved.
use crate::{Anime, AppWindow, Demo, model::TABS};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use slint::{Color, ComponentHandle, Image, ModelExt, SharedPixelBuffer, VecModel};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::OsString,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

const UNAVAILABLE: &str = "Could not read the AniTrack database. Check the file and schema.";
const BUSY: &str = "Close AniTrack and use a fully checkpointed database with no journal files.";

pub fn argument(mut args: impl Iterator<Item = OsString>) -> Result<Option<PathBuf>, &'static str> {
    let Some(flag) = args.next() else {
        return Ok(None);
    };
    if flag == "--library"
        && let Some(path) = args.next()
        && !path.is_empty()
        && args.next().is_none()
    {
        return Ok(Some(path.into()));
    }
    Err("Usage: anitrack-slint [--library PATH]")
}

// immutable=1 skips SQLite's locking and WAL recovery, so only accept a quiet
// source. Repeat this check after closing the connection, before showing data.
fn check_source(path: &Path) -> Result<(SystemTime, u64), &'static str> {
    let metadata = path.metadata().map_err(|_| UNAVAILABLE)?;
    if !metadata.is_file() || metadata.len() < 100 {
        return Err(UNAVAILABLE);
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        match fs::symlink_metadata(sidecar) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(BUSY),
        }
    }
    Ok((
        metadata.modified().map_err(|_| UNAVAILABLE)?,
        metadata.len(),
    ))
}

pub fn read(path: &Path) -> Result<Library, &'static str> {
    let path = path.canonicalize().map_err(|_| UNAVAILABLE)?;
    let before = check_source(&path)?;
    // Escape the entire path before adding our own URI parameters.
    let mut uri = url::Url::from_file_path(&path).map_err(|_| UNAVAILABLE)?;
    uri.set_query(Some("mode=ro&immutable=1"));
    let conn = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| UNAVAILABLE)?;
    if !conn
        .is_readonly(rusqlite::MAIN_DB)
        .map_err(|_| UNAVAILABLE)?
    {
        return Err(UNAVAILABLE);
    }
    let entries = load(&conn).map_err(|_| UNAVAILABLE)?;
    drop(conn);
    if check_source(&path)? != before {
        return Err(BUSY);
    }
    Ok(Library {
        entries,
        cache: RefCell::default(),
    })
}

struct Entry {
    tab: usize,
    anime: Anime,
    // Keep only compressed raster bytes after closing the database.
    poster: Option<Vec<u8>>,
}

fn load(conn: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut query =
        conn.prepare("SELECT status, title, progress, episodes, details, cover_data FROM entries")?;
    let mut entries = Vec::new();
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let status: String = row.get(0)?;
        let Some(tab) = TABS.iter().position(|t| t.0 == status) else {
            continue;
        };
        let details = row
            .get_ref(4)?
            .as_str()
            .ok()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let anime = Anime {
            title: row.get::<_, String>(1)?.into(),
            status: TABS[tab].1.into(),
            progress: row.get(2)?,
            total: row.get::<_, Option<i32>>(3)?.unwrap_or_default().max(0),
            listed: true,
            ..metadata(&details)
        };
        let poster = row.get_ref(5)?.as_str().ok().and_then(raster_bytes);
        entries.push(Entry { tab, anime, poster });
    }
    // Match storage's ORDER BY title COLLATE NOCASE without letting SQLite
    // spill a sort containing the cover payloads into a temporary file.
    entries.sort_by_cached_key(|e| e.anime.title.to_ascii_lowercase());
    for (index, entry) in entries.iter_mut().enumerate() {
        entry.anime.id = index as i32;
    }
    Ok(entries)
}

fn accent(media: &Value) -> Color {
    let Some(color) = media["coverImage"]["color"]
        .as_str()
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|s| u32::from_str_radix(s, 16).ok())
    else {
        return Color::from_rgb_u8(0x3d, 0xb4, 0xf2);
    };

    // Match styles.css: hsl(from var(--cover-color) h s 76%). Scale the
    // distance of each RGB channel from the midpoint to preserve saturation.
    let rgb = Color::from_argb_encoded(0xff00_0000 | color).to_argb_f32();
    let min = rgb.red.min(rgb.green).min(rgb.blue);
    let max = rgb.red.max(rgb.green).max(rgb.blue);
    let lightness = (min + max) / 2.;
    let scale = 0.24 / lightness.min(1. - lightness).max(f32::EPSILON);
    let channel = |x: f32| 0.76 + (x - lightness) * scale;
    Color::from_rgb_f32(channel(rgb.red), channel(rgb.green), channel(rgb.blue))
}

fn metadata(media: &Value) -> Anime {
    let year = media["seasonYear"]
        .as_i64()
        .or_else(|| media["startDate"]["year"].as_i64());
    let studio = media["studios"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["name"].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let genres = media["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" · ");
    let synopsis = media["description"]
        .as_str()
        .unwrap_or_default()
        .replace("<br>", "\n")
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<i>", "")
        .replace("</i>", "")
        .replace("<b>", "")
        .replace("</b>", "")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    Anime {
        accent: accent(media),
        format: media["format"]
            .as_str()
            .unwrap_or_default()
            .replace('_', " ")
            .into(),
        release_status: match media["status"].as_str() {
            Some("RELEASING") => "Airing",
            Some("FINISHED") => "Finished",
            Some("NOT_YET_RELEASED") => "Upcoming",
            Some("CANCELLED") => "Cancelled",
            Some("HIATUS") => "On hiatus",
            _ => "",
        }
        .into(),
        year: year.filter(|n| (1..=9999).contains(n)).unwrap_or_default() as i32,
        average: media["averageScore"]
            .as_i64()
            .filter(|n| (1..=100).contains(n))
            .unwrap_or_default() as i32,
        studio: studio.into(),
        genres: genres.into(),
        synopsis: synopsis.trim().into(),
        ..Default::default()
    }
}

fn raster_bytes(data: &str) -> Option<Vec<u8>> {
    let (mime, encoded) = data.strip_prefix("data:")?.split_once(";base64,")?;
    match mime.split(';').next()?.trim() {
        "image/jpeg" | "image/png" | "image/webp" | "image/gif"
            if encoded.len() <= 8 * 1024 * 1024 =>
        {
            STANDARD.decode(encoded).ok()
        }
        _ => None,
    }
}

fn decode(bytes: &[u8]) -> Option<Image> {
    let format = image::guess_format(bytes).ok()?;
    match format {
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif => {}
        _ => return None,
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode().ok()?;
    if image.width() > 420 || image.height() > 600 {
        image = image.thumbnail(420, 600);
    }
    let pixels = image.into_rgba8();
    Some(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        pixels.as_raw(),
        pixels.width(),
        pixels.height(),
    )))
}

const CACHE_SIZE: usize = 48;

pub struct Library {
    entries: Vec<Entry>,
    cache: RefCell<VecDeque<(usize, Image)>>,
}

impl Library {
    fn anime(&self, id: usize) -> Option<Anime> {
        let entry = self.entries.get(id)?;
        let mut anime = entry.anime.clone();
        if let Some(bytes) = &entry.poster {
            let mut cache = self.cache.borrow_mut();
            anime.cover = cache
                .iter()
                .position(|(key, _)| *key == id)
                .and_then(|index| cache.remove(index))
                .map(|(_, image)| image)
                .or_else(|| decode(bytes))
                .unwrap_or_default();
            cache.push_front((id, anime.cover.clone()));
            cache.truncate(CACHE_SIZE);
        }
        Some(anime)
    }

    fn filter(self: &Rc<Self>, demo: &Demo) {
        let search = demo.get_query();
        let query = search.to_lowercase();
        let tab = demo.get_tab() as usize;
        let mut ids: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.tab == tab && (query.is_empty() || e.anime.title.to_lowercase().contains(&query))
            })
            .map(|(id, _)| id)
            .collect();
        if !query.is_empty()
            && let Some(i) = ids
                .iter()
                .position(|&id| self.entries[id].anime.title == search)
        {
            ids[..=i].rotate_right(1);
        }
        // Slint asks for a row only when the grid visits its index.
        let library = self.clone();
        demo.set_rows(
            Rc::new(VecModel::from(ids).map(move |id| library.anime(id).unwrap_or_default()))
                .into(),
        );
    }

    pub fn connect(self, ui: &AppWindow) {
        let demo = ui.global::<Demo>();
        demo.set_read_only(true);
        let mut counts = [0; TABS.len()];
        for e in &self.entries {
            counts[e.tab] += 1;
        }
        demo.set_counts(counts.into());
        let library = Rc::new(self);
        library.filter(&demo);

        let weak = ui.as_weak();
        let state = library.clone();
        demo.on_filter(move || state.filter(&weak.unwrap().global::<Demo>()));
        let weak = ui.as_weak();
        let state = library.clone();
        demo.on_select_tab(move |tab| {
            let ui = weak.unwrap();
            let demo = ui.global::<Demo>();
            demo.set_tab(tab);
            state.filter(&demo);
        });
        let weak = ui.as_weak();
        demo.on_open(move |panel, id| {
            let ui = weak.unwrap();
            let demo = ui.global::<Demo>();
            match panel.as_str() {
                "details" => {
                    let Some(anime) = library.anime(id as usize) else {
                        return;
                    };
                    demo.set_selected(anime);
                }
                "account" => {}
                _ => return,
            }
            demo.set_panel(panel);
        });
        let weak = ui.as_weak();
        demo.on_close(move || weak.unwrap().global::<Demo>().set_panel(Default::default()));
    }
}

#[cfg(test)]
pub fn create_db(conn: &Connection) {
    conn.execute_batch(include_str!(
        "../../../migrations/00000000000000_initial/up.sql"
    ))
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn only_a_single_explicit_path_enables_import() {
        let parse = |args: &[&str]| argument(args.iter().map(OsString::from));
        assert_eq!(parse(&[]), Ok(None));
        assert_eq!(parse(&["--library", "a file"]), Ok(Some("a file".into())));
        for args in [
            &["a file"][..],
            &["--library"],
            &["--library", ""],
            &["--library", "a", "b"],
            &["--unknown", "a"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn reads_only_entries_and_uses_actual_metadata() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("test #1?mode=rwc%20.sqlite");
        let conn = Connection::open(&path).unwrap();
        create_db(&conn);
        conn.execute_batch(
            "DROP TABLE settings;
             INSERT INTO entries VALUES (2,'CURRENT','Beta',4,NULL,NULL,NULL,'invalid');",
        )
        .unwrap();
        let details = serde_json::json!({
            "format": "TV_SHORT", "status": "RELEASING",
            "seasonYear": 2019, "studios": {"nodes": [{"name": "North"}, {"name": "South"}]},
            "genres": ["Drama","Adventure"], "averageScore": 82, "coverImage": {"color": "#aabbcc"},
            "description": "<i>One</i><br>Two &amp; Three"
        });
        conn.execute(
            "INSERT INTO entries VALUES (1,'COMPLETED','alpha',12,12,NULL,NULL,?)",
            [details.to_string()],
        )
        .unwrap();
        drop(conn);
        let before = fs::read(&path).unwrap();
        let library = read(&path).unwrap();
        assert_eq!(library.entries.len(), 2);
        let first = library.anime(0).unwrap();
        assert_eq!(first.title, "alpha");
        assert_eq!(first.status, "Completed");
        assert_eq!((first.progress, first.total), (12, 12));
        let rgb = first.accent.to_argb_u8();
        assert!(rgb.red < rgb.green && rgb.green < rgb.blue);
        assert_eq!(first.year, 2019);
        assert_eq!(first.format, "TV SHORT");
        assert_eq!(first.release_status, "Airing");
        assert_eq!(first.average, 82);
        assert_eq!(first.studio, "North, South");
        assert_eq!(first.genres, "Drama · Adventure");
        assert_eq!(first.synopsis, "One\nTwo & Three");
        let second = library.anime(1).unwrap();
        assert_eq!(second.title, "Beta");
        assert_eq!((second.progress, second.total), (4, 0));
        assert_eq!((second.year, second.average), (0, 0));
        assert!(second.studio.is_empty() && second.synopsis.is_empty());
        assert_eq!(second.cover.size().width, 0);
        assert!(before == fs::read(&path).unwrap());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn dark_cover_colors_keep_their_hue_at_readable_lightness() {
        let color = |hex: &str| accent(&serde_json::json!({"coverImage": {"color": hex}}));
        assert_eq!(color("#000020"), Color::from_rgb_f32(0.52, 0.52, 1.));
        assert_eq!(color("#000000"), Color::from_rgb_f32(0.76, 0.76, 0.76));
        assert_eq!(color("#bad"), Color::from_rgb_u8(0x3d, 0xb4, 0xf2));
    }

    #[test]
    fn refuses_missing_invalid_or_busy_sources_without_modifying_them() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("example.db");
        assert_eq!(read(&path).err(), Some(UNAVAILABLE));
        assert!(!path.exists());
        fs::write(&path, [42; 256]).unwrap();
        assert_eq!(read(&path).err(), Some(UNAVAILABLE));
        assert!(fs::read(&path).unwrap() == [42; 256]);
        let path = dir.path().join("demo.db");
        create_db(&Connection::open(&path).unwrap());
        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar = dir.path().join(format!("demo.db{suffix}"));
            fs::write(&sidecar, "busy").unwrap();
            assert_eq!(read(&path).err(), Some(BUSY));
            assert_eq!(fs::read(&sidecar).unwrap(), b"busy");
            fs::remove_file(sidecar).unwrap();
        }
    }

    #[test]
    fn decodes_only_requested_rasters_and_evicts_old_covers() {
        for data in [
            "",
            "data:image/svg+xml;base64,YQ==",
            "data:image/png;base64,?",
            "https://example.invalid",
        ] {
            assert!(raster_bytes(data).is_none());
        }
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(1, 2)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let data = format!(
            "data:image/png;base64,{}",
            STANDARD.encode(bytes.into_inner())
        );
        let dir = tempdir().unwrap();
        let path = dir.path().join("covers.db");
        let conn = Connection::open(&path).unwrap();
        create_db(&conn);
        for id in 0..=CACHE_SIZE {
            conn.execute(
                "INSERT INTO entries VALUES (?,'CURRENT','Test',0,NULL,NULL,?,'{}')",
                rusqlite::params![id, data],
            )
            .unwrap();
        }
        conn.execute_batch("INSERT INTO entries VALUES (100,'CURRENT','Z',0,NULL,NULL,'data:image/png;base64,YQ==','{}')").unwrap();
        drop(conn);
        let library = read(&path).unwrap();
        assert!(library.cache.borrow().is_empty());
        for id in 0..=CACHE_SIZE {
            assert_eq!(library.anime(id).unwrap().cover.size().width, 1);
        }
        assert_eq!(library.cache.borrow().len(), CACHE_SIZE);
        assert!(!library.cache.borrow().iter().any(|(id, _)| *id == 0));
        assert_eq!(library.anime(CACHE_SIZE + 1).unwrap().cover.size().width, 0);
    }

    #[test]
    #[ignore = "requires an explicitly supplied local library"]
    fn private_smoke() {
        let path = std::env::var_os("ANITRACK_LIBRARY").expect("missing opt-in");
        let library = read(Path::new(&path)).expect("snapshot unavailable");
        assert!(!library.entries.is_empty() && library.cache.borrow().is_empty());
        let decoded = (0..library.entries.len())
            .filter_map(|id| library.anime(id))
            .filter(|entry| entry.cover.size().width > 0)
            .take(3)
            .count();
        assert!(decoded > 0);
    }
}
