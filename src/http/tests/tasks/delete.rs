use super::*;

// Seed completed runs directly so this HTTP test can run on hosts without systemd.
async fn record_run(
    db: &Accounts,
    task: &Value,
    output: &str,
    request: Option<&str>,
) -> Result<String> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,output,request_id)
         SELECT id,task_key,?2,'pug-task',?3,'manual',unixepoch(),'success',?4,?5
         FROM main.task WHERE id=?1 RETURNING id",
    )
    .bind(task["id"].as_i64().unwrap())
    .bind(task["name"].as_str().unwrap())
    .bind(task["revision"].as_str().unwrap())
    .bind(output)
    .bind(request)
    .fetch_one(db.pool())
    .await?;
    Ok(format!("/api/tasks/runs/{id}"))
}

#[tokio::test]
async fn deleting_a_task_removes_only_its_runs_across_all_revisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let app = router(&Config::default(), db.clone())?;
    let credentials = json!({"username":username,"password":password});
    let login = call(&app, "/api/login", "POST", credentials, "").await;
    assert_eq!(login.status(), StatusCode::OK);
    let header = login.headers()[header::SET_COOKIE].to_str()?;
    let cookie = header.split(';').next().unwrap();
    let get =
        async |path: &str| response_json(call(&app, path, "GET", Value::Null, cookie).await).await;

    // Tasks can share names and scripts. Only their IDs distinguish their histories.
    let mut body = json!({"timezone":system::local_timezone(),
        "task":{"name":"日志检查","code":"echo ok","interpreter":"sh","timeout":1,"user":"pug-task","plans":[]}});
    let root = "/api/tasks";
    let first = response_json(call(&app, root, "POST", body.clone(), cookie).await).await?;
    let other = response_json(call(&app, root, "POST", body.clone(), cookie).await).await?;
    let old_run = record_run(&db, &first, "old", None).await?;
    let other_run = record_run(&db, &other, "keep", None).await?;
    let task = format!("{root}/{}", first["id"]);
    body["revision"] = first["revision"].clone();
    body["task"]["code"] = json!("echo updated");
    let current = response_json(call(&app, &task, "PUT", body, cookie).await).await?;
    let new_run = record_run(&db, &current, "new", None).await?;
    let overview = "/api/tasks/runs";
    let history = format!("{overview}?taskId={}", first["id"]);
    let other_history = format!("{overview}?taskId={}", other["id"]);
    let other_task = format!("{root}/{}", other["id"]);
    let retained = get(&other_history).await?;
    let unchanged = get(&other_task).await?;
    assert_eq!(retained.as_array().unwrap().len(), 1);

    let delete = format!("{task}/delete");
    let stale = json!({"revision":first["revision"]});
    let response = call(&app, &delete, "POST", stale, cookie).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(get(&task).await?["revision"], current["revision"]);
    assert_eq!(get(&history).await?.as_array().unwrap().len(), 2);
    assert_eq!(get(overview).await?.as_array().unwrap().len(), 3);
    assert_eq!(get(&old_run).await?["output"], "old");
    assert_eq!(get(&new_run).await?["output"], "new");

    let latest = json!({"revision":current["revision"]});
    let response = call(&app, &delete, "POST", latest, cookie).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    for path in [&task, &old_run, &new_run] {
        let response = call(&app, path, "GET", Value::Null, cookie).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    assert_eq!(get(&history).await?, json!([]));
    assert_eq!(get(overview).await?, retained);
    assert_eq!(get(&other_history).await?, retained);
    assert_eq!(get(&other_task).await?, unchanged);
    assert_eq!(get(&other_run).await?["output"], "keep");
    Ok(())
}
