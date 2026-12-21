use super::*;

// Populate complete minutes in one statement so the next real claim can cross the limit.
async fn seed_runs(tasks: &Tasks, id: i64, count: i64, status: &str) -> anyhow::Result<i64> {
    let rows = sqlx::query(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?)
         INSERT INTO task_run(task_id,name,user,revision,trigger,started_at,status)
         SELECT ?,'history','pug-task','old','scheduled',n*60,? FROM seq",
    )
    .bind(count)
    .bind(id)
    .bind(status)
    .execute(&tasks.db)
    .await?;
    Ok(rows.last_insert_rowid())
}

async fn check_history(tasks: &Tasks, id: i64, expected: Vec<i64>) -> anyhow::Result<()> {
    // Verify physical retention independently of the history endpoint's LIMIT.
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM task_run WHERE task_id=?")
        .bind(id)
        .fetch_one(&tasks.db)
        .await?;
    assert_eq!(count, 100);
    let history = tasks.history(Some(id)).await?;
    assert_eq!(history.iter().map(|r| r.id).collect::<Vec<_>>(), expected);
    Ok(())
}

#[tokio::test]
async fn claims_keep_100_runs_per_task_including_active_workers() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let other = tasks.save(&token, None, example(), &zone, None).await?;
    let (active, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    let skipped = seed_runs(&tasks, task.id, 99, "skipped").await?;
    seed_runs(&tasks, other.id, 100, "success").await?;
    let (run, _) = tasks
        .claim(other.id, &other.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    check_history(&tasks, task.id, (active.id..=skipped).rev().collect()).await?;
    let expected = (run.id - 99..=run.id).rev().collect::<Vec<_>>();
    check_history(&tasks, other.id, expected.clone()).await?;

    // The hundredth overlap evicts the oldest skip while the worker keeps its slot.
    sqlx::query("UPDATE task SET saved_minute=0 WHERE id=?")
        .bind(task.id)
        .execute(db.pool())
        .await?;
    let overlap = loop {
        let now = system::unix_time() as i64;
        if let Some((run, _)) = tasks
            .claim(task.id, &task.revision, Trigger::Scheduled(now))
            .await?
        {
            break run;
        }
        // A tick that crosses a minute boundary must use the new minute.
        assert_ne!(now / 60, system::unix_time() as i64 / 60);
    };
    assert_eq!(overlap.status, "skipped");
    assert_eq!(tasks.run(active.id).await?.status, "running");
    let mut kept = vec![overlap.id];
    kept.extend((active.id + 2..=skipped).rev());
    kept.push(active.id);
    check_history(&tasks, task.id, kept).await?;
    check_history(&tasks, other.id, expected).await?;
    let history = tasks.history(None).await?;
    assert_eq!(history.len(), 30);
    assert_eq!((history[0].id, history[1].id), (overlap.id, run.id));
    Ok(())
}

#[tokio::test]
async fn failed_task_deletion_rolls_back_history_cleanup() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let run = seed_runs(&tasks, task.id, 1, "success").await?;
    // Fail the second delete after the transaction has removed the run.
    sqlx::query(
        "CREATE TRIGGER block_delete BEFORE DELETE ON task
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
    )
    .execute(db.pool())
    .await?;
    assert!(matches!(
        tasks.delete(&token, task.id, &task.revision).await,
        Err(Error::Database(_))
    ));
    assert_eq!(tasks.get(task.id).await?.last.unwrap().id, run);
    assert_eq!(tasks.run(run).await?.status, "success");
    Ok(())
}

#[tokio::test]
async fn restore_trims_live_history_and_keeps_deleted_runs_absent() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.db");
    let target = dir.path().join("restored.db");
    let db = Accounts::open(&source, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let other = tasks.save(&token, None, example(), &zone, None).await?;
    let deleted = tasks.save(&token, None, example(), &zone, None).await?;
    let latest = seed_runs(&tasks, task.id, 101, "success").await?;
    let second = seed_runs(&tasks, other.id, 350, "success").await?;
    let removed = seed_runs(&tasks, deleted.id, 100, "failed").await?;
    tasks.delete(&token, deleted.id, &deleted.revision).await?;
    assert!(tasks.history(Some(deleted.id)).await?.is_empty());
    sqlx::query("VACUUM INTO ?")
        .bind(target.to_str().unwrap())
        .execute(db.pool())
        .await?;
    db.close().await;

    for _ in 0..2 {
        let db = Accounts::open(&target, false).await?;
        let restored = Tasks::new(db.pool(), &config);
        restored.recover().await?;
        for (id, last) in [(task.id, latest), (other.id, second)] {
            check_history(&restored, id, (last - 99..=last).rev().collect()).await?;
        }
        assert!(restored.history(Some(deleted.id)).await?.is_empty());
        assert!(matches!(restored.run(removed).await, Err(Error::Missing)));
        assert!(matches!(
            restored.get(deleted.id).await,
            Err(Error::Missing)
        ));
        db.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restore_preserves_transcripts_and_recovers_unfinished_runs_once() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.db");
    let target = dir.path().join("restored.db");
    let db = Accounts::open(&source, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let claim = || tasks.claim(task.id, &task.revision, Trigger::Manual(&token, None));
    let (run, _) = claim().await?.unwrap();
    let outcome = runner::Outcome {
        status: "success".into(),
        exit_code: Some(0),
        output: "检查完成\n".into(),
    };
    tasks.finish(run.id, 123, &outcome).await?;

    let other = tasks.save(&token, None, example(), &zone, None).await?;
    let (active, _) = tasks
        .claim(other.id, &other.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    // Capture a consistent backup including any rows still in SQLite's WAL.
    sqlx::query("VACUUM INTO ?")
        .bind(target.to_str().unwrap())
        .execute(db.pool())
        .await?;
    db.close().await;

    let db = Accounts::open(&target, false).await?;
    let restored = Tasks::new(db.pool(), &config);
    restored.recover().await?;
    restored.recover().await?;
    assert_eq!(restored.get(task.id).await?.task, example());
    let saved = restored.run(run.id).await?;
    assert_eq!(saved.output, Some(outcome.output));
    assert_eq!(saved.duration_ms, Some(123));
    assert_eq!(saved.exit_code, Some(0));
    assert_eq!(restored.run(active.id).await?.status, "interrupted");
    assert_eq!(restored.history(None).await?.len(), 2);
    assert_eq!(restored.get(other.id).await?.task, example());
    db.close().await;
    Ok(())
}
