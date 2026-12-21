-- Keep a script and its plans in a single versioned snapshot.
CREATE TABLE task (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    version INTEGER NOT NULL DEFAULT 1,
    saved_minute INTEGER NOT NULL DEFAULT (unixepoch() / 60),
    definition TEXT NOT NULL CHECK (json_valid(definition)),
    request_id TEXT UNIQUE
);

-- History survives deletion. AUTOINCREMENT keeps new tasks separate from old runs.
CREATE TABLE task_run (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    user TEXT NOT NULL,
    revision TEXT NOT NULL,
    trigger TEXT NOT NULL CHECK (trigger IN ('scheduled', 'manual')),
    started_at INTEGER NOT NULL,
    duration_ms INTEGER,
    status TEXT NOT NULL CHECK (status IN ('running', 'success', 'failed', 'timeout', 'skipped', 'interrupted')),
    exit_code INTEGER,
    output TEXT NOT NULL DEFAULT '',
    request_id TEXT UNIQUE
);
CREATE INDEX task_history ON task_run(task_id, id DESC);
CREATE UNIQUE INDEX task_running ON task_run(task_id) WHERE status = 'running';
CREATE UNIQUE INDEX task_minute ON task_run(task_id, started_at / 60) WHERE trigger = 'scheduled';
