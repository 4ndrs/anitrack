ALTER TABLE pending_progress ADD COLUMN patch TEXT;
CREATE TABLE editor_data (
    id INTEGER PRIMARY KEY,
    value TEXT NOT NULL
);
