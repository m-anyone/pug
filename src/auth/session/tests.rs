use super::*;

#[tokio::test]
async fn sessions_are_local_and_expired_rows_are_reclaimed_on_login() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    // A pre-upgrade service kept even its live sessions in the portable file.
    let legacy = Accounts::portable(&path, true).await?;
    let (name, password) = legacy.initialize().await?.unwrap();
    let old = "a".repeat(64);
    sqlx::query("INSERT INTO main.session VALUES (?, unixepoch() + 3600)")
        .bind(digest(&old))
        .execute(legacy.pool())
        .await?;
    legacy.close().await;

    let db = Accounts::open(&path, true).await?;
    assert!(db.session(&old).await?.is_none());
    assert!(db.renew_session(&old).await?.is_none());
    let token = db.login(&name, password.clone()).await?.unwrap();
    let portable: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM main.session")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(portable, 0);
    let local = || sqlx::query_scalar::<_, Vec<u8>>("SELECT token_hash FROM sessions.session");
    assert_eq!(local().fetch_all(db.pool()).await?, [digest(&token)]);
    db.close().await;

    let db = Accounts::open(&path, true).await?;
    assert_eq!(db.session(&token).await?, Some(name.clone()));
    sqlx::query("UPDATE sessions.session SET expires = unixepoch()")
        .execute(db.pool())
        .await?;
    assert!(db.renew_session(&token).await?.is_none());
    assert!(db.session(&token).await?.is_none());
    let new = db.login(&name, password).await?.unwrap();
    assert_eq!(local().fetch_all(db.pool()).await?, [digest(&new)]);
    db.logout(&new).await?;
    assert!(local().fetch_all(db.pool()).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn reset_during_login_rejects_the_old_revision_and_keeps_new_sessions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let web = Accounts::open(&path, true).await?;
    let (name, password) = web.initialize().await?.unwrap();
    let old = web.login(&name, password.clone()).await?.unwrap();
    let revision: i64 = sqlx::query_scalar("SELECT revision FROM main.administrator")
        .fetch_one(web.pool())
        .await?;
    let cli = Accounts::open(&path, false).await?;
    cli.reset(Some("next-admin"), None).await?;
    assert!(web.renew_session(&old).await?.is_none());
    assert!(web.session(&old).await?.is_none());

    // Resume a login whose password check began before the CLI reset.
    let current = web.login("next-admin", password).await?.unwrap();
    assert!(web.issue_session(revision).await?.is_none());
    assert_eq!(web.session(&current).await?.as_deref(), Some("next-admin"));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions.session")
        .fetch_one(web.pool())
        .await?;
    assert_eq!(count, 1);
    Ok(())
}
