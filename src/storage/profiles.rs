use super::*;

#[derive(Clone, Debug, QueryableByName)]
pub struct SavedProfile {
    #[diesel(sql_type = BigInt)]
    pub user_id: i64,
    #[diesel(sql_type = Nullable<Text>)]
    pub name: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub last_sync: Option<String>,
    #[diesel(sql_type = BigInt)]
    pub titles: i64,
    #[diesel(sql_type = BigInt)]
    pub pending: i64,
}

impl SavedProfile {
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| match self.user_id {
            0 => "Offline library".into(),
            UNVERIFIED => "Previous login".into(),
            id => format!("AniList · ID {id}"),
        })
    }
}

pub fn profiles() -> AppResult<Vec<SavedProfile>> {
    profiles_on(&mut connection()?)
}

pub(super) fn profiles_on(conn: &mut SqliteConnection) -> AppResult<Vec<SavedProfile>> {
    Ok(diesel::sql_query(
        "SELECT p.user_id, p.name, p.last_sync,
        (SELECT COUNT(*) FROM entries WHERE user_id = p.user_id) AS titles,
        (SELECT COUNT(*) FROM pending_progress WHERE user_id = p.user_id) AS pending
        FROM profiles p ORDER BY p.name COLLATE NOCASE, p.user_id",
    )
    .load(conn)?)
}

pub(super) fn remember(conn: &mut SqliteConnection, id: i64, name: Option<&str>) -> AppResult<()> {
    diesel::sql_query(
        "INSERT INTO profiles(user_id,name) VALUES (?,?)
        ON CONFLICT(user_id) DO UPDATE SET name = COALESCE(excluded.name,profiles.name)",
    )
    .bind::<BigInt, _>(id)
    .bind::<Nullable<Text>, _>(name)
    .execute(conn)?;
    Ok(())
}

pub(super) fn activate(conn: &mut SqliteConnection, id: i64) -> AppResult<()> {
    let n = diesel::sql_query(
        "INSERT OR REPLACE INTO settings(key,value)
        SELECT 'library_owner', CAST(user_id AS TEXT) FROM profiles WHERE user_id=?",
    )
    .bind::<BigInt, _>(id)
    .execute(conn)?;
    if n != 1 {
        return Err("Missing profile".into());
    }
    Ok(())
}

// Only commit the selected profile when the OS accepted the verified login.
pub fn connect_profile(
    id: i64,
    name: &str,
    save: impl FnOnce() -> AppResult<()>,
) -> AppResult<Snapshot> {
    let db = &mut connection()?;
    db.immediate_transaction(|db| connect_on(db, id, name, save))
}

pub fn confirm_profile(
    expected: Option<i64>,
    id: i64,
    name: &str,
    save: impl FnOnce() -> AppResult<()>,
) -> AppResult<Snapshot> {
    confirm_on(&mut connection()?, expected, id, name, save)
}

fn confirm_on(
    db: &mut SqliteConnection,
    expected: Option<i64>,
    id: i64,
    name: &str,
    save: impl FnOnce() -> AppResult<()>,
) -> AppResult<Snapshot> {
    db.immediate_transaction(|db| {
        if owner_on(db)? != expected {
            return Err("Profile changed".into());
        }
        connect_on(db, id, name, save)
    })
}

fn connect_on(
    db: &mut SqliteConnection,
    id: i64,
    name: &str,
    save: impl FnOnce() -> AppResult<()>,
) -> AppResult<Snapshot> {
    remember(db, id, Some(name))?;
    activate(db, id)?;
    let snapshot = snapshot_on(db)?;
    save()?;
    Ok(snapshot)
}

pub fn register(id: i64, name: Option<&str>) -> AppResult<()> {
    remember(&mut connection()?, id, name)
}

pub struct Snapshot {
    pub entries: Vec<Entry>,
    pub owner: Option<i64>,
    pub pending: Vec<Edit>,
    pub last_sync: Option<String>,
}

impl Snapshot {
    pub fn load() -> AppResult<Self> {
        connection()?.transaction(snapshot_on)
    }

    pub fn switch(id: i64) -> AppResult<Self> {
        connection()?.immediate_transaction(|conn| {
            activate(conn, id)?;
            snapshot_on(conn)
        })
    }
}

pub(super) fn snapshot_on(conn: &mut SqliteConnection) -> AppResult<Snapshot> {
    let owner = owner_on(conn)?;
    let Some(user) = owner else {
        return Ok(Snapshot {
            entries: vec![],
            owner,
            pending: vec![],
            last_sync: None,
        });
    };
    let last_sync = diesel::sql_query(
        "SELECT last_sync AS value FROM profiles
        WHERE user_id=? AND last_sync IS NOT NULL",
    )
    .bind::<BigInt, _>(user)
    .get_result::<Setting>(conn)
    .optional()?
    .map(|s| s.value);
    Ok(Snapshot {
        entries: entries_on(conn, user)?,
        owner,
        pending: pending_on(conn, user)?,
        last_sync,
    })
}

