//! Skills discovery, toggle, content preview, and external importer routes.

use std::path::PathBuf;

use gda_core::{GdaError, SkillScope};
use gda_skills::{
    discover_skills, import_skill_dirs, read_skill_raw_content, scan_external_skills,
};
use poem::web::{Data, Json, Path, Query};
use poem::{IntoResponse, Response, handler};
use serde::Deserialize;

use crate::state::{AppState, error_response};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsQuery {
    pub project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillContentQuery {
    pub path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSkillStateInput {
    pub scope: SkillScope,
    pub project_id: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSkillsInput {
    pub source_dirs: Vec<String>,
    pub target_scope: SkillScope,
    pub project_id: Option<String>,
}

async fn resolve_project_root(state: &AppState, project_id: Option<&str>) -> Option<PathBuf> {
    let pid = project_id?;
    state
        .db
        .get_project(pid)
        .await
        .ok()
        .flatten()
        .map(|p| PathBuf::from(p.root_path))
}

#[handler]
pub async fn list_skills(
    Data(state): Data<&AppState>,
    Query(query): Query<SkillsQuery>,
) -> Response {
    let states = match state.db.list_skill_states().await {
        Ok(m) => m,
        Err(err) => return error_response(err),
    };
    let proj_root = resolve_project_root(state, query.project_id.as_deref()).await;
    let skills = discover_skills(query.project_id.as_deref(), proj_root.as_deref(), &states);
    Json(skills).into_response()
}

#[handler]
pub async fn reload_skills(
    Data(state): Data<&AppState>,
    Query(query): Query<SkillsQuery>,
) -> Response {
    let states = match state.db.list_skill_states().await {
        Ok(m) => m,
        Err(err) => return error_response(err),
    };
    let proj_root = resolve_project_root(state, query.project_id.as_deref()).await;
    let skills = discover_skills(query.project_id.as_deref(), proj_root.as_deref(), &states);
    Json(skills).into_response()
}

#[handler]
pub async fn get_skill_content(Query(query): Query<SkillContentQuery>) -> Response {
    match read_skill_raw_content(&query.path) {
        Ok(content) => {
            Json(serde_json::json!({ "path": query.path, "content": content })).into_response()
        }
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn patch_skill_state(
    Data(state): Data<&AppState>,
    Path(skill_key): Path<String>,
    Json(input): Json<UpdateSkillStateInput>,
) -> Response {
    let decoded_key = url::form_urlencoded::parse(format!("k={skill_key}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or(skill_key);

    match state
        .db
        .set_skill_state(
            &decoded_key,
            input.scope,
            input.project_id.as_deref(),
            input.enabled,
            input.pinned,
        )
        .await
    {
        Ok(()) => Json(serde_json::json!({
            "skillKey": decoded_key,
            "enabled": input.enabled,
            "pinned": input.pinned,
        }))
        .into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn list_external_skills() -> Response {
    let list = tokio::task::spawn_blocking(scan_external_skills)
        .await
        .unwrap_or_default();
    Json(list).into_response()
}

#[handler]
pub async fn import_skills(
    Data(state): Data<&AppState>,
    Json(input): Json<ImportSkillsInput>,
) -> Response {
    if input.source_dirs.is_empty() {
        return error_response(GdaError::InvalidInput(
            "sourceDirs must not be empty".to_owned(),
        ));
    }
    let proj_root = resolve_project_root(state, input.project_id.as_deref()).await;
    match import_skill_dirs(&input.source_dirs, input.target_scope, proj_root.as_deref()) {
        Ok(imported) => Json(serde_json::json!({ "imported": imported })).into_response(),
        Err(err) => error_response(err),
    }
}
