//! Attach host history on every connection, including new pool members.
use anyhow::{Context, Result};
use sqlx::sqlite::SqlitePoolOptions;
use std::path::Path;

pub(super) fn attach(pool: SqlitePoolOptions, history: &Path) -> Result<SqlitePoolOptions> {
    let history = history.to_str().context("Invalid history path")?.to_owned();
    Ok(pool.after_connect(move |db, _| {
        let history = history.clone();
        Box::pin(async move {
            sqlx::query("ATTACH DATABASE ? AS history")
                .bind(history)
                .execute(&mut *db)
                .await?;
            Ok(())
        })
    }))
}
