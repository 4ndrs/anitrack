use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer, Nullable, Text};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use serde_json::{Map, Value};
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
    // Even tests exercising the live controller must never open the user's library.
    let mut conn = if cfg!(test) {
        SqliteConnection::establish(":memory:")?
    } else {
        let dirs = directories::ProjectDirs::from("", "", "anitrack")
            .ok_or("Could not find app data directory")?;
        std::fs::create_dir_all(dirs.data_dir())?;
        let path = dirs.data_dir().join("anitrack.sqlite3");
        SqliteConnection::establish(path.to_str().ok_or("Invalid database path")?)?
    };
    conn.run_pending_migrations(MIGRATIONS)
        .map_err(|e| e.to_string())?;
    Ok(conn)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, QueryableByName)]
pub struct LocalData {
    #[diesel(sql_type = BigInt)]
    pub edits: i64,
    #[diesel(sql_type = BigInt)]
    pub accounts: i64,
}

pub fn local_data() -> AppResult<LocalData> {
    local_data_on(&mut connection()?)
}

fn local_data_on(conn: &mut SqliteConnection) -> AppResult<LocalData> {
    // Switching accounts replaces the displayed list, but retains each account's edits.
    Ok(diesel::sql_query(
        "SELECT COUNT(*) AS edits, COUNT(DISTINCT user_id) AS accounts FROM pending_progress",
    )
    .get_result(conn)?)
}

pub fn clear_local(expected: LocalData) -> AppResult<()> {
    clear_local_on(&mut connection()?, expected)
}

fn clear_local_on(conn: &mut SqliteConnection, expected: LocalData) -> AppResult<()> {
    use diesel::connection::SimpleConnection;
    conn.batch_execute("PRAGMA secure_delete = ON")?;
    conn.immediate_transaction(|conn| {
        if local_data_on(conn)? != expected {
            return Err("Pending edits changed after confirmation".into());
        }
        conn.batch_execute(
            "DELETE FROM pending_progress;
             DELETE FROM editor_data;
             DELETE FROM entries;
             UPDATE profiles SET last_sync=NULL;",
        )?;
        Ok(())
    })
}

mod profiles;
pub use profiles::*;
use profiles::{activate, owner_on};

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

#[derive(QueryableByName, PartialEq, Debug)]
pub struct State {
    #[diesel(sql_type = Integer)]
    pub id: i32,
    #[diesel(sql_type = Text)]
    pub status: String,
    #[diesel(sql_type = Integer)]
    pub progress: i32,
}

pub fn states(user: i64) -> AppResult<Vec<State>> {
    Ok(
        diesel::sql_query("SELECT id, status, progress FROM entries WHERE user_id=?")
            .bind::<BigInt, _>(user)
            .load(&mut connection()?)?,
    )
}

#[derive(Default)]
pub struct Changes {
    pub fields: Vec<(i32, String)>,
    pub details: Vec<Entry>,
    pub updated: Vec<State>,
    pub removed: Vec<i32>,
}

fn put_entry(conn: &mut SqliteConnection, user: i64, e: &Entry) -> diesel::QueryResult<()> {
    diesel::sql_query("INSERT INTO entries (user_id,id, status, title, progress, episodes, cover_url, details)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(user_id,id) DO UPDATE SET
                status = excluded.status, title = excluded.title, progress = excluded.progress,
                episodes = excluded.episodes, details = excluded.details, cover_url = excluded.cover_url,
                cover_data = CASE WHEN entries.cover_url IS excluded.cover_url THEN entries.cover_data END")
                .bind::<BigInt,_>(user).bind::<Integer, _>(e.id)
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
        if diesel::sql_query("SELECT id,status,progress FROM entries WHERE user_id=? AND id=?")
            .bind::<BigInt, _>(user)
            .bind::<Integer, _>(entry.id)
            .get_result::<State>(conn)
            .optional()?
            .is_some()
        {
            return Err("Entry already exists".into());
        }
        put_entry(conn, user, entry)?;
        put_fields(conn, user, entry.id, fields)?;
        Ok(())
    })
}

pub fn apply(user_id: i64, changes: &Changes) -> AppResult<()> {
    connection()?.immediate_transaction(|conn| {
        if owner_on(conn)? != Some(user_id) {
            return Err("Library account changed".into());
        }
        apply_to(conn, user_id, changes)
    })
}

