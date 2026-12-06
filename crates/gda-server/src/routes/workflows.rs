//! REST & SSE routes for ComfyUI-style Visual Workflow DAGs.

use futures::StreamExt;
use gda_core::{GdaError, WorkflowDef, WorkflowGraph, new_id, now_ms};
use poem::http::StatusCode;
use poem::web::sse::{Event, SSE};
use poem::web::{Data, Json, Path};
use poem::{IntoResponse, Response, handler};
use serde::Deserialize;
use serde_json::Value;
use tokio_stream::wrappers::BroadcastStream;

use crate::state::{AppState, error_response};
use crate::workflow_engine::{
    WorkflowApprovalPayload, compute_topological_layers, start_workflow_run,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub project_id: Option<String>,
    #[serde(default)]
    pub graph: WorkflowGraph,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkflowInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub project_id: Option<Option<String>>,
    pub graph: Option<WorkflowGraph>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartWorkflowRunInput {
    #[serde(default)]
    pub inputs: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApproveNodeInput {
    pub node_id: String,
    pub approved: bool,
    pub edited_text: Option<String>,
}

#[handler]
pub async fn list_workflows(Data(state): Data<&AppState>) -> Response {
    match state.db.list_workflows().await {
        Ok(list) => Json(list).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn get_workflow(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_workflow(&id).await {
        Ok(Some(wf)) => Json(wf).into_response(),
        Ok(None) => error_response(GdaError::NotFound(format!("workflow {id}"))),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_workflow(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateWorkflowInput>,
) -> Response {
    if input.name.trim().is_empty() {
        return error_response(GdaError::InvalidInput("工作流名称不能为空".into()));
    }
    let now = now_ms();
    let wf = WorkflowDef {
        id: new_id(),
        name: input.name.trim().to_owned(),
        description: input.description.trim().to_owned(),
        project_id: input.project_id,
        schema_version: 1,
        graph: input.graph,
        created_at: now,
        updated_at: now,
    };
    match state.db.upsert_workflow(&wf).await {
        Ok(()) => (StatusCode::CREATED, Json(wf)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn update_workflow(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateWorkflowInput>,
) -> Response {
    let mut wf = match state.db.get_workflow(&id).await {
        Ok(Some(w)) => w,
        Ok(None) => return error_response(GdaError::NotFound(format!("workflow {id}"))),
        Err(err) => return error_response(err),
    };
    if let Some(name) = input.name {
        wf.name = name.trim().to_owned();
    }
    if let Some(desc) = input.description {
        wf.description = desc.trim().to_owned();
    }
    if let Some(pid) = input.project_id {
        wf.project_id = pid;
    }
    if let Some(graph) = input.graph {
        if !graph.nodes.is_empty()
            && let Err(err) = compute_topological_layers(&graph)
        {
            return error_response(err);
        }
        wf.graph = graph;
    }
    wf.updated_at = now_ms();
    match state.db.upsert_workflow(&wf).await {
        Ok(()) => Json(wf).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_workflow(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_workflow(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn trigger_workflow_run(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<StartWorkflowRunInput>,
) -> Response {
    let wf = match state.db.get_workflow(&id).await {
        Ok(Some(w)) => w,
        Ok(None) => return error_response(GdaError::NotFound(format!("workflow {id}"))),
        Err(err) => return error_response(err),
    };
    let payload = if input.inputs.is_null() {
        serde_json::json!({})
    } else {
        input.inputs
    };
    match start_workflow_run(state.clone(), wf, payload).await {
        Ok(run) => (StatusCode::CREATED, Json(run)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn list_workflow_runs(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    match state.db.list_workflow_runs(&id, 30).await {
        Ok(runs) => Json(runs).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn get_workflow_run(
    Data(state): Data<&AppState>,
    Path(run_id): Path<String>,
) -> Response {
    match state.db.get_workflow_run(&run_id).await {
        Ok(Some(run)) => Json(run).into_response(),
        Ok(None) => error_response(GdaError::NotFound(format!("workflow run {run_id}"))),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn stream_workflow_events(
    Data(state): Data<&AppState>,
    Path(run_id): Path<String>,
) -> Response {
    let Some(rx) = state.workflow_rt.subscribe(&run_id) else {
        return error_response(GdaError::NotFound("工作流执行流不存在或已结束".into()));
    };
    let stream = BroadcastStream::new(rx).filter_map(|item| async move {
        let ev = item.ok()?;
        let data = serde_json::to_string(&ev).ok()?;
        Some(Event::message(data).event_type("workflow"))
    });
    SSE::new(stream)
        .keep_alive(std::time::Duration::from_secs(15))
        .into_response()
}

#[handler]
pub async fn cancel_workflow_run(
    Data(state): Data<&AppState>,
    Path(run_id): Path<String>,
) -> Response {
    let ok = state.workflow_rt.cancel(&run_id);
    Json(serde_json::json!({ "cancelled": ok })).into_response()
}

#[handler]
pub async fn approve_workflow_node(
    Data(state): Data<&AppState>,
    Path(run_id): Path<String>,
    Json(input): Json<ApproveNodeInput>,
) -> Response {
    let ok = state.workflow_rt.resolve_approval(
        &run_id,
        &input.node_id,
        WorkflowApprovalPayload {
            approved: input.approved,
            edited_text: input.edited_text,
        },
    );
    if !ok {
        return error_response(GdaError::NotFound("审批节点不存在或已被处理".into()));
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}
