use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer, Nullable, Text};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use std::error::Error;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
pub type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Debug, PartialEq, QueryableByName)]
pub struct Entry {
    #[diesel(sql_type = Integer)]
    pub id: i32,
    #[diesel(sql_type = Text)]
    pub status: String,
    #[diesel(sql_type = Text)]
    pub title: String,
    #[diesel(sql_type = Integer)]
    pub progress: i32,
    #[diesel(sql_type = Nullable<Integer>)]
    pub episodes: Option<i32>,
    #[diesel(sql_type = Nullable<Text>)]
    pub cover_url: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub cover_data: Option<String>,
    #[diesel(sql_type = Text)]
    pub details: String,
}
#[derive(QueryableByName)]
struct Setting {
    #[diesel(sql_type = Text)]
    value: String,
}

fn connection() -> AppResult<SqliteConnection> {
    let dirs = directories::ProjectDirs::from("", "", "anitrack")
        .ok_or("Could not find app data directory")?;
    std::fs::create_dir_all(dirs.data_dir())?;
    let path = dirs.data_dir().join("anitrack.sqlite3");
    let mut conn = SqliteConnection::establish(path.to_str().ok_or("Invalid database path")?)?;
    conn.run_pending_migrations(MIGRATIONS)
        .map_err(|e| e.to_string())?;
    Ok(conn)
}
pub fn load() -> AppResult<Vec<Entry>> {
    Ok(
        diesel::sql_query("SELECT * FROM entries ORDER BY title COLLATE NOCASE")
            .load(&mut connection()?)?,
    )
}
pub fn window_size() -> Option<(u32, u32)> {
    read_window_size(&mut connection().ok()?)
}

