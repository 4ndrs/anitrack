CREATE TABLE entries (
 id INTEGER PRIMARY KEY NOT NULL,
 status TEXT NOT NULL,
 title TEXT NOT NULL,
 progress INTEGER NOT NULL,
 episodes INTEGER,
 cover_url TEXT,
 cover_data TEXT,
 details TEXT NOT NULL
);
CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