pub(super) fn owner_on(conn: &mut SqliteConnection) -> AppResult<Option<i64>> {
    diesel::sql_query("SELECT value FROM settings WHERE key='library_owner'")
        .get_result::<Setting>(conn)
        .optional()?
        .map(|s| Ok(s.value.parse()?))
        .transpose()
}

pub(super) fn entries_on(conn: &mut SqliteConnection, user: i64) -> AppResult<Vec<Entry>> {
    Ok(
        diesel::sql_query("SELECT * FROM entries WHERE user_id=? ORDER BY title COLLATE NOCASE")
            .bind::<BigInt, _>(user)
            .load(conn)?,
    )
}

// The pre-profile login stays in its original OS slot. No credential needs
// copying or deleting on upgrade. A bare token has no verified owner yet.
pub const UNVERIFIED: i64 = -1;

pub fn legacy_slot() -> AppResult<Option<i64>> {
    Ok(
        diesel::sql_query("SELECT value FROM settings WHERE key='legacy_login'")
            .get_result::<Setting>(&mut connection()?)
            .optional()?
            .map(|s| s.value.parse())
            .transpose()?,
    )
}

pub fn adopt_login(id: i64, name: Option<&str>) -> AppResult<()> {
    connection()?.immediate_transaction(|db| adopt_on(db, id, name))
}

fn adopt_on(db: &mut SqliteConnection, id: i64, name: Option<&str>) -> AppResult<()> {
    if id != 0 {
        remember(db, id, name)?;
        if owner_on(db)?.is_none() {
            activate(db, id)?;
        }
    }
    diesel::sql_query("INSERT OR REPLACE INTO settings(key,value) VALUES ('legacy_login',?)")
        .bind::<Text, _>(id.to_string())
        .execute(db)?;
    Ok(())
}

pub fn resolve_legacy(id: i64, name: &str, save: impl FnOnce() -> AppResult<()>) -> AppResult<()> {
    connection()?.immediate_transaction(|db| {
        adopt_on(db, id, Some(name))?;
        activate(db, id)?;
        diesel::sql_query("DELETE FROM profiles WHERE user_id = -1").execute(db)?;
        save()
    })
}

pub fn profile_data(user: i64) -> AppResult<LocalData> {
    profile_data_on(&mut connection()?, user)
}

fn profile_data_on(db: &mut SqliteConnection, user: i64) -> AppResult<LocalData> {
    if owner_on(db)? != Some(user) {
        return Err("Profile changed".into());
    }
    Ok(diesel::sql_query(
        "SELECT COUNT(*) AS edits, COUNT(DISTINCT user_id) AS accounts
        FROM pending_progress WHERE user_id=?",
    )
    .bind::<BigInt, _>(user)
    .get_result(db)?)
}

pub fn remove_profile(user: i64, expected: LocalData) -> AppResult<Snapshot> {
    let db = &mut connection()?;
    use diesel::connection::SimpleConnection;
    db.batch_execute("PRAGMA secure_delete = ON")?;
    db.immediate_transaction(|db| remove_on(db, user, expected))
}