fn apply_to(conn: &mut SqliteConnection, user_id: i64, changes: &Changes) -> AppResult<()> {
    conn.transaction::<_, Box<dyn Error + Send + Sync>, _>(|conn| {
        profiles::remember(conn,user_id,None)?;
        activate(conn,user_id)?;
        for (id,value) in &changes.fields {
            put_fields(conn,user_id,*id,value)?;
        }
        for id in &changes.removed {
            diesel::sql_query("DELETE FROM editor_data WHERE user_id=? AND id = ?").bind::<BigInt,_>(user_id).bind::<Integer,_>(*id).execute(conn)?;
            diesel::sql_query("DELETE FROM entries WHERE user_id=? AND id = ?").bind::<BigInt,_>(user_id)
                .bind::<Integer, _>(*id)
                .execute(conn)?;
        }
        for state in &changes.updated {
            diesel::sql_query("UPDATE entries SET status = ?, progress = ? WHERE user_id=? AND id = ?")
                .bind::<Text, _>(&state.status)
                .bind::<Integer, _>(state.progress)
                .bind::<BigInt,_>(user_id)
                .bind::<Integer, _>(state.id)
                .execute(conn)?;
        }
        for e in &changes.details {
            put_entry(conn,user_id,e)?;
        }
        // A complete snapshot confirmed these entries were deleted remotely.
        // Leave pending edits for other accounts intact when switching libraries.
        diesel::sql_query("DELETE FROM pending_progress WHERE user_id = ?
            AND NOT EXISTS (SELECT 1 FROM entries WHERE entries.user_id = pending_progress.user_id AND entries.id = pending_progress.id)")
            .bind::<BigInt, _>(user_id)
            .execute(conn)?;
        diesel::sql_query("UPDATE profiles SET last_sync = 'Last synced ' || datetime('now') || ' UTC' WHERE user_id=?")
            .bind::<BigInt,_>(user_id).execute(conn)?;
        Ok(())
    })
}

pub fn missing_covers(user: i64) -> AppResult<Vec<Entry>> {
    Ok(diesel::sql_query(
        "SELECT * FROM entries WHERE user_id=? AND cover_url IS NOT NULL AND cover_data IS NULL",
    )
    .bind::<BigInt, _>(user)
    .load(&mut connection()?)?)
}

pub fn save_covers(user: i64, entries: &[Entry]) -> AppResult<()> {
    connection()?.transaction::<_, diesel::result::Error, _>(|conn| {
        for entry in entries {
            if let Some(data) = &entry.cover_data {
                diesel::sql_query(
                    "UPDATE entries SET cover_data = ? WHERE user_id=? AND id = ? AND cover_url = ?",
                )
                .bind::<Text, _>(data).bind::<BigInt,_>(user)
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
#[serde(rename_all = "camelCase")]
pub struct ProgressResult {
    pub status: String,
    pub repeat: u32,
    pub started_at: Value,
    pub completed_at: Value,
}

impl ProgressResult {
    pub fn update_fields(&self, fields: &mut Map<String, Value>) {
        fields.insert("repeat".into(), self.repeat.into());
        fields.insert("startedAt".into(), self.started_at.clone());
        fields.insert("completedAt".into(), self.completed_at.clone());
    }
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
    owner_on(&mut connection().ok()?).ok()?
}

pub fn pending(user_id: i64) -> AppResult<Vec<Edit>> {
    pending_on(&mut connection()?, user_id)
}

fn pending_on(conn: &mut SqliteConnection, user_id: i64) -> AppResult<Vec<Edit>> {
    Ok(
        diesel::sql_query("SELECT * FROM pending_progress WHERE user_id = ? ORDER BY id")
            .bind::<BigInt, _>(user_id)
            .load(conn)?,
    )
}

fn queue_on(conn: &mut SqliteConnection, edit: Edit) -> AppResult<()> {
    conn.transaction::<_, diesel::result::Error, _>(|conn| {
        let changed = diesel::sql_query(
            "UPDATE entries SET progress = ? WHERE user_id=? AND id = ?
            AND (episodes IS NULL OR ? <= episodes OR ? < progress)
            AND EXISTS (SELECT 1 FROM settings WHERE key = 'library_owner' AND value = ?)",
        )
        .bind::<Integer, _>(edit.progress)
        .bind::<BigInt, _>(edit.user_id)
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
                "UPDATE entries SET status = ? WHERE user_id=? AND id = ?
                AND EXISTS (SELECT 1 FROM settings WHERE key = 'library_owner' AND value = ?)",
            )
            .bind::<Text, _>(&saved.status)
            .bind::<BigInt, _>(edit.user_id)
            .bind::<Integer, _>(edit.id)
            .bind::<Text, _>(edit.user_id.to_string())
            .execute(conn)?;
            if changed == 0 {
                // Older versions kept unsent edits when replacing the single
                // cached library. The next complete sync supplies those rows.
                if owner_on(conn)? == Some(edit.user_id) {
                    return Ok(true);
                }
                return Err("Library account changed".into());
            }
            // Older libraries still need the lazy fetch for notes, dates and score.
            if let Some(data) = editor_data_on(conn, edit.user_id, edit.id)? {
                let mut fields: serde_json::Map<String, serde_json::Value> =
                    serde_json::from_str(&data)?;
                saved.update_fields(&mut fields);
                put_fields(
                    conn,
                    edit.user_id,
                    edit.id,
                    &serde_json::to_string(&fields)?,
                )?;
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

pub fn cache_conflict(edit: &Edit, fields: &Map<String, Value>) -> AppResult<()> {
    cache_conflict_on(&mut connection()?, edit, fields)
}

fn cache_conflict_on(
    conn: &mut SqliteConnection,
    edit: &Edit,
    fields: &Map<String, Value>,
) -> AppResult<()> {
    conn.transaction(|conn| {
        // A failed refresh never applies the snapshot. Keep only the conflicting
        // counterpart so the editor can show and validate the pending dates.
        let current = diesel::sql_query(
            "SELECT * FROM pending_progress WHERE user_id = ? AND id = ?
            AND EXISTS (SELECT 1 FROM settings WHERE key = 'library_owner' AND value = ?)",
        )
        .bind::<BigInt, _>(edit.user_id)
        .bind::<Integer, _>(edit.id)
        .bind::<Text, _>(edit.user_id.to_string())
        .get_result::<Edit>(conn)
        .optional()?;
        if current.as_ref() != Some(edit) {
            return Ok(());
        }
        if let Some(data) = editor_data_on(conn, edit.user_id, edit.id)? {
            let mut cached: Map<String, Value> = serde_json::from_str(&data)?;
            let pending = edit.values()?;
            for key in ["startedAt", "completedAt"] {
                if !pending.contains_key(key)
                    && let Some(date) = fields.get(key)
                {
                    cached.insert(key.into(), date.clone());
                }
            }
            put_fields(
                conn,
                edit.user_id,
                edit.id,
                &serde_json::to_string(&cached)?,
            )?;
        }
        Ok(())
    })
}

pub fn editor_data(user: i64, id: i32) -> AppResult<Option<String>> {
    editor_data_on(&mut connection()?, user, id)
}

fn editor_data_on(conn: &mut SqliteConnection, user: i64, id: i32) -> AppResult<Option<String>> {
    Ok(
        diesel::sql_query("SELECT value FROM editor_data WHERE user_id=? AND id = ?")
            .bind::<BigInt, _>(user)
            .bind::<Integer, _>(id)
            .get_result::<Setting>(conn)
            .optional()?
            .map(|s| s.value),
    )
}

pub fn cache_fields(user: i64, id: i32, value: &str) -> AppResult<()> {
    put_fields(&mut connection()?, user, id, value)?;
    Ok(())
}

fn put_fields(
    conn: &mut SqliteConnection,
    user: i64,
    id: i32,
    value: &str,
) -> diesel::QueryResult<()> {
    diesel::sql_query("INSERT INTO editor_data (user_id,id,value) VALUES (?,?,?) ON CONFLICT(user_id,id) DO UPDATE SET value = excluded.value WHERE value != excluded.value")
        .bind::<BigInt,_>(user).bind::<Integer,_>(id).bind::<Text,_>(value).execute(conn)?;
    Ok(())
}

pub fn save_changes(
    user: i64,
    entry: &Entry,
    changes: Map<String, Value>,
) -> AppResult<(Edit, String)> {
    let conn = &mut connection()?;
    let local =
        diesel::sql_query("SELECT date('now','localtime') AS value").get_result::<Setting>(conn)?;
    let today = crate::progress::date_input(&local.value)?;
    save_changes_on(conn, user, entry, changes, &today)
}

fn save_changes_on(
    conn: &mut SqliteConnection,
    user: i64,
    entry: &Entry,
    mut changes: Map<String, Value>,
    today: &Value,
) -> AppResult<(Edit, String)> {
    conn.transaction(|conn| {
        let mut fields = editor_data_on(conn, user, entry.id)?
            .map(|s| serde_json::from_str::<Map<String, Value>>(&s))
            .transpose()?;
        let previous =
            diesel::sql_query("SELECT * FROM pending_progress WHERE user_id = ? AND id = ?")
                .bind::<BigInt, _>(user)
                .bind::<Integer, _>(entry.id)
                .get_result::<Edit>(conn)
                .optional()?;
        let current =
            diesel::sql_query("SELECT id,status,progress FROM entries WHERE user_id=? AND id = ?")
                .bind::<BigInt, _>(user)
                .bind::<Integer, _>(entry.id)
                .get_result::<State>(conn)?;
        let progress = changes
            .get("progress")
            .map(|n| serde_json::from_value(n.clone()))
            .transpose()?
            .unwrap_or(current.progress);
        // A pending clear looks like an empty date in the editor cache.
        let pending = previous.as_ref().map(Edit::values).transpose()?;
        if let Some(old) = &pending {
            for key in ["startedAt", "completedAt"] {
                if let Some(value) = old.get(key) {
                    changes.entry(key).or_insert_with(|| value.clone());
                }
            }
        }
        let empty = Map::new();
        let cached = fields.as_ref().unwrap_or(&empty);
        crate::progress::advance(
            &current,
            progress,
            entry.episodes,
            cached,
            &mut changes,
            today,
        )?;
        crate::progress::validate_dates(cached, &changes)?;
        let status = changes
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or(&current.status)
            .to_owned();
        let mut edit = Edit {
            user_id: user,
            id: entry.id,
            progress,
            patch: Some(serde_json::to_string(&changes)?),
        };
        if let Some(pending) = pending {
            edit.merge(pending)?;
        }
        queue_on(conn, edit.clone())?;
        diesel::sql_query("UPDATE entries SET status = ? WHERE user_id=? AND id = ?")
            .bind::<Text, _>(&status)
            .bind::<BigInt, _>(edit.user_id)
            .bind::<Integer, _>(edit.id)
            .execute(conn)?;
        if let Some(fields) = &mut fields {
            changes.remove("status");
            changes.remove("progress");
            fields.extend(changes);
            put_fields(conn, edit.user_id, edit.id, &serde_json::to_string(fields)?)?;
        }
        Ok((edit, status))
    })
}

pub fn forget(user: i64, id: i32) -> AppResult<()> {
    forget_on(&mut connection()?, user, id)
}

fn forget_on(conn: &mut SqliteConnection, user: i64, id: i32) -> AppResult<()> {
    conn.transaction::<_, diesel::result::Error, _>(|conn| {
        let owner = diesel::sql_query("SELECT value FROM settings WHERE key='library_owner'")
            .get_result::<Setting>(conn)?;
        if owner.value != user.to_string() {
            return Err(diesel::result::Error::NotFound);
        }
        diesel::sql_query("DELETE FROM pending_progress WHERE user_id = ? AND id = ?")
            .bind::<BigInt, _>(user)
            .bind::<Integer, _>(id)
            .execute(conn)?;
        diesel::sql_query("DELETE FROM entries WHERE user_id=? AND id = ?")
            .bind::<BigInt, _>(user)
            .bind::<Integer, _>(id)
            .execute(conn)?;
        diesel::sql_query("DELETE FROM editor_data WHERE user_id=? AND id = ?")
            .bind::<BigInt, _>(user)
            .bind::<Integer, _>(id)
            .execute(conn)?;
        Ok(())
    })?;
    Ok(())
}

// The demo exercises the real migrations, validation, and local edit transactions.
// It has no application data path and never creates a credential or sync worker.
#[cfg(any(test, feature = "demo"))]
pub struct Scratch(SqliteConnection);

#[cfg(any(test, feature = "demo"))]
impl Scratch {
    pub const USER: i64 = 1;
    pub fn new() -> AppResult<Self> {
        let mut conn = SqliteConnection::establish(":memory:")?;
        conn.run_pending_migrations(MIGRATIONS)?;
        apply_to(&mut conn, Self::USER, &Changes::default())?;
        Ok(Self(conn))
    }

    pub fn insert(&mut self, entry: &Entry, fields: &Value) -> AppResult<()> {
        insert_on(&mut self.0, Self::USER, entry, &fields.to_string())
    }

    pub fn fields(&mut self, id: i32) -> AppResult<Value> {
        let data = editor_data_on(&mut self.0, Self::USER, id)?.ok_or("Missing demo fields")?;
        Ok(serde_json::from_str(&data)?)
    }

    pub fn save(
        &mut self,
        entry: &Entry,
        changes: Map<String, Value>,
    ) -> AppResult<(Edit, String)> {
        let date = chrono::Local::now().date_naive().to_string();
        let today = crate::progress::date_input(&date)?;
        let result = save_changes_on(&mut self.0, Self::USER, entry, changes, &today)?;
        acknowledge_on(&mut self.0, &result.0, None)?;
        Ok(result)
    }

    pub fn remove(&mut self, id: i32) -> AppResult<()> {
        forget_on(&mut self.0, Self::USER, id)
    }
}

#[cfg(test)]
mod tests {
    use super::profiles::{entries_on, profiles_on};
    use super::*;
    use serde_json::json;

    #[test]
    fn upgrading_preserves_library_owner_and_other_profiles_pending_edits() {
        use diesel::connection::SimpleConnection;
        let mut db = SqliteConnection::establish(":memory:").unwrap();
        for _ in 0..3 {
            db.run_next_migration(MIGRATIONS).unwrap();
        }
        db.batch_execute(
            "INSERT INTO settings VALUES ('library_owner','7'),('last_sync','yesterday');
            INSERT INTO entries VALUES (1,'CURRENT','Shared',3,12,'url','cover','{}');
            INSERT INTO editor_data VALUES (1,'notes');
            INSERT INTO pending_progress VALUES (8,1,1,NULL);",
        )
        .unwrap();
        db.run_pending_migrations(MIGRATIONS).unwrap();
        let profiles = profiles_on(&mut db).unwrap();
        assert_eq!(profiles.len(), 2);
        let old = profiles.iter().find(|p| p.user_id == 7).unwrap();
        assert_eq!(old.last_sync.as_deref(), Some("yesterday"));
        assert_eq!(old.titles, 1);
        let other = profiles.iter().find(|p| p.user_id == 8).unwrap();
        assert_eq!((other.titles, other.pending), (0, 1));
        assert_eq!(
            entries_on(&mut db, 7).unwrap()[0].cover_data.as_deref(),
            Some("cover")
        );
        assert_eq!(
            editor_data_on(&mut db, 7, 1).unwrap().as_deref(),
            Some("notes")
        );
        assert_eq!(editor_data_on(&mut db, 8, 1).unwrap(), None);

        activate(&mut db, 8).unwrap();
        let pending = pending_on(&mut db, 8).unwrap().pop().unwrap();
        let saved = ProgressResult {
            status: "COMPLETED".into(),
            repeat: 0,
            started_at: Value::Null,
            completed_at: Value::Null,
        };
        assert!(acknowledge_on(&mut db, &pending, Some(&saved)).unwrap());
        assert!(pending_on(&mut db, 8).unwrap().is_empty());
        assert_eq!(entries_on(&mut db, 7).unwrap()[0].status, "CURRENT");
    }

    #[test]
    fn local_data_warning_counts_pending_edits_across_accounts() {
        let conn = &mut connection().unwrap();
        apply_to(conn, 7, &Changes::default()).unwrap();
        diesel::sql_query(
            "INSERT INTO pending_progress(user_id,id,progress) VALUES (7,1,1),(8,1,2),(8,2,1)",
        )
        .execute(conn)
        .unwrap();
        let summary = local_data_on(conn).unwrap();
        assert_eq!((summary.edits, summary.accounts), (3, 2));
    }

    #[test]
    fn clear_local_data_is_atomic_and_survives_reopening() {
        use diesel::connection::SimpleConnection;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let open = || SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        let mut db = open();
        db.run_pending_migrations(MIGRATIONS).unwrap();
        write_window_size(&mut db, (960, 600)).unwrap();
        apply_to(&mut db, 7, &Changes::default()).unwrap();
        db.batch_execute("INSERT INTO entries(user_id,id,status,title,progress,cover_data,details)
            VALUES(7,1,'CURRENT','Sample',1,'cover','{}');
            INSERT INTO editor_data VALUES(7,1,'notes');
            INSERT INTO pending_progress VALUES(7,1,1,NULL),(8,1,2,NULL);
            CREATE TRIGGER fail_clear BEFORE UPDATE ON profiles BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
        let before = local_data_on(&mut db).unwrap();
        assert!(clear_local_on(&mut db, before).is_err());
        db.batch_execute("DROP TRIGGER fail_clear").unwrap();
        assert!(clear_local_on(&mut db, LocalData::default()).is_err());
        let remaining = |db: &mut SqliteConnection| {
            diesel::sql_query(
                "SELECT CAST((SELECT COUNT(*) FROM entries) +
                (SELECT COUNT(*) FROM editor_data) + (SELECT COUNT(*) FROM pending_progress)
                + (SELECT COUNT(*) FROM profiles WHERE last_sync IS NOT NULL) AS TEXT) AS value",
            )
            .get_result::<Setting>(db)
            .unwrap()
            .value
        };
        assert_eq!(remaining(&mut db), "5");
        clear_local_on(&mut db, before).unwrap();
        drop(db);
        let mut reopened = open();
        assert_eq!(remaining(&mut reopened), "0");
        assert_eq!(read_window_size(&mut reopened), Some((960, 600)));
    }

    #[test]
    fn catalog_insert_is_scoped_and_preserves_sync_state_and_edits() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(conn, 7, &Changes::default()).unwrap();
        diesel::sql_query("UPDATE profiles SET last_sync='previous' WHERE user_id=7")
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
            diesel::sql_query("SELECT last_sync AS value FROM profiles WHERE user_id=7")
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
    fn progress_transitions_only_fill_known_empty_dates() {
        let today = json!({"year":2026,"month":12,"day":27});
        let full = json!({"year":2025,"month":1,"day":12});
        let partial = json!({"year":2025,"month":null,"day":null});
        let future = json!({"year":2027,"month":1,"day":1});
        let empty = json!({"year":null,"month":null,"day":null});
        let blank = json!({"startedAt":empty,"completedAt":empty});
        let complete = json!({"progress":12,"status":"COMPLETED"});
        let start = json!({"progress":1,"status":"CURRENT","startedAt":today});
        let check = |status: &str, old, total, fields: &Value, changes, expected: &Value| {
            let conn = &mut SqliteConnection::establish(":memory:").unwrap();
            conn.run_pending_migrations(MIGRATIONS).unwrap();
            apply_to(conn, 7, &Changes::default()).unwrap();
            let entry = Entry {
                id: 1,
                title: "A".into(),
                status: status.into(),
                progress: old,
                episodes: total,
                cover_url: None,
                cover_data: None,
                details: "{}".into(),
            };
            put_entry(conn, 7, &entry).unwrap();
            if !fields.is_null() {
                put_fields(conn, 7, 1, &fields.to_string()).unwrap();
            }
            let (edit, _) = save_changes_on(
                conn,
                7,
                &entry,
                serde_json::from_value(changes).unwrap(),
                &today,
            )
            .unwrap();
            assert_eq!(
                &Value::Object(edit.values().unwrap()),
                expected,
                "{entry:?}"
            );
            if fields.is_null() {
                assert!(editor_data_on(conn, 7, 1).unwrap().is_none());
            }
        };
        for total in [Some(12), None] {
            check("PLANNING", 0, total, &blank, json!({"progress":1}), &start);
        }
        let finish = json!({"progress":12,"status":"COMPLETED","completedAt":today});
        check(
            "CURRENT",
            11,
            Some(12),
            &json!({"startedAt":full,"completedAt":empty}),
            json!({"progress":12}),
            &finish,
        );
        for fields in [
            json!({"startedAt":future,"completedAt":empty}),
            json!({"startedAt":partial,"completedAt":full}),
            json!({"startedAt":full,"completedAt":partial}),
            json!({"completedAt":empty}),
            Value::Null,
        ] {
            check(
                "CURRENT",
                11,
                Some(12),
                &fields,
                json!({"progress":12}),
                &complete,
            );
        }
        for (status, old, new) in [
            ("CURRENT", 3, 4),
            ("PAUSED", 11, 12),
            ("DROPPED", 0, 1),
            ("COMPLETED", 12, 0),
            ("REPEATING", 0, 1),
        ] {
            let change = json!({"progress":new});
            check(status, old, Some(12), &blank, change.clone(), &change);
        }
        check(
            "REPEATING",
            11,
            Some(12),
            &json!({"repeat":1001}),
            json!({"progress":12}),
            &json!({"progress":12,"status":"COMPLETED","repeat":1001}),
        );
        let rewatch = json!({"repeat":2,"startedAt":full,"completedAt":full});
        check(
            "REPEATING",
            11,
            Some(12),
            &rewatch,
            json!({"progress":12}),
            &json!({"progress":12,"status":"COMPLETED","repeat":3}),
        );
        let paused = json!({"progress":1,"status":"PAUSED"});
        check("PLANNING", 0, Some(1), &blank, paused.clone(), &paused);
        check(
            "PLANNING",
            0,
            Some(1),
            &blank,
            json!({"progress":1,"startedAt":future}),
            &json!({"progress":1,"status":"COMPLETED","startedAt":future}),
        );
        check(
            "CURRENT",
            11,
            Some(12),
            &blank,
            json!({"progress":12,"completedAt":empty}),
            &json!({"progress":12,"status":"COMPLETED","completedAt":empty}),
        );
    }

    #[test]
    fn reject_date_edits_that_contradict_a_partial_date() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(conn, 7, &Changes::default()).unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'CURRENT','A',0,1,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let entry = diesel::sql_query("SELECT * FROM entries")
            .get_result::<Entry>(conn)
            .unwrap();
        put_fields(
            conn,
            7,
            1,
            r#"{"startedAt":{"year":2026},"completedAt":{"year":2026}}"#,
        )
        .unwrap();
        let save = |conn: &mut SqliteConnection, values| {
            save_changes_on(
                conn,
                7,
                &entry,
                serde_json::from_value(values).unwrap(),
                &Value::Null,
            )
        };
        assert!(
            save(
                conn,
                json!({"completedAt":{"year":2025,"month":12,"day":31}})
            )
            .is_err()
        );
        assert!(save(conn, json!({"startedAt":{"year":2027,"month":1,"day":1}})).is_err());
        save(conn, json!({"notes":"keep"})).unwrap();
        save(conn, json!({"completedAt":{"year":2026,"month":1,"day":1}})).unwrap();
    }

    #[test]
    fn a_later_note_cannot_resubmit_a_rejected_finish_date() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(conn, 4, &Changes::default()).unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (4,17,'CURRENT','A',5,6,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let entry = diesel::sql_query("SELECT * FROM entries")
            .get_result::<Entry>(conn)
            .unwrap();
        let finish = json!({"year":2026,"month":12,"day":27});
        let start = json!({"year":2026,"month":12,"day":28});
        put_fields(
            conn,
            4,
            17,
            r#"{"startedAt":null,"completedAt":null,"notes":"original"}"#,
        )
        .unwrap();
        let save = |conn: &mut SqliteConnection, values| {
            save_changes_on(
                conn,
                4,
                &entry,
                serde_json::from_value(values).unwrap(),
                &finish,
            )
        };
        let (pending, _) = save(conn, json!({"progress":6})).unwrap();
        crate::sync::tests::retry_conflict(pending.clone(), |edit, fields| {
            cache_conflict_on(conn, edit, fields)
        });
        assert!(save(conn, json!({"notes":"later"})).is_err());
        let cached: Value =
            serde_json::from_str(&editor_data_on(conn, 4, 17).unwrap().unwrap()).unwrap();
        assert_eq!(
            cached,
            json!({"startedAt":start,"completedAt":finish,"notes":"original"})
        );
        let (fixed, _) = save(conn, json!({"completedAt":start,"notes":"later"})).unwrap();
        assert_eq!(fixed.values().unwrap()["completedAt"], start);
        assert_eq!(fixed.values().unwrap()["notes"], "later");
        let remote = serde_json::from_value(json!({"startedAt":finish})).unwrap();
        cache_conflict_on(conn, &pending, &remote).unwrap();
        apply_to(conn, 5, &Changes::default()).unwrap();
        cache_conflict_on(conn, &fixed, &remote).unwrap();
        let cached: Value =
            serde_json::from_str(&editor_data_on(conn, 4, 17).unwrap().unwrap()).unwrap();
        assert_eq!(cached["startedAt"], start);
    }

    #[test]
    fn rewatch_needs_a_known_count_or_an_explicit_choice() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        apply_to(conn, 7, &Changes::default()).unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'REPEATING','A',0,1,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let entry = diesel::sql_query("SELECT * FROM entries")
            .get_result::<Entry>(conn)
            .unwrap();
        let finish = |conn: &mut SqliteConnection, values| {
            save_changes_on(
                conn,
                7,
                &entry,
                serde_json::from_value(values).unwrap(),
                &Value::Null,
            )
        };
        assert!(
            finish(conn, json!({"progress":1}))
                .unwrap_err()
                .to_string()
                .contains("Sync list")
        );
        put_fields(conn, 7, 1, r#"{"repeat":1000}"#).unwrap();
        let (edit, status) = finish(conn, json!({"progress":1})).unwrap();
        assert_eq!(status, "COMPLETED");
        assert_eq!(edit.values().unwrap()["repeat"], 1000);
    }

    #[test]
    fn later_progress_preserves_pending_clear_and_original_local_day() {
        let conn = &mut SqliteConnection::establish(":memory:").unwrap();
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        let empty = json!({"year":null,"month":null,"day":null});
        let first = json!({"year":2026,"month":12,"day":27});
        let next = json!({"year":2026,"month":12,"day":28});
        let fields = json!({"startedAt":empty,"completedAt":first});
        apply_to(
            conn,
            7,
            &Changes {
                fields: vec![(1, fields.to_string())],
                ..Default::default()
            },
        )
        .unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'PLANNING','A',0,2,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let series = diesel::sql_query("SELECT * FROM entries")
            .get_result::<Entry>(conn)
            .unwrap();
        let (initial, _) = save_changes_on(
            conn,
            7,
            &series,
            serde_json::from_value(json!({"progress":1,"completedAt":empty})).unwrap(),
            &first,
        )
        .unwrap();
        let (last, status) = save_changes_on(
            conn,
            7,
            &series,
            serde_json::from_value(json!({"progress":2})).unwrap(),
            &next,
        )
        .unwrap();
        assert_eq!(status, "COMPLETED");
        assert!(!acknowledge_on(conn, &initial, None).unwrap());
        assert_eq!(
            Value::Object(last.values().unwrap()),
            json!({"progress":2,"status":"COMPLETED","startedAt":first,"completedAt":empty})
        );
        let (note, status) = save_changes_on(
            conn,
            7,
            &series,
            serde_json::from_value(json!({"notes":"late"})).unwrap(),
            &next,
        )
        .unwrap();
        assert_eq!(status, "COMPLETED");
        assert_eq!(note.progress, 2);
    }

    #[test]
    fn planned_movie_moves_to_completed_with_both_dates_before_upload() {
        let path = std::env::temp_dir().join(format!(
            "anitrack-movie-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::File::create_new(&path).unwrap();
        let open = || SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        let mut database = open();
        let conn = &mut database;
        conn.run_pending_migrations(MIGRATIONS).unwrap();
        let empty = json!({"year":null,"month":null,"day":null});
        let fields = json!({"notes":"keep","startedAt":empty,"completedAt":empty});
        apply_to(
            conn,
            7,
            &Changes {
                fields: vec![(1, fields.to_string())],
                ..Default::default()
            },
        )
        .unwrap();
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'PLANNING','A',0,1,NULL,NULL,'{}')")
            .execute(conn)
            .unwrap();
        let entry = || diesel::sql_query("SELECT * FROM entries");
        let movie = entry().get_result::<Entry>(conn).unwrap();
        let today = json!({"year":2026,"month":12,"day":27});
        let (edit, status) = save_changes_on(
            conn,
            7,
            &movie,
            serde_json::from_value(json!({"progress":1})).unwrap(),
            &today,
        )
        .unwrap();
        assert_eq!(status, "COMPLETED");
        assert_eq!(entry().get_result::<Entry>(conn).unwrap().status, status);
        drop(database);
        let mut reopened = open();
        let conn = &mut reopened;
        assert_eq!(
            entry().get_result::<Entry>(conn).unwrap().status,
            "COMPLETED"
        );
        let queued = diesel::sql_query("SELECT * FROM pending_progress")
            .get_result::<Edit>(conn)
            .unwrap();
        assert_eq!(queued, edit);
        assert_eq!(
            serde_json::Value::Object(queued.values().unwrap()),
            json!({"progress":1,"status":"COMPLETED","startedAt":today,"completedAt":today})
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(
                &editor_data_on(conn, 7, 1).unwrap().unwrap()
            )
            .unwrap(),
            json!({"notes":"keep","startedAt":today,"completedAt":today})
        );
        crate::sync::tests::retry_movie(queued, |sent, result| {
            assert!(acknowledge_on(conn, sent, result)?);
            Ok(())
        });
        assert_eq!(
            entry().get_result::<Entry>(conn).unwrap().status,
            "COMPLETED"
        );
        let after: Value =
            serde_json::from_str(&editor_data_on(conn, 7, 1).unwrap().unwrap()).unwrap();
        assert_eq!(
            after,
            json!({"notes":"keep","startedAt":today,"completedAt":today,"repeat":0})
        );
        assert!(
            diesel::sql_query("SELECT * FROM pending_progress")
                .load::<Edit>(conn)
                .unwrap()
                .is_empty()
        );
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
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'CURRENT','A',11,12,NULL,NULL,'{}')")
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
            started_at: Value::Null,
            completed_at: Value::Null,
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
            editor_data_on(conn, 7, 1).unwrap().as_deref(),
            Some(r#"{"completedAt":null,"notes":null,"repeat":0,"startedAt":null}"#)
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
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'CURRENT','A',1,12,NULL,NULL,'{}')")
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
            started_at: Value::Null,
            completed_at: json!({"year":2026,"month":12,"day":26}),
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
            serde_json::json!({"notes":"First watch","repeat":3,"startedAt":null,"completedAt":{"year":2026,"month":12,"day":26}})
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
        diesel::sql_query("INSERT INTO entries VALUES (7,1,'CURRENT','A',1,12,NULL,NULL,'{}')")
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
            started_at: Value::Null,
            completed_at: Value::Null,
        };
        assert!(acknowledge_on(conn, &latest, Some(&current)).unwrap());
        // A legacy library must still fetch its missing editor data on first open.
        assert!(editor_data_on(conn, 7, 1).unwrap().is_none());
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
            (7,1,'CURRENT','A',1,12,'a','cached','{}'),
            (7,2,'CURRENT','B',1,12,'b','cached','{}')",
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
