//! Each pooled connection must see both host databases, including connections
//! created later to handle concurrent logins or task dispatches.
use anyhow::{Context, Result};
use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use std::path::Path;

pub(super) fn attach(
    pool: SqlitePoolOptions,
    history: &Path,
    sessions: &Path,
) -> Result<SqlitePoolOptions> {
    let history = history.to_str().context("Invalid history path")?.to_owned();
    let sessions = sessions
        .to_str()
        .context("Invalid session path")?
        .to_owned();
    Ok(pool.after_connect(move |db, _| {
        let history = history.clone();
        let sessions = sessions.clone();
        Box::pin(async move {
            sqlx::query("ATTACH DATABASE ? AS history")
                .bind(history)
                .execute(&mut *db)
                .await?;
            sqlx::query("ATTACH DATABASE ? AS sessions")
                .bind(sessions)
                .execute(db)
                .await?;
            Ok(())
        })
    }))
}

pub(super) async fn initialize(pool: &SqlitePool) -> Result<()> {
    sqlx::query("PRAGMA history.journal_mode=WAL")
        .execute(pool)
        .await?;
    let mut db = pool.acquire().await?;
    // Existing single-file sessions expire on upgrade. The empty original
    // table remains usable by a rolled-back program. A first start also
    // reclaims deleted tokens left in free pages or in a previous WAL.
    let first_start: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM sessions.sqlite_master WHERE type='table' AND name='session')",
    )
    .fetch_one(&mut *db)
    .await?;
    let legacy: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM main.session)")
        .fetch_one(&mut *db)
        .await?;
    if legacy {
        sqlx::query("DELETE FROM main.session")
            .execute(&mut *db)
            .await?;
    }
    if first_start || legacy {
        super::backup::compact(&mut db).await?;
    }
    // Create the local schema after compaction so an interrupted upgrade
    // retries the cleanup before accepting a login.
    sqlx::raw_sql(
        "PRAGMA sessions.journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS sessions.session (
             token_hash BLOB PRIMARY KEY NOT NULL,
             expires INTEGER NOT NULL,
             admin_revision INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS sessions.session_expires ON session(expires);",
    )
    .execute(&mut *db)
    .await?;
    Ok(())
}
