use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ApiError, Session};
use crate::{reboot, system};

#[derive(Serialize)]
pub struct Timed<T> {
    #[serde(flatten)]
    data: T,
    time: u64,
    uptime: Option<u64>,
}

// Attach the host clock at response time so it stays independent of the schedule revision.
fn timed<T>(data: T) -> Timed<T> {
    Timed {
        data,
        time: system::unix_time(),
        uptime: sysinfo::System::uptime().ok(),
    }
}

pub async fn get(_: Session) -> Result<Json<Timed<reboot::Schedule>>, ApiError> {
    Ok(Json(timed(reboot::read().await?)))
}

pub async fn history(_: Session) -> Result<Json<Timed<Value>>, ApiError> {
    let records = reboot::history::read().await?;
    Ok(Json(timed(
        json!({"records":records,"timezone":system::local_timezone()}),
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    #[serde(default)]
    confirm: bool,
}

pub async fn now(
    _: Session,
    Json(input): Json<Confirmation>,
    run: impl AsyncFnOnce() -> anyhow::Result<()>,
) -> Result<StatusCode, ApiError> {
    if !input.confirm {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "请确认立即重启主机",
        ));
    }
    run().await.map_err(|error| {
        tracing::warn!(?error, "Immediate reboot failed");
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "立即重启失败, 请检查 Pug 日志",
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Change {
    revision: Option<String>,
    plans: Vec<reboot::Plan>,
}

pub async fn save(_: Session, Json(input): Json<Change>) -> Response {
    let Some(base) = input.revision.filter(|s| !s.is_empty()) else {
        return ApiError(StatusCode::PRECONDITION_REQUIRED, "请先读取当前重启计划").into_response();
    };
    match reboot::save(base, input.plans).await {
        Ok(saved) => Json(timed(saved)).into_response(),
        Err(err) => {
            if let Some(reboot::Conflict(current)) = err.downcast_ref::<reboot::Conflict>() {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error":"重启计划或时区已更改, 请核对最新值","current":timed(current)})),
                )
                    .into_response();
            }
            if err.is::<reboot::Invalid>() {
                return ApiError(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "请检查星期, 时间及重复的重启计划",
                )
                .into_response();
            }
            tracing::warn!(error=?err,"Could not save reboot schedule");
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "保存重启计划失败, 请检查 Pug 日志",
            )
            .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_and_history_include_the_host_clock() {
        let schedule = reboot::Schedule {
            revision: "saved".into(),
            timezone: "UTC".into(),
            plans: vec![],
        };
        let start = system::unix_time();
        let response = json!(timed(&schedule));
        let history = json!(timed(json!({"records": [], "timezone": "UTC"})));
        assert_eq!(response["revision"], "saved");
        assert_eq!(response["plans"], json!([]));
        assert_eq!(history["records"], json!([]));
        for sample in [response, history] {
            assert_eq!(sample["timezone"], "UTC");
            assert!((start..=system::unix_time()).contains(&sample["time"].as_u64().unwrap()));
            assert!(matches!(
                sample.get("uptime"),
                Some(Value::Null | Value::Number(_))
            ));
        }
    }
}
