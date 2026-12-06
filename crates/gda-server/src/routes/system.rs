//! System health, global settings, and Redis connection management routes.

use gda_core::{AppSettings, RuntimeHealth};
use gda_storage::RuntimeStore;
use poem::web::{Data, Json};
use poem::{IntoResponse, Response, handler};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::{AppState, error_response};

/// Health response payload returned by `GET /api/v1/health`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub sqlite: &'static str,
    pub runtime: RuntimeHealth,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisTestInput {
    pub redis_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub persist: bool,
}

const fn default_true() -> bool {
    true
}

#[handler]
pub async fn health_handler(Data(state): Data<&AppState>) -> Json<HealthResponse> {
    let sqlite = match state.db.ping().await {
        Ok(()) => "ok",
        Err(_) => "error",
    };
    let runtime = state.runtime.health().await;
    Json(HealthResponse {
        status: if sqlite == "ok" { "ok" } else { "degraded" },
        version: state.version,
        sqlite,
        runtime,
    })
}

#[handler]
pub async fn get_settings(Data(state): Data<&AppState>) -> Response {
    match state.db.load_settings().await {
        Ok(settings) => Json(settings).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn patch_settings(Data(state): Data<&AppState>, Json(patch): Json<Value>) -> Response {
    let current = match state.db.load_settings().await {
        Ok(s) => s,
        Err(err) => return error_response(err),
    };

    let mut current_val = match serde_json::to_value(&current) {
        Ok(v) => v,
        Err(err) => return error_response(gda_core::GdaError::Internal(err.to_string())),
    };

    if let (Some(dst), Some(src)) = (current_val.as_object_mut(), patch.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }

    let updated: AppSettings = match serde_json::from_value(current_val) {
        Ok(s) => s,
        Err(err) => {
            return error_response(gda_core::GdaError::InvalidInput(format!(
                "invalid settings payload: {err}"
            )));
        }
    };

    if let Err(err) = state.db.save_settings(&updated).await {
        return error_response(err);
    }

    // Hot-apply Redis changes if URL or enabled flag changed
    if updated.redis_url != current.redis_url || updated.redis_enabled != current.redis_enabled {
        let _ = state
            .runtime
            .reconfigure(&updated.redis_url, updated.redis_enabled)
            .await;
    }

    Json(updated).into_response()
}

#[handler]
pub async fn test_redis(
    Data(state): Data<&AppState>,
    Json(input): Json<RedisTestInput>,
) -> Response {
    let health = state
        .runtime
        .reconfigure(&input.redis_url, input.enabled)
        .await;

    if input.persist
        && let Ok(mut settings) = state.db.load_settings().await
    {
        settings.redis_url = input.redis_url;
        settings.redis_enabled = input.enabled;
        let _ = state.db.save_settings(&settings).await;
    }

    Json(health).into_response()
}
