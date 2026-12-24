-- Keep a script and its plans in a single versioned snapshot.
CREATE TABLE task (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Numeric IDs can recur when a host switches to another backup.
    task_key TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    version INTEGER NOT NULL DEFAULT 1,
    saved_minute INTEGER NOT NULL DEFAULT (unixepoch() / 60),
    definition TEXT NOT NULL CHECK (json_valid(definition)),
    request_id TEXT UNIQUE
);
