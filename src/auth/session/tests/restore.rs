use super::*;
use crate::auth::ChangeResult;
use sqlx::{Connection, sqlite::SqliteConnectOptions};
use std::fs;

async fn assert_removed_at_startup(db: &Accounts, token: &str) -> Result<()> {
    // Check storage before the first request or login can trigger any cleanup.
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions.session")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(count, 0);
    assert!(db.session(token).await?.is_none());
    assert!(db.renew_session(token).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn restore_checks_username_and_salted_password_hash_at_equal_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = dir.path().join("base.db");
    let original = dir.path().join("original.db");
    let backup = dir.path().join("backup.db");
    let history = dir.path().join("task-runs.db");
    let sessions = dir.path().join("sessions.db");
    let db = Accounts::portable(&base, true).await?;
    let (_, password) = db.initialize().await?.unwrap();
    db.close().await;
    Accounts::prepare_backup(&base).await?;

    // Each branch edits the same starting account once, so every revision is 1.
    fs::copy(&base, &original)?;
    // The CLI prepares a private empty session file before the first start.
    fs::File::create_new(original.with_extension("sessions.db"))?;
    let db = Accounts::open(&original, false).await?;
    db.reset(Some("operator"), None).await?;
    db.close().await;
    Accounts::prepare_backup(&original).await?;
    fs::copy(&original, &backup)?;

    for (name, reset_password) in [("other", None), ("operator", Some(password.clone()))] {
        let db = Accounts::with_local(&original, &history, &sessions).await?;
        let token = db.login("operator", password.clone()).await?.unwrap();
        db.close().await;

        // A byte-for-byte clone on the same host retains the current session.
        let db = Accounts::with_local(&backup, &history, &sessions).await?;
        assert_eq!(db.renew_session(&token).await?.as_deref(), Some("operator"));
        db.close().await;

        // Change only the username, or set the same password with a new salt.
        let other = dir.path().join(format!("{name}.db"));
        fs::copy(&base, &other)?;
        let db = Accounts::open(&other, true).await?;
        db.reset(Some(name), reset_password).await?;
        db.close().await;
        let db = Accounts::with_local(&other, &history, &sessions).await?;
        assert_removed_at_startup(&db, &token).await?;
        db.close().await;

        let db = Accounts::with_local(&original, &history, &sessions).await?;
        assert!(db.session(&token).await?.is_none());
        db.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restoring_the_previous_account_keeps_web_and_cli_revocations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let backup = dir.path().join("backup.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    db.close().await;
    Accounts::prepare_backup(&path).await?;
    fs::copy(&path, &backup)?;

    for via_cli in [false, true] {
        let web = Accounts::open(&path, true).await?;
        let token = web.login(&name, password.clone()).await?.unwrap();
        if via_cli {
            let cli = Accounts::open(&path, false).await?;
            cli.reset(Some("cli-admin"), None).await?;
            cli.close().await;
        } else {
            let result = web
                .change(
                    &token,
                    password.clone(),
                    None,
                    Some("changed-secret".into()),
                )
                .await?;
            assert!(matches!(result, ChangeResult::Saved));
        }
        web.close().await;

        // Restore the exact revision and credentials before any login or startup cleanup.
        Accounts::prepare_backup(&path).await?;
        fs::copy(&backup, &path)?;
        let restored = Accounts::open(&path, true).await?;
        assert_eq!(restored.username().await?, name);
        assert_removed_at_startup(&restored, &token).await?;
        restored.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restore_upgrades_local_sessions_without_fingerprints_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let db = Accounts::portable(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    db.close().await;

    // Recreate the previous host schema with a live token at the right revision.
    let options = SqliteConnectOptions::new()
        .filename(path.with_extension("sessions.db"))
        .create_if_missing(true);
    let mut legacy = SqliteConnection::connect_with(&options).await?;
    sqlx::raw_sql(
        "CREATE TABLE session (
             token_hash BLOB PRIMARY KEY NOT NULL,
             expires INTEGER NOT NULL,
             admin_revision INTEGER NOT NULL
         );
         CREATE INDEX session_expires ON session(expires);",
    )
    .execute(&mut legacy)
    .await?;
    let old = "b".repeat(64);
    sqlx::query("INSERT INTO session VALUES (?, unixepoch() + 3600, 0)")
        .bind(digest(&old))
        .execute(&mut legacy)
        .await?;
    legacy.close().await?;

    let db = Accounts::open(&path, true).await?;
    assert_removed_at_startup(&db, &old).await?;
    let current = db.login(&name, password).await?.unwrap();
    // A rolled-back binary can issue another session using its old column list.
    sqlx::query(
        "INSERT INTO sessions.session (token_hash, expires, admin_revision)
         VALUES (?, unixepoch() + 3600, 0)",
    )
    .bind(digest(&old))
    .execute(db.pool())
    .await?;
    db.close().await;
    let db = Accounts::open(&path, true).await?;
    assert_eq!(
        sqlx::query_scalar::<_, Vec<u8>>("SELECT token_hash FROM sessions.session")
            .fetch_all(db.pool())
            .await?,
        [digest(&current)]
    );
    assert_eq!(db.session(&current).await?, Some(name));
    Ok(())
}
