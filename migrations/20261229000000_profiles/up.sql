-- A library can belong to a different user than the current Keychain login.
-- Never use a credential or a pending edit to guess who owns cached notes.
CREATE TABLE profiles (
    user_id INTEGER PRIMARY KEY,
    name TEXT,
    last_sync TEXT
);
INSERT INTO profiles (user_id,last_sync)
SELECT CAST(value AS INTEGER), (SELECT value FROM settings WHERE key='last_sync')
FROM settings WHERE key='library_owner';

-- Keep an older unowned cache offline and read-only.
INSERT OR IGNORE INTO settings (key,value)
SELECT 'library_owner','0' WHERE EXISTS (SELECT 1 FROM entries)
    OR EXISTS (SELECT 1 FROM editor_data);
INSERT OR IGNORE INTO profiles(user_id)
SELECT CAST(value AS INTEGER) FROM settings WHERE key='library_owner';
INSERT OR IGNORE INTO profiles(user_id) SELECT DISTINCT user_id FROM pending_progress;
INSERT OR IGNORE INTO settings(key,value)
SELECT 'library_owner',CAST(user_id AS TEXT) FROM profiles ORDER BY user_id LIMIT 1;
DELETE FROM settings WHERE key='last_sync';

CREATE TABLE profile_entries (
    user_id BIGINT NOT NULL,
    id INTEGER NOT NULL,
    status TEXT NOT NULL,
    title TEXT NOT NULL,
    progress INTEGER NOT NULL,
    episodes INTEGER,
    cover_url TEXT,
    cover_data TEXT,
    details TEXT NOT NULL,
    PRIMARY KEY (user_id,id)
);
INSERT INTO profile_entries
SELECT (SELECT CAST(value AS INTEGER) FROM settings WHERE key='library_owner'), entries.* FROM entries;
DROP TABLE entries;
ALTER TABLE profile_entries RENAME TO entries;

CREATE TABLE profile_editor_data (
    user_id BIGINT NOT NULL,
    id INTEGER NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (user_id,id)
);
INSERT INTO profile_editor_data
SELECT (SELECT CAST(value AS INTEGER) FROM settings WHERE key='library_owner'), editor_data.* FROM editor_data;
DROP TABLE editor_data;
ALTER TABLE profile_editor_data RENAME TO editor_data;
