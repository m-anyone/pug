//! One independent root supervisor per run. Only the inner script unit uses
//! the task identity, and only the supervisor holds the output pipe and DB.
use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions, types::Json};
use tokio::{
    process::Command,
    time::{sleep, timeout},
};

use super::{
    Definition,
    runner::{self, Outcome},
    units::ActiveUnits,
};

pub(crate) async fn ensure_idle() -> Result<()> {
    ensure!(
        !ActiveUnits::read().await?.any(),
        "Pug tasks are still running. Wait for them to finish and retry"
    );
    Ok(())
}

fn command(executable: &Path, id: i64) -> Command {
    let mut cmd = Command::new("/usr/bin/systemd-run");
    // Wait for exec, then let the manager own the worker across panel restarts.
    // Only the numeric run ID appears in unit metadata and process arguments.
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .arg(format!("--unit=pug-worker-{id}.service"))
        .args([
            "--collect",
            "--quiet",
            "--no-ask-password",
            "--service-type=exec",
            "--property=TimeoutStartSec=15s",
            "--property=UMask=0077",
            "--setenv=TOKIO_WORKER_THREADS=2",
            "--",
        ])
        .arg(executable)
        .arg("task-worker")
        .arg(id.to_string())
        .kill_on_drop(true);
    cmd
}

pub(super) async fn launch(id: i64) -> Result<()> {
    // Bound concurrent systemd-run clients, independently of script runtime.
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let _slot = SLOTS.acquire().await?;
    let _launch = crate::cli::lock::launch().await?;
    let output = timeout(
        Duration::from_secs(20),
        command(&std::env::current_exe()?, id).output(),
    )
    .await
    .context("等待任务执行器启动超时")?
    .context("启动任务执行器失败")?;
    ensure!(
        output.status.success(),
        "任务执行器启动失败, {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

// Consume the snapshot before executing. A duplicate or delayed invocation
// cannot replay a script or pick up edits made after the original claim.
pub(super) async fn take(db: &mut SqliteConnection, id: i64) -> Result<(i64, Definition)> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (task_id, Json(task)): (i64, Json<Definition>) = sqlx::query_as(
        "SELECT r.task_id, w.definition FROM task_worker w JOIN task_run r ON r.id=w.run_id
         WHERE r.id=? AND r.status='running'",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .context("No pending task for this run")?;
    sqlx::query("DELETE FROM task_worker WHERE run_id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((task_id, task))
}

pub(super) async fn publish(
    db: &mut SqliteConnection,
    id: i64,
    elapsed: i64,
    outcome: &Outcome,
) -> Result<()> {
    sqlx::query(
        "UPDATE task_run SET status=?, exit_code=?, duration_ms=?, output=?
         WHERE id=? AND status='running'",
    )
    .bind(&outcome.status)
    .bind(outcome.exit_code)
    .bind(elapsed)
    .bind(&outcome.output)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub(crate) async fn run(history: &Path, id: i64) -> Result<()> {
    // Keep the original DB connection for the lifetime of this worker. The
    // panel can checkpoint and unmount its portable database independently.
    let options = SqliteConnectOptions::new()
        .filename(history)
        .create_if_missing(false);
    let mut db = SqliteConnection::connect_with(&options).await?;
    let (task_id, task) = take(&mut db, id).await?;
    let start = Instant::now();
    let result = runner::execute(task_id, &task)
        .await
        .unwrap_or_else(|error| Outcome {
            status: "failed".into(),
            exit_code: None,
            output: format!("任务启动失败, {error:#}"),
        });
    let elapsed = start.elapsed().as_millis() as i64;
    // Retain the result during storage outages. Only retry the write.
    let mut delay = 1;
    while let Err(error) = publish(&mut db, id, elapsed, &result).await {
        eprintln!("Cannot record task run {id}: {error:#}");
        sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(30);
    }
    db.close().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_uses_the_running_build_and_detaches_after_exec() {
        let cmd = command(Path::new("/test/pug"), 42);
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|s| s.to_str().unwrap())
            .collect();
        assert!(args.contains(&"--unit=pug-worker-42.service"));
        assert!(args.contains(&"--property=UMask=0077"));
        assert!(args.ends_with(&["--", "/test/pug", "task-worker", "42"]));
        assert!(!args.contains(&"--pipe") && !args.contains(&"--wait"));
    }
}
