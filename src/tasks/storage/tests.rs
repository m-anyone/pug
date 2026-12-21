use crate::auth::Accounts;
use anyhow::Result;
use std::{fs, path::Path};

const MARKER: &str = "transcript-only-on-source-host";
const SEED: &str = "INSERT INTO main.task_run
    (task_id,name,user,revision,trigger,started_at,status,exit_code,output,request_id)
    VALUES(1,'report','pug-task','r1','manual',100,'success',0,?,'request')";

async fn legacy(file: &Path) -> Result<()> {
    let db = Accounts::portable(file, true).await?;
    db.initialize().await?;
    sqlx::query("INSERT INTO task (definition) VALUES ('{}')")
        .execute(db.pool())
        .await?;
    sqlx::query(SEED)
        .bind(MARKER.repeat(1024))
        .execute(db.pool())
        .await?;
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(db.pool())
        .await?;
    db.close().await;
    Ok(())
}

fn contains_output(path: &Path) -> Result<bool> {
    Ok(fs::read(path)?
        .windows(MARKER.len())
        .any(|bytes| bytes == MARKER.as_bytes()))
}

#[tokio::test]
async fn restore_migrates_old_history_only_on_the_source_host() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let source = tmp.path().join("source.db");
    let backup = tmp.path().join("backup.db");
    let local = tmp.path().join("host-runs.db");
    legacy(&source).await?;
    let before = fs::copy(&source, &backup)?;
    assert!(contains_output(&source)?);

    // Old single-file backup, restored to a clean host. Discard the source's
    // output and all its free pages before the service opens the local file.
    Accounts::restore(&backup, true).await?;
    let target = Accounts::open(&backup, true).await?;
    let count = || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM history.task_run");
    assert_eq!(count().fetch_one(target.pool()).await?, 0);
    target.close().await;
    assert!(!contains_output(&backup)?);

    Accounts::restore(&source, false).await?;
    for _ in 0..2 {
        let server = Accounts::with_local(&source, &local, &tmp.path().join("sessions.db")).await?;
        // Hold all four connections at once so a missing per-connection
        // ATTACH cannot be masked by the pool reusing the first connection.
        let mut connections = Vec::new();
        for _ in 0..4 {
            let mut conn = server.pool().acquire().await?;
            let saved: (i64, String, String) =
                sqlx::query_as("SELECT id,request_id,output FROM history.task_run")
                    .fetch_one(&mut *conn)
                    .await?;
            assert_eq!(saved, (1, "request".into(), MARKER.repeat(1024)));
            assert_eq!(count().fetch_one(&mut *conn).await?, 1);
            connections.push(conn);
        }
        drop(connections);
        // Host-local writes can still be in their own WAL. Flush that file
        // before inspecting raw bytes, independently of pool shutdown timing.
        let busy: i64 = sqlx::query_scalar("PRAGMA history.wal_checkpoint(TRUNCATE)")
            .fetch_one(server.pool())
            .await?;
        assert_eq!(busy, 0);
        server.close().await;
    }
    let after = source.metadata()?.len();
    println!("Portable SQLite file: {before} -> {after} bytes");
    assert!(after < before);
    assert!(contains_output(&local)?);
    for entry in fs::read_dir(tmp.path())? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with("source.db") {
            assert!(!contains_output(&entry.path())?);
        }
    }
    Ok(())
}

#[tokio::test]
async fn restore_reclaims_space_after_an_interrupted_compaction() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("pug.db");
    legacy(&file).await?;
    let db = Accounts::portable(&file, false).await?;
    sqlx::query("DELETE FROM main.task_run")
        .execute(db.pool())
        .await?;
    db.close().await;
    let before = file.metadata()?.len();
    let server = Accounts::open(&file, true).await?;
    server.close().await;
    assert!(file.metadata()?.len() < before);
    assert!(!contains_output(&file)?);
    Ok(())
}

#[tokio::test]
async fn restore_retries_interrupted_history_copy_without_overwriting_conflicts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let source = tmp.path().join("pug.db");
    let local = tmp.path().join("task-runs.db");
    legacy(&source).await?;
    let main = Accounts::portable(&source, false).await?;
    sqlx::query(
        "CREATE TRIGGER stop_cleanup BEFORE DELETE ON task_run
        BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
    )
    .execute(main.pool())
    .await?;
    assert!(
        Accounts::with_local(&source, &local, &tmp.path().join("sessions.db"))
            .await
            .is_err()
    );
    assert!(contains_output(&source)?);
    sqlx::query("DROP TRIGGER stop_cleanup")
        .execute(main.pool())
        .await?;
    sqlx::query("UPDATE main.task_run SET output='changed'")
        .execute(main.pool())
        .await?;
    assert!(
        Accounts::with_local(&source, &local, &tmp.path().join("sessions.db"))
            .await
            .is_err()
    );
    sqlx::query("UPDATE main.task_run SET output=?")
        .bind(MARKER.repeat(1024))
        .execute(main.pool())
        .await?;
    main.close().await;

    let server = Accounts::with_local(&source, &local, &tmp.path().join("sessions.db")).await?;
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM main.task_run), (SELECT COUNT(*) FROM history.task_run)",
    )
    .fetch_one(server.pool())
    .await?;
    assert_eq!(counts, (0, 1));
    server.close().await;
    Ok(())
}
