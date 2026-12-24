use super::*;
use crate::{auth::Accounts, tasks::Tasks};
use anyhow::bail;

const SCHEDULE: &str = r#"[
    {"time":"04:05","days":[1,7],"enabled":true},
    {"time":"00:00","days":[1,2,3,4,5,6,7],"enabled":false}
]"#;

#[tokio::test]
async fn restore_legacy_reboot_reuses_the_committed_task_after_interruption() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("reboot.json");
    let path = tmp.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    fs::write(&file, SCHEDULE)?;
    // A failed import must leave the old schedule and timer intact for retry.
    sqlx::query("CREATE TRIGGER fail_import BEFORE INSERT ON task BEGIN SELECT RAISE(ABORT, 'failure'); END")
        .execute(db.pool()).await?;
    assert!(apply(&file, db.pool(), |_| panic!()).await.is_err());
    assert_eq!(fs::read_to_string(&file)?, SCHEDULE);
    sqlx::query("DROP TRIGGER fail_import")
        .execute(db.pool())
        .await?;

    // Cleanup can fail after the portable commit but before retiring the file.
    assert!(
        apply(&file, db.pool(), |has_schedule_file| {
            assert!(has_schedule_file);
            bail!("systemctl failed")
        })
        .await
        .is_err()
    );
    assert_eq!(fs::read_to_string(&file)?, SCHEDULE);
    let tasks = Tasks::new(db.pool(), &Default::default());
    let saved = tasks.list("UTC", 0).await?.pop().unwrap();
    assert_eq!(
        serde_json::to_value(&saved.task)?,
        serde_json::json!({
            "name": "重启主机", "action": "reboot", "plans": [
                {"kind":"week", "cron":"5 4 * * 1,0", "enabled":true},
                {"kind":"daily", "cron":"0 0 * * *", "enabled":false}
            ]
        })
    );
    db.close().await;

    let db = Accounts::open(&path, true).await?;
    let tasks = Tasks::new(db.pool(), &Default::default());
    for expected in [true, false] {
        apply(&file, db.pool(), |has_schedule_file| {
            assert_eq!(has_schedule_file, expected);
            Ok(())
        })
        .await?;
        assert!(!file.exists());
        let rows = tasks.list("UTC", 0).await?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].revision, saved.revision);
        assert_eq!(rows[0].task, saved.task);
    }
    // A conflicting legacy backup must leave both versions available.
    fs::write(&file, SCHEDULE.replace("04:05", "05:00"))?;
    assert!(apply(&file, db.pool(), |_| panic!()).await.is_err());
    assert!(file.is_file());
    assert_eq!(tasks.get(saved.id).await?.task, saved.task);
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn restore_rejects_unsafe_sources_and_skips_empty_schedules() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("reboot.json");
    let db = Accounts::open(&tmp.path().join("pug.db"), true).await?;
    let other = tmp.path().join("other");
    fs::write(&other, SCHEDULE)?;
    std::os::unix::fs::symlink(&other, &file)?;
    assert!(apply(&file, db.pool(), |_| panic!()).await.is_err());
    assert_eq!(fs::read_link(&file)?, other);
    fs::remove_file(&file)?;
    for invalid in ["{", r#"[{"time":"25:00","days":[1],"enabled":false}]"#] {
        fs::write(&file, invalid)?;
        assert!(apply(&file, db.pool(), |_| panic!()).await.is_err());
        assert_eq!(fs::read_to_string(&file)?, invalid);
    }
    fs::write(&file, "[]")?;
    apply(&file, db.pool(), |_| Ok(())).await?;
    assert!(!file.exists());
    let tasks = Tasks::new(db.pool(), &Default::default());
    assert!(tasks.list("UTC", 0).await?.is_empty());
    db.close().await;
    Ok(())
}
