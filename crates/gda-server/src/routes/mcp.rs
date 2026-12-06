//! MCP server CRUD, presets, reconnect, tool listing, and external JSON importer routes.

use gda_core::{GdaError, McpScope, McpServerConfig, McpTransport, new_id, now_ms};
use gda_mcp::{builtin_mcp_presets, parse_external_mcp_json};
use gda_storage::RuntimeStore;
use poem::http::StatusCode;
use poem::web::{Data, Json, Path, Query};
use poem::{IntoResponse, Response, handler};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::{AppState, error_response};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpListQuery {
    pub project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMcpInput {
    #[serde(default)]
    pub scope: McpScope,
    pub project_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub transport: McpTransport,
    pub config_json: Value,
    pub preset_tag: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub auto_approve: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMcpInput {
    pub name: Option<String>,
    pub transport: Option<McpTransport>,
    pub config_json: Option<Value>,
    pub enabled: Option<bool>,
    pub auto_approve: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportMcpInput {
    pub raw_json: String,
    #[serde(default)]
    pub scope: McpScope,
    pub project_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolView {
    pub name: String,
    pub namespaced_name: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatusView {
    pub server: McpServerConfig,
    pub connected: bool,
    pub last_error: Option<String>,
    pub tools: Vec<McpToolView>,
}

const fn default_true() -> bool {
    true
}

fn to_view(state: &AppState, server: McpServerConfig) -> McpServerStatusView {
    let rt = state.mcp.status_of(&server.id);
    McpServerStatusView {
        server,
        connected: rt.connected,
        last_error: rt.last_error,
        tools: rt
            .tools
            .into_iter()
            .map(|t| McpToolView {
                name: t.raw_name,
                namespaced_name: t.namespaced_name,
                description: t.description,
            })
            .collect(),
    }
}

#[handler]
pub async fn list_mcp_presets() -> Response {
    Json(builtin_mcp_presets()).into_response()
}

#[handler]
pub async fn list_mcp_servers(
    Data(state): Data<&AppState>,
    Query(query): Query<McpListQuery>,
) -> Response {
    let servers = match state.db.list_mcp_servers(query.project_id.as_deref()).await {
        Ok(list) => list,
        Err(err) => return error_response(err),
    };
    let views: Vec<McpServerStatusView> =
        servers.into_iter().map(|srv| to_view(state, srv)).collect();
    Json(views).into_response()
}

#[handler]
pub async fn create_mcp_server(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateMcpInput>,
) -> Response {
    if input.name.trim().is_empty() {
        return error_response(GdaError::InvalidInput(
            "MCP server name is required".to_owned(),
        ));
    }

    let now = now_ms();
    let server = McpServerConfig {
        id: new_id(),
        scope: input.scope,
        project_id: match input.scope {
            McpScope::Project => input.project_id,
            McpScope::Global => None,
        },
        name: input.name.trim().to_owned(),
        transport: input.transport,
        config_json: input.config_json,
        preset_tag: input.preset_tag,
        enabled: input.enabled,
        auto_approve: input.auto_approve,
        created_at: now,
        updated_at: now,
    };

    if let Err(err) = state.db.upsert_mcp_server(&server).await {
        return error_response(err);
    }

    let rt = state.mcp.connect_server(&server).await;
    if let Ok(cached) = serde_json::to_string(&rt.tools) {
        let _ = state
            .runtime
            .cache_set(&format!("mcp:{}:tools", server.id), &cached, 600)
            .await;
    }

    (StatusCode::CREATED, Json(to_view(state, server))).into_response()
}

#[handler]
pub async fn update_mcp_server(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateMcpInput>,
) -> Response {
    let mut server = match state.db.get_mcp_server(&id).await {
        Ok(Some(s)) => s,
        Ok(None) => return error_response(GdaError::NotFound(format!("mcp server {id}"))),
        Err(err) => return error_response(err),
    };

    if let Some(v) = input.name {
        server.name = v.trim().to_owned();
    }
    if let Some(v) = input.transport {
        server.transport = v;
    }
    if let Some(v) = input.config_json {
        server.config_json = v;
    }
    if let Some(v) = input.enabled {
        server.enabled = v;
    }
    if let Some(v) = input.auto_approve {
        server.auto_approve = v;
    }
    server.updated_at = now_ms();

    if let Err(err) = state.db.upsert_mcp_server(&server).await {
        return error_response(err);
    }

    let _ = state.mcp.connect_server(&server).await;
    Json(to_view(state, server)).into_response()
}

#[handler]
pub async fn delete_mcp_server(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    state.mcp.disconnect_server(&id).await;
    match state.db.delete_mcp_server(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn reconnect_mcp_server(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
) -> Response {
    let server = match state.db.get_mcp_server(&id).await {
        Ok(Some(s)) => s,
        Ok(None) => return error_response(GdaError::NotFound(format!("mcp server {id}"))),
        Err(err) => return error_response(err),
    };

    let rt = state.mcp.connect_server(&server).await;
    if let Ok(cached) = serde_json::to_string(&rt.tools) {
        let _ = state
            .runtime
            .cache_set(&format!("mcp:{}:tools", server.id), &cached, 600)
            .await;
    }
    Json(to_view(state, server)).into_response()
}

#[handler]
pub async fn list_mcp_server_tools(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
) -> Response {
    let rt = state.mcp.status_of(&id);
    Json(rt.tools).into_response()
}

#[handler]
pub async fn import_mcp_servers(
    Data(state): Data<&AppState>,
    Json(input): Json<ImportMcpInput>,
) -> Response {
    let parsed = match parse_external_mcp_json(&input.raw_json, input.scope, input.project_id) {
        Ok(list) => list,
        Err(err) => return error_response(err),
    };

    let mut count = 0usize;
    for srv in parsed {
        if state.db.upsert_mcp_server(&srv).await.is_ok() {
            let _ = state.mcp.connect_server(&srv).await;
            count += 1;
        }
    }

    Json(serde_json::json!({ "imported": count })).into_response()
}
