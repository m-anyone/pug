//! Initialize task history on this host before starting the scheduler.
use anyhow::Result;
use sqlx::SqlitePool;

pub(crate) async fn initialize(pool: &SqlitePool) -> Result<()> {
    sqlx::query("PRAGMA history.journal_mode=WAL")
        .execute(pool)
        .await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // Before backup tasks, every run with an empty user was a reboot.
    // Replace the result trigger atomically with the matching history schema.
    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('task_run','history')")
            .fetch_all(&mut *tx)
            .await?;
    if !columns.is_empty() && !columns.iter().any(|c| c == "action") {
        sqlx::raw_sql(
            "ALTER TABLE history.task_run ADD COLUMN action TEXT;
             UPDATE history.task_run SET action='reboot' WHERE user='';
             DROP TRIGGER IF EXISTS history.audit_task_result;",
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::raw_sql(include_str!("storage/schema.sql"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests;
