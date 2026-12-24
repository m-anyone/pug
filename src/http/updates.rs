use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use super::{ApiError, App, Session, update};

pub(super) async fn check(_: Session, State(state): State<App>) -> Response {
    if !update::ENABLED {
        return ApiError(StatusCode::FORBIDDEN, "开发版已停用在线更新").into_response();
    }
    match update::check(&state.client).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => failure(error),
    }
}

fn failure(error: anyhow::Error) -> Response {
    if let Some(update::Incompatible { current, target }) = error.downcast_ref() {
        let message = format!(
            "版本不兼容. Pug {target} 仅支持从此前最近 30 个正式版直接升级. 请先备份 /opt/pug, 再用 sudo pug update <版本号> 从 {current} 升级到兼容的中间版本."
        );
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": message, "current": current.to_string(), "latest": target.to_string()})),
        ).into_response();
    }
    tracing::warn!(%error, "Update check failed");
    if error.is::<update::NoRelease>() {
        ApiError(StatusCode::NOT_FOUND, "当前仓库还没有公开的正式版本")
    } else if error.is::<update::InvalidSources>() {
        ApiError(StatusCode::BAD_GATEWAY, "目标版本的升级兼容名单缺失或无效")
    } else {
        ApiError(
            StatusCode::BAD_GATEWAY,
            "检查更新失败, 请检查网络或代理设置",
        )
    }
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn incompatible_update_explains_the_intermediate_step() {
        let response = failure(
            update::Incompatible {
                current: "1.0.0".parse().unwrap(),
                target: "1.0.31".parse().unwrap(),
            }
            .into(),
        );
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        let result: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(result["current"], "1.0.0");
        assert_eq!(result["latest"], "1.0.31");
        for text in [
            "1.0.0",
            "1.0.31",
            "最近 30 个正式版",
            "pug update",
            "中间版本",
        ] {
            assert!(result["error"].as_str().unwrap().contains(text));
        }
        assert_eq!(
            failure(update::InvalidSources.into()).status(),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(
            failure(update::NoRelease.into()).status(),
            StatusCode::NOT_FOUND
        );
    }
}
