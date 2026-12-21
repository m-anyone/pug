use super::Accounts;
use anyhow::{Context, Result, ensure};
use std::path::Path;

impl Accounts {
    pub(crate) async fn restore(file: &Path, new_host: bool) -> Result<()> {
        // A restored database must already contain an administrator. Validate it
        // before running migrations, and require a version this release supports.
        let db = Self::portable(file, false).await?;
        let result = db.restore_existing(new_host).await;
        db.close().await;
        result.with_context(|| format!("Cannot restore {}", file.display()))
    }

    async fn restore_existing(&self, new_host: bool) -> Result<()> {
        let check: String = sqlx::query_scalar("PRAGMA quick_check")
            .fetch_one(&self.0)
            .await?;
        ensure!(check == "ok", "Database check failed: {check}");
        self.username().await.context("Missing administrator")?;
        sqlx::migrate!("./migrations").run(&self.0).await?;
        // Invalidate old sessions and discard host-local state before the
        // scheduler can see a source machine's running or completed jobs.
        let mut tx = self.0.begin().await?;
        sqlx::query("DELETE FROM main.session")
            .execute(&mut *tx)
            .await?;
        if new_host {
            sqlx::query("DELETE FROM main.task_run")
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        // The first service start compacts the main file once both legacy
        // tables have been handled, before it creates the session schema.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn restore_rejects_missing_accounts_and_future_schema() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pug.db");
        assert!(Accounts::restore(&file, true).await.is_err());
        assert!(!file.exists());
        let db = Accounts::open(&file, true).await?;
        assert!(Accounts::restore(&file, true).await.is_err());
        db.initialize().await?;
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                     VALUES (1000, 'future', 1, X'00', 0)",
        )
        .execute(&db.0)
        .await?;
        db.close().await;
        assert!(Accounts::restore(&file, true).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn restore_keeps_local_history_on_upgrade_and_rolls_back_failed_cleanup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pug.db");
        let db = Accounts::open(&file, true).await?;
        let (user, password) = db.initialize().await?.unwrap();
        sqlx::query(
            "INSERT INTO main.task_run(task_id,name,user,revision,trigger,started_at,status,output)
             VALUES(1,'test','pug-task','v1','manual',60,'success','local log')",
        )
        .execute(db.pool())
        .await?;
        Accounts::restore(&file, false).await?;
        let output = || sqlx::query_scalar::<_, String>("SELECT output FROM main.task_run");
        assert_eq!(output().fetch_one(db.pool()).await?, "local log");

        let token = db.login(&user, password).await?.unwrap();
        sqlx::query("INSERT INTO main.session VALUES (X'AB', 123)")
            .execute(db.pool())
            .await?;
        sqlx::query(
            "CREATE TRIGGER block_cleanup BEFORE DELETE ON task_run
             BEGIN SELECT RAISE(ABORT, 'cleanup failed'); END",
        )
        .execute(db.pool())
        .await?;
        assert!(Accounts::restore(&file, true).await.is_err());
        let expires: i64 = sqlx::query_scalar("SELECT expires FROM main.session")
            .fetch_one(db.pool())
            .await?;
        assert_eq!(expires, 123);
        assert_eq!(db.session(&token).await?, Some(user));
        assert_eq!(output().fetch_one(db.pool()).await?, "local log");
        db.close().await;
        Ok(())
    }
}
