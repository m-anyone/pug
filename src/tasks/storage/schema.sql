-- Host-local database. Keep the v2 column order for importing legacy runs.
CREATE TABLE IF NOT EXISTS history.task_run (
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
CREATE INDEX IF NOT EXISTS history.task_history ON task_run(task_id, id DESC);
CREATE UNIQUE INDEX IF NOT EXISTS history.task_running ON task_run(task_id) WHERE status = 'running';
CREATE UNIQUE INDEX IF NOT EXISTS history.task_minute ON task_run(task_id, started_at / 60) WHERE trigger = 'scheduled';
