use super::super::{runner::Outcome, units::ActiveUnits, worker as local_worker};
use super::*;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::path::Path;

async fn admit(path: &Path) -> anyhow::Result<(Tasks, String, Task, Run)> {
    let db = Accounts::open(path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let task = tasks
        .save(&token, None, example(), &system::local_timezone(), None)
        .await?;
    let (run, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    Ok((tasks, token, task, run))
}

fn launch_failure() -> Outcome {
    Outcome {
        status: "failed".into(),
        exit_code: None,
        output: "launch failed".into(),
    }
}

#[tokio::test]
async fn one_worker_takes_the_snapshot_and_publishes_during_recovery() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let (tasks, token, task, run) = admit(&path).await?;
    let mut edited = example();
    edited.code = "echo changed".into();
    tasks
        .save(
            &token,
            Some((task.id, &task.revision)),
            edited,
            &task.timezone,
            None,
        )
        .await?;

    // Workers open only the host history file, even after a panel edit.
    let options = SqliteConnectOptions::new().filename(path.with_extension("task-runs.db"));
    let mut first = SqliteConnection::connect_with(&options).await?;
    let mut second = SqliteConnection::connect_with(&options).await?;
    let claims = tokio::join!(
        local_worker::take(&mut first, run.id),
        local_worker::take(&mut second, run.id),
    );
    let (mut worker, job) = match claims {
        (Ok(job), Err(_)) => (first, job),
        (Err(_), Ok(job)) => (second, job),
        _ => panic!("expected a single worker to take the snapshot"),
    };
    assert_eq!(job, (task.id, example()));
    assert!(local_worker::take(&mut worker, run.id).await.is_err());
    tasks.finish(run.id, 0, &launch_failure()).await?;
    assert_eq!(tasks.run(run.id).await?.status, "running");

    // The worker finishes after recovery selects candidates but before systemd replies.
    let outcome = Outcome {
        status: "success".into(),
        output: "example\n".into(),
        exit_code: Some(0),
    };
    tasks
        .reconcile(|| async {
            local_worker::publish(&mut worker, run.id, 123, &outcome).await?;
            Ok(ActiveUnits::default())
        })
        .await?;
    let saved = tasks.run(run.id).await?;
    assert_eq!(saved.status, "success");
    assert_eq!(saved.output, Some(outcome.output));
    assert_eq!((saved.exit_code, saved.duration_ms), (Some(0), Some(123)));
    Ok(())
}

#[tokio::test]
async fn recovery_discards_the_script_only_after_both_units_disappear() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (tasks, token, task, first) = admit(&dir.path().join("pug.db")).await?;
    let pending = || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM history.task_worker");
    tasks.finish(first.id, 0, &launch_failure()).await?;
    assert_eq!(tasks.run(first.id).await?.status, "failed");
    assert_eq!(pending().fetch_one(&tasks.db).await?, 0);
    let (run, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    for unit in [
        format!("pug-worker-{}", run.id),
        format!("pug-task-{}", task.id),
    ] {
        tasks
            .reconcile(|| async {
                ActiveUnits::parse(&format!("{unit}.service loaded active running"))
            })
            .await?;
        assert_eq!(tasks.run(run.id).await?.status, "running");
    }
    let result = tasks
        .reconcile(|| async { anyhow::bail!("probe failed") })
        .await;
    assert!(result.is_err());
    assert_eq!(tasks.run(run.id).await?.status, "running");
    assert_eq!(pending().fetch_one(&tasks.db).await?, 1);
    tasks
        .reconcile(|| async { Ok(ActiveUnits::default()) })
        .await?;
    assert_eq!(tasks.run(run.id).await?.status, "interrupted");
    assert_eq!(pending().fetch_one(&tasks.db).await?, 0);
    Ok(())
}
