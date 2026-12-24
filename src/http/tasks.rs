use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, App, Session};
use crate::{
    system,
    tasks::{Definition, Error, Manual, Run, Task, schedule::Plan},
};

pub(super) fn routes() -> Router<App> {
    // Scope the larger body allowance to scripts. JSON escapes can expand
    // each input byte, so enforce actual script and plan lengths separately.
    Router::new()
        .route("/tasks", get(list).post(create))
        .route("/tasks/{id}", get(one).put(update))
        .route("/tasks/preview", post(preview))
        .layer(DefaultBodyLimit::max(512 * 1024))
        .merge(
            Router::new()
                .route("/tasks/{id}/run", get(run_result).post(run))
                .route("/tasks/{id}/reboot", post(reboot))
                .route("/tasks/{id}/delete", post(delete))
                .route("/tasks/runs", get(history))
                .route("/tasks/runs/{id}", get(output))
                .layer(DefaultBodyLimit::max(8192)),
        )
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        match error {
            Error::Expired => super::session::UNAUTHORIZED,
            Error::Missing => Self(StatusCode::NOT_FOUND, "任务或运行记录已删除"),
            Error::Invalid(reason) => Self(StatusCode::UNPROCESSABLE_ENTITY, reason),
            Error::Conflict => Self(StatusCode::CONFLICT, "任务或主机时区已更改, 请核对最新值"),
            Error::Busy => Self(StatusCode::CONFLICT, "任务正在运行, 请在结束后重试"),
            other => Self::from(anyhow::Error::from(other)),
        }
    }
}

async fn list(_: Session, State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let timezone = system::local_timezone();
    let time = system::unix_time() as i64;
    let tasks = app.tasks.list(&timezone, time).await?;
    Ok(Json(
        json!({"time":time,"timezone":timezone,"tasks":tasks,"users":app.tasks.users()}),
    ))
}

async fn one(
    _: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
) -> Result<Json<Task>, ApiError> {
    Ok(Json(app.tasks.get(id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    #[serde(default)]
    plans: Vec<Plan>,
}

async fn preview(_: Session, Json(input): Json<Preview>) -> Result<Json<Value>, ApiError> {
    let timezone = system::local_timezone();
    let time = system::unix_time() as i64;
    let next = crate::tasks::preview(&input.plans, &timezone, time)?;
    Ok(Json(json!({"time":time,"timezone":timezone,"next":next})))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Save {
    task: Definition,
    timezone: String,
    request_id: Option<String>,
    revision: Option<String>,
}

fn revision(value: Option<String>) -> Result<String, ApiError> {
    value.filter(|s| !s.is_empty()).ok_or(ApiError(
        StatusCode::PRECONDITION_REQUIRED,
        "请先读取当前任务",
    ))
}

async fn create(
    session: Session,
    State(app): State<App>,
    Json(body): Json<Save>,
) -> Result<Json<Task>, ApiError> {
    if body.revision.is_some() {
        return Err(Error::Conflict.into());
    }
    Ok(Json(
        app.tasks
            .save(
                &session.token,
                None,
                body.task,
                &body.timezone,
                body.request_id.as_deref(),
            )
            .await?,
    ))
}

async fn update(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Save>,
) -> Result<Json<Task>, ApiError> {
    let base = revision(body.revision)?;
    Ok(Json(
        app.tasks
            .save(
                &session.token,
                Some((id, &base)),
                body.task,
                &body.timezone,
                None,
            )
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Action {
    revision: Option<String>,
    request_id: Option<String>,
}

async fn delete(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Action>,
) -> Result<StatusCode, ApiError> {
    app.tasks
        .delete(&session.token, id, &revision(body.revision)?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn run(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Action>,
) -> Result<Json<Run>, ApiError> {
    Ok(Json(
        app.tasks
            .manual(
                session.token,
                id,
                revision(body.revision)?,
                Manual::Script(body.request_id),
            )
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reboot {
    revision: Option<String>,
    request_id: String,
    confirm: bool,
}

async fn reboot(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Reboot>,
) -> Result<Json<Run>, ApiError> {
    super::reboot::confirm(body.confirm)?;
    Ok(Json(
        app.tasks
            .manual(
                session.token,
                id,
                revision(body.revision)?,
                Manual::Reboot(body.request_id),
            )
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunQuery {
    request_id: String,
}

async fn run_result(
    _: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(query): Query<RunQuery>,
) -> Result<Json<Run>, ApiError> {
    app.tasks
        .manual_result(id, &query.request_id)
        .await?
        .map(Json)
        .ok_or(ApiError(StatusCode::NOT_FOUND, "未找到本次运行记录"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct History {
    task_id: Option<i64>,
}

async fn history(
    _: Session,
    State(app): State<App>,
    Query(query): Query<History>,
) -> Result<Json<Vec<Run>>, ApiError> {
    Ok(Json(app.tasks.history(query.task_id).await?))
}

async fn output(
    _: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
) -> Result<Json<Run>, ApiError> {
    Ok(Json(app.tasks.run(id).await?))
}
