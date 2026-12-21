use super::*;

#[tokio::test]
async fn immediate_reboot_requires_authenticated_same_origin_post_and_confirmation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let cookie = format!("pug_session={token}");
    // Exercise the complete HTTP stack with a stand-in for the host reboot.
    let app = router_with_reboot(&Config::default(), db.clone(), || async {
        panic!("rejected request reached the reboot operation")
    })?;
    let path = "/api/reboot/now";
    let confirmed = json!({"confirm":true});
    let anonymous = call(&app, path, "POST", confirmed.clone(), "").await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let invalid = Request::post(path)
        .header(header::COOKIE, &cookie)
        .body(Body::empty())?;
    assert_eq!(
        app.clone().oneshot(invalid).await?.status(),
        StatusCode::FORBIDDEN
    );
    let cross_site = Request::post(path)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-pug-request", "1")
        .header("sec-fetch-site", "cross-site")
        .body(Body::from(confirmed.to_string()))?;
    assert_eq!(
        app.clone().oneshot(cross_site).await?.status(),
        StatusCode::FORBIDDEN
    );
    let get = call(&app, path, "GET", Value::Null, &cookie).await;
    assert_eq!(get.status(), StatusCode::METHOD_NOT_ALLOWED);
    for body in [
        json!({}),
        json!({"confirm":false}),
        json!({"confirm":"true"}),
        json!({"confirm":true,"plans":[]}),
    ] {
        let response = call(&app, path, "POST", body, &cookie).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let app = router_with_reboot(&Config::default(), db.clone(), || async { Ok(()) })?;
    let response = call(&app, path, "POST", confirmed.clone(), &cookie).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let unavailable = router_with_reboot(&Config::default(), db, || async {
        anyhow::bail!("simulated failure")
    })?;
    let response = call(&unavailable, path, "POST", confirmed, &cookie).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    Ok(())
}
