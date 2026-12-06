//! Session CRUD, branching, search, batch delete, and context compaction routes.

use gda_core::{
    GdaError, Message, PermissionMode, Session, SessionStatus, ToolExecution, new_id, now_ms,
};
use poem::http::StatusCode;
use poem::web::{Data, Json, Path, Query};
use poem::{IntoResponse, Response, handler};
use serde::{Deserialize, Serialize};

use crate::state::{AppState, error_response};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionListQuery {
    pub project_id: Option<String>,
    #[serde(default)]
    pub include_archived: bool,
    pub q: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionInput {
    pub project_id: Option<String>,
    pub title: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionInput {
    pub project_id: Option<Option<String>>,
    pub title: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub provider_id: Option<Option<String>>,
    pub model_id: Option<Option<String>>,
    pub archived: Option<bool>,
    pub pinned: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchSessionInput {
    pub from_msg_id: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteInput {
    pub ids: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDetailResponse {
    pub session: Session,
    pub messages: Vec<Message>,
    pub tool_executions: Vec<ToolExecution>,
    pub active_run_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactResponse {
    pub summary_message: Message,
    pub context_tokens_used: i64,
}

#[handler]
pub async fn list_sessions(
    Data(state): Data<&AppState>,
    Query(query): Query<SessionListQuery>,
) -> Response {
    match state
        .db
        .list_sessions(
            query.project_id.as_deref(),
            query.include_archived,
            query.q.as_deref(),
        )
        .await
    {
        Ok(list) => Json(list).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_session(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateSessionInput>,
) -> Response {
    let settings = state.db.load_settings().await.unwrap_or_default();
    let mut model_id = input.model_id.or(settings.default_model_id);
    if model_id.is_none()
        && let Some(pid) = input.project_id.as_deref()
        && let Ok(Some(proj)) = state.db.get_project(pid).await
    {
        model_id = proj.default_model_id;
    }

    let mut context_max = 128_000i64;
    let mut provider_id = input.provider_id;
    if let Some(mid) = model_id.as_deref()
        && let Ok(Some(m)) = state.db.get_model(mid).await
    {
        context_max = m.context_window;
        if provider_id.is_none() {
            provider_id = Some(m.provider_id);
        }
    }

    let now = now_ms();
    let session = Session {
        id: new_id(),
        project_id: input.project_id,
        parent_session_id: None,
        forked_from_msg_id: None,
        title: input
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "新会话".to_owned()),
        permission_mode: input
            .permission_mode
            .unwrap_or(settings.default_permission_mode),
        provider_id,
        model_id,
        status: SessionStatus::Idle,
        archived: false,
        pinned: false,
        context_tokens_used: 0,
        context_tokens_max: context_max,
        created_at: now,
        updated_at: now,
    };

    match state.db.upsert_session(&session).await {
        Ok(()) => (StatusCode::CREATED, Json(session)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn get_session_detail(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    let session = match state.db.get_session(&id).await {
        Ok(Some(s)) => s,
        Ok(None) => return error_response(GdaError::NotFound(format!("session {id}"))),
        Err(err) => return error_response(err),
    };
    let messages = match state.db.list_messages(&id).await {
        Ok(m) => m,
        Err(err) => return error_response(err),
    };
    let tool_executions = match state.db.list_tool_executions(&id).await {
        Ok(t) => t,
        Err(err) => return error_response(err),
    };
    let active_run_id = state.agent.active_run_for_session(&id);

    Json(SessionDetailResponse {
        session,
        messages,
        tool_executions,
        active_run_id,
    })
    .into_response()
}

#[handler]
pub async fn update_session(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateSessionInput>,
) -> Response {
    let mut session = match state.db.get_session(&id).await {
        Ok(Some(s)) => s,
        Ok(None) => return error_response(GdaError::NotFound(format!("session {id}"))),
        Err(err) => return error_response(err),
    };

    if let Some(pid) = input.project_id {
        session.project_id = pid;
    }
    if let Some(title) = input.title {
        session.title = title.trim().to_owned();
    }
    if let Some(pm) = input.permission_mode {
        session.permission_mode = pm;
    }
    if let Some(prov) = input.provider_id {
        session.provider_id = prov;
    }
    if let Some(model_opt) = input.model_id {
        session.model_id = model_opt.clone();
        if let Some(mid) = model_opt.as_deref()
            && let Ok(Some(m)) = state.db.get_model(mid).await
        {
            session.context_tokens_max = m.context_window;
            session.provider_id = Some(m.provider_id);
        }
    }
    if let Some(archived) = input.archived {
        session.archived = archived;
    }
    if let Some(pinned) = input.pinned {
        session.pinned = pinned;
    }
    session.updated_at = now_ms();

    match state.db.upsert_session(&session).await {
        Ok(()) => Json(session).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_session(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_session(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn batch_delete_sessions(
    Data(state): Data<&AppState>,
    Json(input): Json<BatchDeleteInput>,
) -> Response {
    match state.db.delete_sessions_batch(&input.ids).await {
        Ok(deleted) => Json(serde_json::json!({ "deleted": deleted })).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn branch_session(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<BranchSessionInput>,
) -> Response {
    match state
        .db
        .branch_session(&id, input.from_msg_id.as_deref(), input.title)
        .await
    {
        Ok(branch) => (StatusCode::CREATED, Json(branch)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn compact_session(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    match state.agent.compact_session(&id).await {
        Ok((summary_message, context_tokens_used)) => Json(CompactResponse {
            summary_message,
            context_tokens_used,
        })
        .into_response(),
        Err(err) => error_response(err),
    }
}
