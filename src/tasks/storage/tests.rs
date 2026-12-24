use crate::auth::Accounts;
use anyhow::Result;

#[tokio::test]
async fn restore_attaches_the_same_local_history_to_every_connection() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    db.initialize().await?;
    sqlx::query(
        "INSERT INTO history.task_run
         (task_id,task_key,name,user,revision,trigger,started_at,status,exit_code,output,request_id)
         VALUES(1,'local','report','pug-task','r1','manual',100,'success',0,'local output','request')",
    )
    .execute(db.pool())
    .await?;
    db.close().await;

    Accounts::restore(&file).await?;
    let db = Accounts::open(&file, true).await?;
    // Hold the entire pool so connection reuse cannot mask a missing ATTACH.
    let mut connections = Vec::new();
    for _ in 0..4 {
        let mut conn = db.pool().acquire().await?;
        let saved: (String, String) =
            sqlx::query_as("SELECT request_id,output FROM history.task_run")
                .fetch_one(&mut *conn)
                .await?;
        assert_eq!(saved, ("request".into(), "local output".into()));
        connections.push(conn);
    }
    drop(connections);
    db.close().await;
    Ok(())
}