fn remove_on(db: &mut SqliteConnection, user: i64, expected: LocalData) -> AppResult<Snapshot> {
    if profile_data_on(db, user)? != expected {
        return Err("Pending edits changed".into());
    }
    for table in ["editor_data", "entries", "pending_progress", "profiles"] {
        diesel::sql_query(format!("DELETE FROM {table} WHERE user_id=?"))
            .bind::<BigInt, _>(user)
            .execute(db)?;
    }
    diesel::sql_query("UPDATE settings SET value='0' WHERE key='legacy_login' AND value=?")
        .bind::<Text, _>(user.to_string())
        .execute(db)?;
    diesel::sql_query("DELETE FROM settings WHERE key='library_owner'").execute(db)?;
    if let Some(next) = profiles_on(db)?.first() {
        activate(db, next.user_id)?;
    }
    snapshot_on(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_profile_removal_rolls_back_the_database() {
        let db = &mut connection().unwrap();
        adopt_on(db, 7, Some("First")).unwrap();
        diesel::sql_query("INSERT INTO pending_progress(user_id,id,progress) VALUES (7,1,1)")
            .execute(db)
            .unwrap();
        diesel::sql_query(
            "CREATE TRIGGER stop BEFORE DELETE ON profiles BEGIN SELECT RAISE(ABORT,'stop'); END",
        )
        .execute(db)
        .unwrap();
        let data = profile_data_on(db, 7).unwrap();
        assert!(
            db.immediate_transaction(|db| remove_on(db, 7, data))
                .is_err()
        );
        assert_eq!(snapshot_on(db).unwrap().pending.len(), 1);
        assert_eq!(owner_on(db).unwrap(), Some(7));
    }

    #[test]
    fn browser_confirmation_checks_the_selected_profile_before_writing_credentials() {
        use keyring::{Entry, Error, mock::MockCredential};
        let db = &mut connection().unwrap();
        adopt_on(db, 7, Some("First")).unwrap();
        diesel::sql_query("INSERT INTO pending_progress(user_id,id,progress) VALUES (7,1,1)")
            .execute(db)
            .unwrap();
        let login = Entry::new_with_credential(Box::new(MockCredential::default()));
        login.set_password("original").unwrap();
        for expected in [None, Some(8), Some(7)] {
            if expected == Some(7) {
                login
                    .get_credential()
                    .downcast_ref::<MockCredential>()
                    .unwrap()
                    .set_error(Error::Invalid("test".into(), "unavailable".into()));
            }
            let result = confirm_on(db, expected, 8, "Second", || {
                login.set_password("replacement")?;
                Ok(())
            });
            assert!(result.is_err());
            assert!(login.get_password().unwrap() == "original");
            let snapshot = snapshot_on(db).unwrap();
            assert_eq!(snapshot.owner, Some(7));
            assert_eq!(snapshot.pending.len(), 1);
            assert_eq!(profiles_on(db).unwrap().len(), 1);
        }
        let snapshot = confirm_on(db, Some(7), 8, "Second", || {
            login.set_password("replacement")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(snapshot.owner, Some(8));
        assert!(snapshot.pending.is_empty());
        assert_eq!(pending_on(db, 7).unwrap().len(), 1);
        assert!(login.get_password().unwrap() == "replacement");
    }

    #[test]
    fn failed_credential_write_does_not_replace_a_profile_or_activate_an_empty_one() {
        let db = &mut connection().unwrap();
        adopt_on(db, 7, Some("First")).unwrap();
        for user in [7, 8] {
            let result = db
                .immediate_transaction(|db| connect_on(db, user, "Other", || Err("denied".into())));
            assert!(result.is_err());
            assert_eq!(owner_on(db).unwrap(), Some(7));
            let profiles = profiles_on(db).unwrap();
            assert_eq!(profiles.len(), 1);
            assert_eq!(profiles[0].label(), "First");
        }
    }

    #[test]
    fn new_returning_and_removed_profiles_isolate_overlapping_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profiles.sqlite3");
        let open = || SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        let mut db = open();
        db.run_pending_migrations(MIGRATIONS).unwrap();
        let a = Entry {
            id: 1,
            title: "Shared".into(),
            status: "CURRENT".into(),
            progress: 1,
            episodes: Some(12),
            cover_url: None,
            cover_data: None,
            details: "{}".into(),
        };
        apply_to(&mut db, 7, &Changes::default()).unwrap();
        insert_on(&mut db, 7, &a, "first").unwrap();
        queue_on(
            &mut db,
            Edit {
                user_id: 7,
                id: 1,
                progress: 2,
                patch: None,
            },
        )
        .unwrap();
        // An existing login for another account must never claim this database.
        adopt_on(&mut db, 8, Some("Second")).unwrap();
        assert_eq!(owner_on(&mut db).unwrap(), Some(7));
        activate(&mut db, 8).unwrap();
        let fresh = snapshot_on(&mut db).unwrap();
        assert!(fresh.entries.is_empty() && fresh.pending.is_empty() && fresh.last_sync.is_none());
        insert_on(&mut db, 8, &a, "second").unwrap();
        queue_on(
            &mut db,
            Edit {
                user_id: 8,
                id: 1,
                progress: 6,
                patch: None,
            },
        )
        .unwrap();
        drop(db);
        let mut db = open();
        let restored = snapshot_on(&mut db).unwrap();
        assert_eq!(restored.owner, Some(8));
        assert_eq!(restored.entries[0].progress, 6);
        assert_eq!(restored.pending[0].user_id, 8);
        assert_eq!(
            editor_data_on(&mut db, 8, 1).unwrap().as_deref(),
            Some("second")
        );
        activate(&mut db, 7).unwrap();
        let old = snapshot_on(&mut db).unwrap();
        assert_eq!(old.entries[0].progress, 2);
        assert!(old.last_sync.is_some());
        assert_eq!(
            editor_data_on(&mut db, 7, 1).unwrap().as_deref(),
            Some("first")
        );
        assert!(remove_on(&mut db, 7, LocalData::default()).is_err());
        let remaining = remove_on(
            &mut db,
            7,
            LocalData {
                edits: 1,
                accounts: 1,
            },
        )
        .unwrap();
        assert_eq!(remaining.owner, Some(8));
        assert_eq!(remaining.pending[0].progress, 6);
        assert_eq!(profiles_on(&mut db).unwrap().len(), 1);
        assert!(editor_data_on(&mut db, 7, 1).unwrap().is_none());
        assert!(pending_on(&mut db, 7).unwrap().is_empty());
        assert!(entries_on(&mut db, 7).unwrap().is_empty());
        assert!(activate(&mut db, 7).is_err());
    }
}
