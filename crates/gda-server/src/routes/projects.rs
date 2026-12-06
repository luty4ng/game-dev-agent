//! Workspace project CRUD and automatic game engine detection routes.

use std::path::Path;

use gda_core::{EngineHint, GdaError, Project, new_id, now_ms};
use poem::http::StatusCode;
use poem::web::{Data, Json, Path as RoutePath, Query};
use poem::{IntoResponse, Response, handler};
use serde::Deserialize;

use crate::state::{AppState, error_response};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectListQuery {
    #[serde(default)]
    pub include_archived: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectInput {
    pub root_path: String,
    pub name: Option<String>,
    pub engine_hint: Option<EngineHint>,
    pub default_model_id: Option<String>,
    #[serde(default)]
    pub ignore_patterns: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProjectInput {
    pub name: Option<String>,
    pub engine_hint: Option<EngineHint>,
    pub default_model_id: Option<Option<String>>,
    pub ignore_patterns: Option<Vec<String>>,
    pub archived: Option<bool>,
}

/// Inspects a local directory to guess the game engine type.
#[must_use]
pub fn detect_engine_hint(root: &Path) -> EngineHint {
    if root
        .join("ProjectSettings")
        .join("ProjectVersion.txt")
        .exists()
        || (root.join("Assets").is_dir() && root.join("Packages").join("manifest.json").exists())
    {
        return EngineHint::Unity;
    }

    if root.join("project.godot").exists() {
        return EngineHint::Godot;
    }

    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if let Some(ext) = entry.path().extension().and_then(|e| e.to_str())
                && ext.eq_ignore_ascii_case("uproject")
            {
                return EngineHint::Unreal;
            }
        }
    }

    if root.join("package.json").exists() {
        return EngineHint::Web;
    }

    EngineHint::Generic
}

#[handler]
pub async fn list_projects(
    Data(state): Data<&AppState>,
    Query(query): Query<ProjectListQuery>,
) -> Response {
    match state.db.list_projects(query.include_archived).await {
        Ok(list) => Json(list).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_project(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateProjectInput>,
) -> Response {
    let raw_path = input.root_path.trim();
    if raw_path.is_empty() {
        return error_response(GdaError::InvalidInput("rootPath is required".to_owned()));
    }

    let canonical = match dunce::canonicalize(raw_path) {
        Ok(p) if p.is_dir() => p,
        Ok(_) => {
            return error_response(GdaError::InvalidInput(
                "project rootPath must be a directory".to_owned(),
            ));
        }
        Err(err) => {
            return error_response(GdaError::InvalidInput(format!(
                "invalid project directory '{raw_path}': {err}"
            )));
        }
    };

    let root_str = canonical.to_string_lossy().into_owned();
    if let Ok(Some(mut existing)) = state.db.find_project_by_path(&root_str).await {
        existing.archived = false;
        existing.updated_at = now_ms();
        let _ = state.db.upsert_project(&existing).await;
        return Json(existing).into_response();
    }

    let inferred_name = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled Project")
        .to_owned();
    let engine_hint = input
        .engine_hint
        .unwrap_or_else(|| detect_engine_hint(&canonical));
    let now = now_ms();

    let project = Project {
        id: new_id(),
        name: input
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(inferred_name),
        root_path: root_str,
        engine_hint,
        default_model_id: input.default_model_id,
        ignore_patterns: input.ignore_patterns,
        archived: false,
        created_at: now,
        updated_at: now,
    };

    match state.db.upsert_project(&project).await {
        Ok(()) => (StatusCode::CREATED, Json(project)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn update_project(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
    Json(input): Json<UpdateProjectInput>,
) -> Response {
    let mut project = match state.db.get_project(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("project {id}"))),
        Err(err) => return error_response(err),
    };

    if let Some(name) = input.name {
        project.name = name.trim().to_owned();
    }
    if let Some(hint) = input.engine_hint {
        project.engine_hint = hint;
    }
    if let Some(model_opt) = input.default_model_id {
        project.default_model_id = model_opt;
    }
    if let Some(patterns) = input.ignore_patterns {
        project.ignore_patterns = patterns;
    }
    if let Some(archived) = input.archived {
        project.archived = archived;
    }
    project.updated_at = now_ms();

    match state.db.upsert_project(&project).await {
        Ok(()) => Json(project).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_project(
    Data(state): Data<&AppState>,
    RoutePath(id): RoutePath<String>,
) -> Response {
    match state.db.delete_project(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}
