use super::super::{fresh, legacy, paths};
use crate::{
    auth::Accounts,
    config::Config,
    reboot, system,
    tasks::{Definition, Error, Tasks, schedule::Plan},
};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;

fn task(code: &str, enabled: bool) -> Definition {
    Definition {
        name: "backup".into(),
        code: code.into(),
        interpreter: "sh".into(),
        user: "pug-task".into(),
        timeout: 5,
        plans: vec![Plan {
            kind: "daily".into(),
            cron: "15 3 * * *".into(),
            enabled,
        }],
    }
}

#[tokio::test]
async fn restore_portable_data_after_account_and_task_changes() -> Result<()> {
    let source = tempfile::tempdir()?;
    let root = source.path();
    paths::private_dir(&root.join("data"))?;
    let config = root.join("config.toml");
    paths::create(
        &config,
        b"[http]\nport = 18500\nbase_path = \"/ops/\"\n[tasks]\nusers = [\"root\"]\n",
        0o600,
    )?;
    let reboot = [reboot::Plan {
        days: vec![7],
        time: "04:30".into(),
        enabled: true,
    }];
    paths::create(
        &root.join("data/reboot.json"),
        &serde_json::to_vec(&reboot)?,
        0o600,
    )?;
    let local = tempfile::tempdir()?;
    let db = Accounts::with_local(
        &root.join("data/pug.db"),
        &local.path().join("task-runs.db"),
        &local.path().join("sessions.db"),
    )
    .await?;
    let (_, password) = db.initialize().await?.unwrap();
    db.reset(Some("operator"), None).await?;
    let token = db.login("operator", password.clone()).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &Config::load(&config)?.tasks);
    let zone = system::local_timezone();
    let first = tasks
        .save(&token, None, task("echo before", false), &zone, None)
        .await?;
    let edit = Some((first.id, first.revision.as_str()));
    let mut updated = task("echo after", true);
    updated.user = "root".into();
    let saved = tasks.save(&token, edit, updated, &zone, None).await?;
    let disabled = tasks
        .save(&token, None, task("echo paused", false), &zone, None)
        .await?;
    let removed = tasks
        .save(&token, None, task("echo obsolete", false), &zone, None)
        .await?;
    tasks.delete(&token, removed.id, &removed.revision).await?;

    // Every table in the portable file must have an explicit restore policy.
    // The original session and run tables exist only for rollback compatibility.
    let tables: Vec<String> =
        sqlx::query_scalar("SELECT name FROM main.sqlite_schema WHERE type='table' ORDER BY name")
            .fetch_all(db.pool())
            .await?;
    assert_eq!(
        tables,
        [
            "_sqlx_migrations",
            "administrator",
            "session",
            "sqlite_sequence",
            "task",
            "task_run"
        ]
    );
    let local_rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM main.session) + (SELECT count(*) FROM main.task_run)",
    )
    .fetch_one(db.pool())
    .await?;
    assert_eq!(local_rows, 0);
    db.close().await;
    Accounts::prepare_backup(&root.join("data/pug.db")).await?;
    // Audit exactly what a whole-directory backup carries, including hidden
    // files. Adding another portable data source requires updating this test.
    let files = |path: &std::path::Path| -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(path)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(names)
    };
    assert_eq!(files(root)?, ["config.toml", "data"]);
    assert_eq!(files(&root.join("data"))?, ["pug.db", "reboot.json"]);
    let digest = Sha256::digest(token.as_bytes());
    let bytes = fs::read(root.join("data/pug.db"))?;
    assert!(!bytes.windows(digest.len()).any(|b| b == &digest[..]));
    let target = tempfile::tempdir()?;
    let dest = target.path();
    assert!(fresh(dest)?);
    // Copy the entire tree without a filter or special handling for SQLite.
    let copy = std::process::Command::new("cp")
        .arg("-a")
        .arg(root.join("."))
        .arg(dest)
        .status()?;
    assert!(copy.success());
    source.close()?;

    assert!(!fresh(dest)?);
    assert!(!legacy(dest)?);
    let config = Config::load(&dest.join("config.toml"))?;
    assert_eq!(config.http.port, 18500);
    assert_eq!(config.http.base_path.as_str(), "/ops/");
    assert_eq!(config.tasks.users, ["root"]);
    let plans: Vec<reboot::Plan> =
        serde_json::from_slice(&fs::read(dest.join("data/reboot.json"))?)?;
    assert_eq!(plans, reboot);

    let file = dest.join("data/pug.db");
    Accounts::restore(&file, true).await?;
    let other_host = tempfile::tempdir()?;
    let restored = Accounts::with_local(
        &file,
        &other_host.path().join("task-runs.db"),
        &other_host.path().join("sessions.db"),
    )
    .await?;
    assert_eq!(restored.session(&token).await?, None);
    assert_eq!(restored.username().await?, "operator");
    assert!(restored.login("operator", password).await?.is_some());
    let tasks = Tasks::new(restored.pool(), &config.tasks);
    assert_eq!(tasks.users(), ["root", "pug-task"]);
    let current = tasks.get(first.id).await?;
    let mut expected = task("echo after", true);
    expected.user = "root".into();
    assert_eq!(current.task, expected);
    assert_eq!(current.revision, saved.revision);
    assert!(!current.next.is_empty());
    assert_eq!(
        tasks.get(disabled.id).await?.task,
        task("echo paused", false)
    );
    assert!(tasks.history(None).await?.is_empty());
    assert!(matches!(tasks.get(removed.id).await, Err(Error::Missing)));
    restored.close().await;
    Ok(())
}
