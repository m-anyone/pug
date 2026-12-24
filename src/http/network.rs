use super::{ApiError, App, Session};
use crate::network::{AccessPoint, Action, Device, History, Overview};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use serde::Deserialize;

fn invalid(message: &'static str) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub async fn overview(_: Session, State(app): State<App>) -> Result<Json<Overview>, ApiError> {
    Ok(Json(app.network.overview().await?))
}

pub async fn devices(_: Session, State(app): State<App>) -> Result<Json<Vec<Device>>, ApiError> {
    Ok(Json(app.network.devices().await?))
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    name: Option<String>,
    page: Option<u32>,
}

pub async fn history(
    _: Session,
    State(app): State<App>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<History>, ApiError> {
    Ok(Json(
        app.network
            .history(query.name.as_deref(), query.page.unwrap_or(1))
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct Scan {
    name: String,
}

pub async fn scan(
    _: Session,
    State(app): State<App>,
    Json(input): Json<Scan>,
) -> Result<Json<Vec<AccessPoint>>, ApiError> {
    Ok(Json(app.network.scan(&input.name).await.map_err(invalid)?))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Policy {
    Reconnect {
        enabled: bool,
        minutes: u8,
    },
    #[cfg(debug_assertions)]
    DropLink,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Command {
    Control(Action),
    Policy(Policy),
}

#[derive(Deserialize)]
pub struct Request {
    name: String,
    #[serde(flatten)]
    command: Command,
}

pub async fn change(
    _: Session,
    State(app): State<App>,
    Json(input): Json<Request>,
) -> Result<StatusCode, ApiError> {
    // Network changes can sever this very request. Keep the transition and its
    // history update running to completion even if the client disconnects.
    tokio::spawn(async move {
        match input.command {
            #[cfg(debug_assertions)]
            Command::Policy(Policy::DropLink) => app.network.drop_link(&input.name).await,
            Command::Control(action) => app.network.change(&input.name, &action).await,
            Command::Policy(Policy::Reconnect { enabled, minutes }) => {
                app.network.configure(&input.name, enabled, minutes).await
            }
        }
    })
    .await
    .map_err(|_| invalid("Wi-Fi 操作失败, 请刷新后核对"))?
    .map_err(invalid)?;
    Ok(StatusCode::NO_CONTENT)
}
