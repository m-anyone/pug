//! Import legacy task runs into the host database before scheduling starts.
use anyhow::{Result, ensure};
use sqlx::SqlitePool;

// Report whether the portable database needs compaction. Session cleanup
// shares the same VACUUM so an upgrade only has to rewrite it once.
pub(crate) async fn initialize(pool: &SqlitePool) -> Result<bool> {
    let mut db = pool.acquire().await?;
    sqlx::raw_sql(include_str!("storage/schema.sql"))
        .execute(&mut *db)
        .await?;
    sqlx::query("PRAGMA history.journal_mode=WAL")
        .execute(&mut *db)
        .await?;
    let legacy = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM main.task_run)")
        .fetch_one(&mut *db)
        .await?;
    if !legacy {
        // A previous cleanup (or interruption just before VACUUM) can leave a
        // large free list even with zero live rows. Only older single-file
        // installations have ever allocated a main.task_run sequence.
        let reclaim = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_sequence WHERE name='task_run')
                AND (SELECT freelist_count > 0 FROM pragma_freelist_count)",
        )
        .fetch_one(&mut *db)
        .await?;
        return Ok(reclaim);
    }

    // WAL commits across attached databases can be interrupted independently.
    // Commit the copy first, then verify every row before removing the original.
    // An interrupted import can be retried without replacing newer local rows.
    sqlx::query("PRAGMA history.synchronous=FULL")
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT OR IGNORE INTO history.task_run SELECT * FROM main.task_run")
        .execute(&mut *db)
        .await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let conflict = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT * FROM main.task_run EXCEPT SELECT * FROM history.task_run)",
    )
    .fetch_one(&mut *tx)
    .await?;
    ensure!(
        !conflict,
        "Conflicting task history. Both copies have been preserved"
    );
    // Keep the empty v2 table so a rollback can still start the old program.
    sqlx::query("DELETE FROM main.task_run")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests;
