//! Upgrade the single legacy schedule before the task scheduler starts.
use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use sqlx::{SqlitePool, types::Json};

use super::{plan, timer};
use crate::tasks::{Definition, schedule::Plan};

const FILE: &str = "/opt/pug/data/reboot.json";
// Reserved outside the 32-digit hexadecimal request IDs accepted by the API.
const REQUEST_ID: &str = "legacy-reboot-v1";

fn read(file: &Path) -> Result<Option<Vec<Plan>>> {
    match file.symlink_metadata() {
        Ok(meta) => ensure!(meta.is_file(), "Expected a regular file"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    Ok(Some(plan::convert(&fs::read(file)?)?))
}

// Validate the backup before install changes the service. Even an already
// running instance must pass through startup when legacy state is present.
pub(crate) fn pending() -> Result<bool> {
    Ok(read(Path::new(FILE)).context(FILE)?.is_some() || timer::pending()?)
}

pub(crate) async fn migrate(db: &SqlitePool) -> Result<()> {
    apply(Path::new(FILE), db, timer::retire_pending)
        .await
        .context(FILE)
}

async fn apply(
    file: &Path,
    db: &SqlitePool,
    retire: impl FnOnce(bool) -> Result<()>,
) -> Result<()> {
    let Some(plans) = read(file)? else {
        // Legacy units can survive a crash before the first file was saved.
        return retire(false);
    };
    if !plans.is_empty() {
        let task = Definition::reboot("重启主机".into(), plans);
        // Commit the complete definition before touching either legacy resource.
        // A retry after a crash must reuse the same task and preserve any edits.
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let saved = sqlx::query_scalar::<_, Json<Definition>>(
            "SELECT definition FROM task WHERE request_id=?",
        )
        .bind(REQUEST_ID)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(Json(saved)) = saved {
            ensure!(
                task == saved,
                "Legacy plans conflict with the migrated reboot task"
            );
        } else {
            sqlx::query("INSERT INTO task(definition, request_id) VALUES (?, ?)")
                .bind(Json(task))
                .bind(REQUEST_ID)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
    }
    retire(true)?;
    fs::remove_file(file)?;
    fs::File::open(file.parent().context("Missing data directory")?)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests;
