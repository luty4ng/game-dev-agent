//! Agent run execution, SSE event streaming with Last-Event-ID replay, cancel, and approvals.

use std::collections::HashSet;
use std::time::Duration;

use futures::StreamExt;
use gda_agent::StartRunInput;
use gda_core::{AgentStreamEvent, ApprovalDecision, AttachmentRef, PermissionMode};
use gda_storage::RuntimeStore;
use poem::http::{HeaderMap, StatusCode};
use poem::web::sse::{Event, SSE};
use poem::web::{Data, Json, Path, Query};
use poem::{IntoResponse, Response, handler};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::state::{AppState, error_response};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRunRequest {
    pub prompt: String,
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    #[serde(default)]
    pub activated_skills: Vec<String>,
    pub model_id: Option<String>,
    pub permission_mode: Option<PermissionMode>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRunResponse {
    pub run_id: String,
    pub user_msg_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SseQuery {
    pub last_event_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub decision: ApprovalDecision,
}

#[handler]
pub async fn start_run(
    Data(state): Data<&AppState>,
    Path(session_id): Path<String>,
    Json(req): Json<CreateRunRequest>,
) -> Response {
    // Discover enabled skills and load explicitly activated `/skill-name` bodies for this turn
    let session_opt = state.db.get_session(&session_id).await.ok().flatten();
    let project_id = session_opt.as_ref().and_then(|s| s.project_id.as_deref());
    let project_root = match project_id {
        Some(pid) => state
            .db
            .get_project(pid)
            .await
            .ok()
            .flatten()
            .map(|p| std::path::PathBuf::from(p.root_path)),
        None => None,
    };

    let skill_states = state.db.list_skill_states().await.unwrap_or_default();
    let all_skills =
        gda_skills::discover_skills(project_id, project_root.as_deref(), &skill_states);
    let enabled_skills = gda_skills::effective_enabled_skills(&all_skills);

    let mut activated_skill_bodies = Vec::new();
    for sk_name in &req.activated_skills {
        if let Ok(body) = gda_skills::load_skill_body_by_name(sk_name, project_root.as_deref()) {
            activated_skill_bodies.push((sk_name.clone(), body));
        }
    }

    let input = StartRunInput {
        session_id,
        prompt: req.prompt,
        attachments: req.attachments,
        model_id: req.model_id,
        permission_mode: req.permission_mode,
        enabled_skills,
        activated_skill_bodies,
    };

    match state.agent.start_run(input).await {
        Ok(started) => (
            StatusCode::ACCEPTED,
            Json(CreateRunResponse {
                run_id: started.run_id,
                user_msg_id: started.user_msg_id,
            }),
        )
            .into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn stream_run_events(
    Data(state): Data<&AppState>,
    Path(run_id): Path<String>,
    headers: &HeaderMap,
    Query(query): Query<SseQuery>,
) -> SSE {
    let last_id = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or(query.last_event_id);

    let runtime = state.runtime.clone();
    let (tx, rx) = mpsc::channel::<Event>(128);

    tokio::spawn(async move {
        // Subscribe BEFORE replaying so no live event is lost between replay and live stream
        let live_stream_res = runtime.subscribe_run_events(&run_id).await;
        let backlog = runtime
            .read_run_events_since(&run_id, last_id.as_deref())
            .await
            .unwrap_or_default();

        let mut seen = HashSet::new();
        for (ev_id, ev) in backlog {
            seen.insert(ev_id.clone());
            let is_terminal = matches!(ev, AgentStreamEvent::RunFinished { .. });
            if let Ok(json) = serde_json::to_string(&ev)
                && tx.send(Event::message(json).id(ev_id)).await.is_err()
            {
                return;
            }
            if is_terminal {
                return;
            }
        }

        let Ok(mut live) = live_stream_res else {
            return;
        };

        while let Some((ev_id, ev)) = live.next().await {
            if !seen.insert(ev_id.clone()) {
                continue;
            }
            let is_terminal = matches!(ev, AgentStreamEvent::RunFinished { .. });
            if let Ok(json) = serde_json::to_string(&ev)
                && tx.send(Event::message(json).id(ev_id)).await.is_err()
            {
                return;
            }
            if is_terminal {
                return;
            }
        }
    });

    SSE::new(ReceiverStream::new(rx)).keep_alive(Duration::from_secs(15))
}

#[handler]
pub async fn cancel_run(Data(state): Data<&AppState>, Path(run_id): Path<String>) -> Response {
    match state.agent.cancel_run(&run_id).await {
        Ok(()) => Json(serde_json::json!({ "cancelled": true })).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn submit_approval(
    Data(state): Data<&AppState>,
    Path(approval_id): Path<String>,
    Json(req): Json<ApprovalRequest>,
) -> Response {
    match state.agent.resolve_approval(&approval_id, req.decision) {
        Ok(()) => Json(serde_json::json!({ "resolved": true })).into_response(),
        Err(err) => error_response(err),
    }
}
