//! Initialize task history on this host before starting the scheduler.
use anyhow::Result;
use sqlx::SqlitePool;

pub(crate) async fn initialize(pool: &SqlitePool) -> Result<()> {
    sqlx::raw_sql(include_str!("storage/schema.sql"))
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
