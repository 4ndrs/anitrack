-- Keep edits independent of the currently displayed account's cache.
CREATE TABLE pending_progress (
    user_id BIGINT NOT NULL,
    id INTEGER NOT NULL,
    progress INTEGER NOT NULL CHECK (progress >= 0),
    PRIMARY KEY (user_id, id)
);
