use diesel::prelude::*;
use diesel::sql_types::{Integer, Nullable, Text};
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use std::error::Error;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
pub type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Debug, PartialEq, QueryableByName)]
pub struct Entry {
    #[diesel(sql_type = Integer)] pub id: i32,
    #[diesel(sql_type = Text)] pub status: String,
    #[diesel(sql_type = Text)] pub title: String,
    #[diesel(sql_type = Integer)] pub progress: i32,
    #[diesel(sql_type = Nullable<Integer>)] pub episodes: Option<i32>,
    #[diesel(sql_type = Nullable<Text>)] pub cover_url: Option<String>,
    #[diesel(sql_type = Nullable<Text>)] pub cover_data: Option<String>,
    #[diesel(sql_type = Text)] pub details: String,
}
#[derive(QueryableByName)]
struct Setting { #[diesel(sql_type = Text)] value: String }

fn connection() -> AppResult<SqliteConnection> {
    let dirs = directories::ProjectDirs::from("", "", "anitrack").ok_or("Could not find app data directory")?;
    std::fs::create_dir_all(dirs.data_dir())?;
    let path = dirs.data_dir().join("anitrack.sqlite3");
    let mut conn = SqliteConnection::establish(path.to_str().ok_or("Invalid database path")?)?;
    conn.run_pending_migrations(MIGRATIONS).map_err(|e| e.to_string())?;
    Ok(conn)
}
pub fn load() -> AppResult<Vec<Entry>> {
    Ok(diesel::sql_query("SELECT * FROM entries ORDER BY title COLLATE NOCASE").load(&mut connection()?)?)
}
pub fn last_sync() -> Option<String> {
    diesel::sql_query("SELECT value FROM settings WHERE key = 'last_sync'").get_result::<Setting>(&mut connection().ok()?).ok().map(|s| s.value)
}
pub fn replace(entries: &[Entry]) -> AppResult<()> {
    let conn = &mut connection()?;
    conn.transaction::<_, diesel::result::Error, _>(|conn| {
        diesel::sql_query("DELETE FROM entries").execute(conn)?;
        for e in entries {
            diesel::sql_query("INSERT INTO entries (id, status, title, progress, episodes, cover_url, cover_data, details) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                .bind::<Integer,_>(e.id).bind::<Text,_>(&e.status).bind::<Text,_>(&e.title).bind::<Integer,_>(e.progress)
                .bind::<Nullable<Integer>,_>(e.episodes).bind::<Nullable<Text>,_>(&e.cover_url).bind::<Nullable<Text>,_>(&e.cover_data).bind::<Text,_>(&e.details).execute(conn)?;
        }
        diesel::sql_query("INSERT OR REPLACE INTO settings (key, value) VALUES ('last_sync', 'Last synced ' || datetime('now') || ' UTC')").execute(conn)?;
        Ok(())
    })?;
    Ok(())
}