fn read_window_size(conn: &mut SqliteConnection) -> Option<(u32, u32)> {
    let row = diesel::sql_query("SELECT value FROM settings WHERE key = 'window_size'")
        .get_result::<Setting>(conn)
        .ok()?;
    let (width, height) = serde_json::from_str(&row.value).ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

pub fn save_window_size(size: (u32, u32)) {
    if let Err(error) = connection().and_then(|mut conn| write_window_size(&mut conn, size)) {
        eprintln!("Could not save window size: {error}");
    }
}

fn write_window_size(conn: &mut SqliteConnection, size: (u32, u32)) -> AppResult<()> {
    diesel::sql_query("INSERT OR REPLACE INTO settings (key, value) VALUES ('window_size', ?)")
        .bind::<Text, _>(serde_json::to_string(&size)?)
        .execute(conn)?;
    Ok(())
}

pub fn last_sync() -> Option<String> {
    diesel::sql_query("SELECT value FROM settings WHERE key = 'last_sync'")
        .get_result::<Setting>(&mut connection().ok()?)
        .ok()
        .map(|s| s.value)
}
#[derive(QueryableByName, PartialEq, Debug)]
pub struct State {
    #[diesel(sql_type = Integer)]
    pub id: i32,
    #[diesel(sql_type = Text)]
    pub status: String,
    #[diesel(sql_type = Integer)]
    pub progress: i32,
}

pub fn states() -> AppResult<Vec<State>> {
    Ok(diesel::sql_query("SELECT id, status, progress FROM entries").load(&mut connection()?)?)
}

#[derive(Default)]
pub struct Changes {
    pub fields: Vec<(i32, String)>,
    pub details: Vec<Entry>,
    pub updated: Vec<State>,
    pub removed: Vec<i32>,
}

fn put_entry(conn: &mut SqliteConnection, e: &Entry) -> diesel::QueryResult<()> {
    diesel::sql_query("INSERT INTO entries (id, status, title, progress, episodes, cover_url, details)
                VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET
                status = excluded.status, title = excluded.title, progress = excluded.progress,
                episodes = excluded.episodes, details = excluded.details, cover_url = excluded.cover_url,
                cover_data = CASE WHEN entries.cover_url IS excluded.cover_url THEN entries.cover_data END")
                .bind::<Integer, _>(e.id)
                .bind::<Text, _>(&e.status)
                .bind::<Text, _>(&e.title)
                .bind::<Integer, _>(e.progress)
                .bind::<Nullable<Integer>, _>(e.episodes)
                .bind::<Nullable<Text>, _>(&e.cover_url)
                .bind::<Text, _>(&e.details)
                .execute(conn)?;
    Ok(())
}

pub fn insert_entry(user: i64, entry: &Entry, fields: &str) -> AppResult<()> {
    insert_on(&mut connection()?, user, entry, fields)
}

fn insert_on(conn: &mut SqliteConnection, user: i64, entry: &Entry, fields: &str) -> AppResult<()> {
    conn.transaction::<_, Box<dyn Error + Send + Sync>, _>(|conn| {
        let owner = diesel::sql_query("SELECT value FROM settings WHERE key='library_owner'")
            .get_result::<Setting>(conn)?;
        if owner.value != user.to_string() {
            return Err("Library account changed".into());
        }
        if diesel::sql_query("SELECT id,status,progress FROM entries WHERE id=?")
            .bind::<Integer, _>(entry.id)
            .get_result::<State>(conn)
            .optional()?
            .is_some()
        {
            return Err("Entry already exists".into());
        }
        put_entry(conn, entry)?;
        put_fields(conn, entry.id, fields)?;
        Ok(())
    })
}

pub fn apply(user_id: i64, changes: &Changes) -> AppResult<()> {
    apply_to(&mut connection()?, user_id, changes)
}

fn apply_to(conn: &mut SqliteConnection, user_id: i64, changes: &Changes) -> AppResult<()> {
    conn.transaction::<_, diesel::result::Error, _>(|conn| {
        for (id,value) in &changes.fields {
            put_fields(conn,*id,value)?;
        }
        for id in &changes.removed {
            diesel::sql_query("DELETE FROM editor_data WHERE id = ?").bind::<Integer,_>(*id).execute(conn)?;
            diesel::sql_query("DELETE FROM entries WHERE id = ?")
                .bind::<Integer, _>(*id)
                .execute(conn)?;
        }
        for state in &changes.updated {
            diesel::sql_query("UPDATE entries SET status = ?, progress = ? WHERE id = ?")
                .bind::<Text, _>(&state.status)
                .bind::<Integer, _>(state.progress)
                .bind::<Integer, _>(state.id)
                .execute(conn)?;
        }
        for e in &changes.details {
            put_entry(conn,e)?;
        }
        // A complete snapshot confirmed these entries were deleted remotely.
        // Leave pending edits for other accounts intact when switching libraries.
        diesel::sql_query("DELETE FROM pending_progress WHERE user_id = ?
            AND NOT EXISTS (SELECT 1 FROM entries WHERE entries.id = pending_progress.id)")
            .bind::<BigInt, _>(user_id)
            .execute(conn)?;
        diesel::sql_query("INSERT OR REPLACE INTO settings (key, value) VALUES ('library_owner', ?)")
            .bind::<Text, _>(user_id.to_string()).execute(conn)?;
        diesel::sql_query("INSERT OR REPLACE INTO settings (key, value) VALUES ('last_sync', 'Last synced ' || datetime('now') || ' UTC')").execute(conn)?;
        Ok(())
    })?;
    Ok(())
}

pub fn missing_covers() -> AppResult<Vec<Entry>> {
    Ok(diesel::sql_query(
        "SELECT * FROM entries WHERE cover_url IS NOT NULL AND cover_data IS NULL",
    )
    .load(&mut connection()?)?)
}

pub fn save_covers(entries: &[Entry]) -> AppResult<()> {
    connection()?.transaction::<_, diesel::result::Error, _>(|conn| {
        for entry in entries {
            if let Some(data) = &entry.cover_data {
                diesel::sql_query(
                    "UPDATE entries SET cover_data = ? WHERE id = ? AND cover_url = ?",
                )
                .bind::<Text, _>(data)
                .bind::<Integer, _>(entry.id)
                .bind::<Nullable<Text>, _>(&entry.cover_url)
                .execute(conn)?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

#[derive(Clone, PartialEq, Debug, QueryableByName)]
pub struct Edit {
    #[diesel(sql_type = Nullable<Text>)]
    pub patch: Option<String>,
    #[diesel(sql_type = BigInt)]
    pub user_id: i64,
    #[diesel(sql_type = Integer)]
    pub id: i32,
    #[diesel(sql_type = Integer)]
    pub progress: i32,
}

#[derive(serde::Deserialize)]
pub struct ProgressResult {
    pub status: String,
    pub repeat: u32,
}

impl Edit {
    pub fn values(&self) -> AppResult<serde_json::Map<String, serde_json::Value>> {
        match &self.patch {
            Some(data) => Ok(serde_json::from_str(data)?),
            None => Ok(serde_json::Map::from_iter([(
                "progress".into(),
                self.progress.into(),
            )])),
        }
    }

    pub fn merge(
        &mut self,
        mut values: serde_json::Map<String, serde_json::Value>,
    ) -> AppResult<()> {
        values.extend(self.values()?);
        self.patch = Some(serde_json::to_string(&values)?);
        Ok(())
    }
}

pub fn library_owner() -> Option<i64> {
    diesel::sql_query("SELECT value FROM settings WHERE key = 'library_owner'")
        .get_result::<Setting>(&mut connection().ok()?)
        .ok()?
        .value
        .parse()
        .ok()
}

pub fn pending(user_id: i64) -> AppResult<Vec<Edit>> {
    Ok(
        diesel::sql_query("SELECT * FROM pending_progress WHERE user_id = ? ORDER BY id")
            .bind::<BigInt, _>(user_id)
            .load(&mut connection()?)?,
    )
}

pub fn queue(edit: Edit) -> AppResult<()> {
    queue_on(&mut connection()?, edit)
}

fn queue_on(conn: &mut SqliteConnection, edit: Edit) -> AppResult<()> {
    conn.transaction::<_, diesel::result::Error, _>(|conn| {
        let changed = diesel::sql_query(
            "UPDATE entries SET progress = ? WHERE id = ?
            AND (episodes IS NULL OR ? <= episodes OR ? < progress)
            AND EXISTS (SELECT 1 FROM settings WHERE key = 'library_owner' AND value = ?)",
        )
        .bind::<Integer, _>(edit.progress)
        .bind::<Integer, _>(edit.id)
        .bind::<Integer, _>(edit.progress)
        .bind::<Integer, _>(edit.progress)
        .bind::<Text, _>(edit.user_id.to_string())
        .execute(conn)?;
        if changed != 1 {
            return Err(diesel::result::Error::NotFound);
        }
        diesel::sql_query(
            "INSERT OR REPLACE INTO pending_progress (user_id,id,progress,patch) VALUES (?,?,?,?)",
        )
        .bind::<BigInt, _>(edit.user_id)
        .bind::<Integer, _>(edit.id)
        .bind::<Integer, _>(edit.progress)
        .bind::<Nullable<Text>, _>(edit.patch.as_deref())
        .execute(conn)?;
        Ok(())
    })?;
    Ok(())
}

pub fn acknowledge(edit: &Edit, saved: Option<&ProgressResult>) -> AppResult<bool> {
    acknowledge_on(&mut connection()?, edit, saved)
}

fn acknowledge_on(
    conn: &mut SqliteConnection,
    edit: &Edit,
    saved: Option<&ProgressResult>,
) -> AppResult<bool> {
    conn.transaction(|conn| {
        if !remove_pending(conn, edit)? {
            return Ok(false);
        }
        if let Some(saved) = saved {
            let changed = diesel::sql_query(
                "UPDATE entries SET status = ? WHERE id = ?
                AND EXISTS (SELECT 1 FROM settings WHERE key = 'library_owner' AND value = ?)",
            )
            .bind::<Text, _>(&saved.status)
            .bind::<Integer, _>(edit.id)
            .bind::<Text, _>(edit.user_id.to_string())
            .execute(conn)?;
            if changed != 1 {
                return Err("Library account or entry changed".into());
            }
            // Older libraries still need the lazy fetch for notes, dates and score.
            if let Some(data) = editor_data_on(conn, edit.id)? {
                let mut fields: serde_json::Map<String, serde_json::Value> =
                    serde_json::from_str(&data)?;
                fields.insert("repeat".into(), saved.repeat.into());
                put_fields(conn, edit.id, &serde_json::to_string(&fields)?)?;
            }
        }
        Ok(true)
    })
}

fn remove_pending(conn: &mut SqliteConnection, edit: &Edit) -> diesel::QueryResult<bool> {
    // A newer click may have replaced this value while the request was in flight.
    Ok(diesel::sql_query(
        "DELETE FROM pending_progress WHERE user_id = ? AND id = ? AND progress = ? AND patch IS ?",
    )
    .bind::<BigInt, _>(edit.user_id)
    .bind::<Integer, _>(edit.id)
    .bind::<Integer, _>(edit.progress)
    .bind::<Nullable<Text>, _>(edit.patch.as_deref())
    .execute(conn)?
        == 1)
}

pub fn editor_data(id: i32) -> AppResult<Option<String>> {
    editor_data_on(&mut connection()?, id)
}

fn editor_data_on(conn: &mut SqliteConnection, id: i32) -> AppResult<Option<String>> {
    Ok(
        diesel::sql_query("SELECT value FROM editor_data WHERE id = ?")
            .bind::<Integer, _>(id)
            .get_result::<Setting>(conn)
            .optional()?
            .map(|s| s.value),
    )
}

pub fn cache_fields(id: i32, value: &str) -> AppResult<()> {
    put_fields(&mut connection()?, id, value)?;
    Ok(())
}

fn put_fields(conn: &mut SqliteConnection, id: i32, value: &str) -> diesel::QueryResult<()> {
    diesel::sql_query("INSERT INTO editor_data (id,value) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET value = excluded.value WHERE value != excluded.value")
        .bind::<Integer,_>(id).bind::<Text,_>(value).execute(conn)?;
    Ok(())
}

pub fn save_editor(edit: &Edit, status: &str, fields: &str) -> AppResult<()> {
    connection()?.transaction::<_, Box<dyn Error + Send + Sync>, _>(|conn| {
        queue_on(conn, edit.clone())?;
        diesel::sql_query("UPDATE entries SET status = ? WHERE id = ?")
            .bind::<Text, _>(status)
            .bind::<Integer, _>(edit.id)
            .execute(conn)?;
        put_fields(conn, edit.id, fields)?;
        Ok(())
    })
}

pub fn forget(user: i64, id: i32) -> AppResult<()> {
    connection()?.transaction::<_, diesel::result::Error, _>(|conn| {
        diesel::sql_query("DELETE FROM pending_progress WHERE user_id = ? AND id = ?")
            .bind::<BigInt, _>(user)
            .bind::<Integer, _>(id)
            .execute(conn)?;
        diesel::sql_query("DELETE FROM entries WHERE id = ?")
            .bind::<Integer, _>(id)
            .execute(conn)?;
        diesel::sql_query("DELETE FROM editor_data WHERE id = ?")
            .bind::<Integer, _>(id)
            .execute(conn)?;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_insert_is_scoped_and_preserves_sync_state_and_edits() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(conn, 7, &Changes::default()).unwrap();
        diesel::sql_query("UPDATE settings SET value='previous' WHERE key='last_sync'")
            .execute(conn)
            .unwrap();
        let entry = Entry {
            id: 17,
            title: "Example".into(),
            status: "PLANNING".into(),
            progress: 0,
            episodes: None,
            cover_url: None,
            cover_data: None,
            details: r#"{"id":93}"#.into(),
        };
        assert!(insert_on(conn, 8, &entry, "{}").is_err());
        insert_on(conn, 7, &entry, "{}").unwrap();
        queue_on(
            conn,
            Edit {
                user_id: 7,
                id: 17,
                progress: 1,
                patch: None,
            },
        )
        .unwrap();
        assert!(insert_on(conn, 7, &entry, "{}").is_err());
        assert_eq!(
            diesel::sql_query("SELECT * FROM entries")
                .get_result::<Entry>(conn)
                .unwrap()
                .progress,
            1
        );
        assert_eq!(
            diesel::sql_query("SELECT value FROM editor_data WHERE id=17")
                .get_result::<Setting>(conn)
                .unwrap()
                .value,
            "{}"
        );
        assert_eq!(
            diesel::sql_query("SELECT value FROM settings WHERE key='last_sync'")
                .get_result::<Setting>(conn)
                .unwrap()
                .value,
            "previous"
        );
    }

    #[test]
    fn window_size_restores_latest_dimensions_and_ignores_invalid_settings() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        assert_eq!(read_window_size(conn), None);
        write_window_size(conn, (800, 600)).unwrap();
        write_window_size(conn, (1280, 720)).unwrap();
        assert_eq!(read_window_size(conn), Some((1280, 720)));
        write_window_size(conn, (0, 0)).unwrap();
        assert_eq!(read_window_size(conn), None);
        diesel::sql_query("UPDATE settings SET value = 'invalid' WHERE key = 'window_size'")
            .execute(conn)
            .unwrap();
        assert_eq!(read_window_size(conn), None);
    }

    #[test]
    fn first_watch_completion_is_atomic_with_the_pending_edit() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(
            conn,
            7,
            &Changes {
                fields: vec![(1, r#"{"notes":null,"repeat":0}"#.into())],
                ..Default::default()
            },
        )
        .unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (1,'CURRENT','A',11,12,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let edit = Edit {
            user_id: 7,
            id: 1,
            progress: 12,
            patch: None,
        };
        queue_on(conn, edit.clone()).unwrap();
        let saved = ProgressResult {
            status: "COMPLETED".into(),
            repeat: 0,
        };
        diesel::sql_query(
            "CREATE TRIGGER fail BEFORE UPDATE ON entries BEGIN SELECT RAISE(ABORT, 'fail'); END",
        )
        .execute(conn)
        .unwrap();
        assert!(acknowledge_on(conn, &edit, Some(&saved)).is_err());
        diesel::sql_query("DROP TRIGGER fail")
            .execute(conn)
            .unwrap();
        assert!(acknowledge_on(conn, &edit, Some(&saved)).unwrap());
        assert!(!acknowledge_on(conn, &edit, Some(&saved)).unwrap());
        let entry = diesel::sql_query("SELECT * FROM entries")
            .get_result::<Entry>(conn)
            .unwrap();
        assert_eq!(entry.status, "COMPLETED");
        assert_eq!(entry.progress, 12);
        assert_eq!(
            editor_data_on(conn, 1).unwrap().as_deref(),
            Some(r#"{"notes":null,"repeat":0}"#)
        );
    }

    #[test]
    fn personal_fields_and_pending_notes_survive_progress_acknowledgement() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        let changes = Changes {
            fields: vec![(1, r#"{"notes":"First watch"}"#.into())],
            ..Default::default()
        };
        apply_to(conn, 7, &changes).unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (1,'CURRENT','A',1,12,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let old = Edit {
            user_id: 7,
            id: 1,
            progress: 2,
            patch: None,
        };
        let new = Edit {
            patch: Some(r#"{"notes":"First watch","progress":2}"#.into()),
            ..old.clone()
        };
        queue_on(conn, new.clone()).unwrap();
        let saved = ProgressResult {
            status: "COMPLETED".into(),
            repeat: 3,
        };
        assert!(!acknowledge_on(conn, &old, Some(&saved)).unwrap());
        assert_eq!(
            diesel::sql_query("SELECT * FROM pending_progress")
                .get_result::<Edit>(conn)
                .unwrap(),
            new
        );
        assert_eq!(
            diesel::sql_query("SELECT value FROM editor_data")
                .get_result::<Setting>(conn)
                .unwrap()
                .value,
            changes.fields[0].1
        );
        assert!(acknowledge_on(conn, &new, Some(&saved)).unwrap());
        let state = diesel::sql_query("SELECT id,status,progress FROM entries")
            .get_result::<State>(conn)
            .unwrap();
        assert_eq!(state.status, "COMPLETED");
        let fields = diesel::sql_query("SELECT value FROM editor_data")
            .get_result::<Setting>(conn)
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&fields.value).unwrap(),
            serde_json::json!({"notes":"First watch","repeat":3})
        );
        assert!(
            diesel::sql_query("SELECT * FROM pending_progress")
                .load::<Edit>(conn)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn local_progress_and_latest_pending_value_are_atomic_and_account_scoped() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(conn, 7, &Changes::default()).unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (1,'CURRENT','A',1,12,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let first = Edit {
            patch: None,
            user_id: 7,
            id: 1,
            progress: 2,
        };
        let latest = Edit {
            progress: 3,
            ..first.clone()
        };
        queue_on(conn, first.clone()).unwrap();
        queue_on(conn, latest.clone()).unwrap();
        acknowledge_on(conn, &first, None).unwrap();
        assert!(
            queue_on(
                conn,
                Edit {
                    user_id: 8,
                    ..first.clone()
                }
            )
            .is_err()
        );
        assert!(
            queue_on(
                conn,
                Edit {
                    progress: 13,
                    ..first.clone()
                }
            )
            .is_err()
        );
        assert!(
            queue_on(
                conn,
                Edit {
                    progress: -1,
                    ..first.clone()
                }
            )
            .is_err()
        );
        assert_eq!(
            diesel::sql_query("SELECT * FROM entries")
                .get_result::<Entry>(conn)
                .unwrap()
                .progress,
            3
        );
        let pending = |conn: &mut SqliteConnection| {
            diesel::sql_query("SELECT * FROM pending_progress")
                .load::<Edit>(conn)
                .unwrap()
        };
        assert_eq!(pending(conn), [latest.clone()]);
        let current = ProgressResult {
            status: "CURRENT".into(),
            repeat: 0,
        };
        assert!(acknowledge_on(conn, &latest, Some(&current)).unwrap());
        // A legacy library must still fetch its missing editor data on first open.
        assert!(editor_data_on(conn, 1).unwrap().is_none());
        assert!(pending(conn).is_empty());

        queue_on(conn, latest.clone()).unwrap();
        let cleared = Changes {
            removed: vec![1],
            ..Default::default()
        };
        apply_to(conn, 8, &cleared).unwrap();
        assert!(acknowledge_on(conn, &latest, Some(&current)).is_err());
        assert_eq!(pending(conn), [latest.clone()]);
        apply_to(conn, 7, &cleared).unwrap();
        assert!(pending(conn).is_empty());
    }

    #[test]
    fn delta_is_atomic_and_preserves_unchanged_covers() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        diesel::sql_query(
            "INSERT INTO entries VALUES
            (1,'CURRENT','A',1,12,'a','cached','{}'),
            (2,'CURRENT','B',1,12,'b','cached','{}')",
        )
        .execute(conn)
        .unwrap();
        let mut changes = Changes {
            removed: vec![2],
            updated: vec![State {
                id: 1,
                progress: 12,
                status: "COMPLETED".into(),
            }],
            ..Default::default()
        };
        diesel::sql_query(
            "CREATE TRIGGER fail BEFORE UPDATE ON entries BEGIN SELECT RAISE(ABORT, 'fail'); END",
        )
        .execute(conn)
        .unwrap();
        assert!(apply_to(conn, 7, &changes).is_err());
        let load = |conn: &mut SqliteConnection| {
            diesel::sql_query("SELECT * FROM entries")
                .load::<Entry>(conn)
                .unwrap()
        };
        assert_eq!(load(conn).len(), 2);
        diesel::sql_query("DROP TRIGGER fail")
            .execute(conn)
            .unwrap();
        apply_to(conn, 7, &changes).unwrap();
        let rows = load(conn);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].progress, 12);
        assert_eq!(rows[0].cover_data.as_deref(), Some("cached"));
        changes.details = rows;
        changes.details[0].cover_data = None;
        apply_to(conn, 7, &changes).unwrap();
        assert_eq!(load(conn)[0].cover_data.as_deref(), Some("cached"));
        changes.details[0].cover_url = Some("new".into());
        apply_to(conn, 7, &changes).unwrap();
        assert!(load(conn)[0].cover_data.is_none());
    }
}
