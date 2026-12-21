//! Attach the same host databases to every connection in a pool.
use anyhow::{Context, Result};
use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use std::path::Path;

pub(super) fn pool(sessions: &Path, history: Option<&Path>) -> Result<SqlitePoolOptions> {
    let history = history
        .map(|path| {
            path.to_str()
                .context("Invalid history path")
                .map(str::to_owned)
        })
        .transpose()?;
    let sessions = sessions
        .to_str()
        .context("Invalid session path")?
        .to_owned();
    Ok(SqlitePoolOptions::new().after_connect(move |db, _| {
        let history = history.clone();
        let sessions = sessions.clone();
        Box::pin(async move {
            if let Some(history) = history {
                sqlx::query("ATTACH DATABASE ? AS history")
                    .bind(history)
                    .execute(&mut *db)
                    .await?;
            }
            sqlx::query("ATTACH DATABASE ? AS sessions")
                .bind(sessions)
                .execute(db)
                .await?;
            Ok(())
        })
    }))
}

pub(super) async fn initialize(pool: &SqlitePool) -> Result<()> {
    let migrated = crate::tasks::storage::initialize(pool).await?;
    let mut db = pool.acquire().await?;
    // Existing single-file sessions expire on upgrade. The empty original
    // table remains usable by a rolled-back program. A first start also
    // reclaims deleted tokens left in free pages or in a previous WAL.
    let first_start = !super::session::exists(&mut db).await?;
    let legacy: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM main.session)")
        .fetch_one(&mut *db)
        .await?;
    if legacy {
        sqlx::query("DELETE FROM main.session")
            .execute(&mut *db)
            .await?;
    }
    if first_start || migrated || legacy {
        super::backup::compact(&mut db).await?;
    }
    // Create the local schema after compaction so an interrupted upgrade
    // retries the cleanup before accepting a login.
    super::session::initialize(&mut db).await
}
