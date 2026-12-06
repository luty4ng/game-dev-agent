//! BYOK provider and model management routes with Windows Keyring secret storage.

use std::collections::BTreeMap;

use gda_core::{
    ApiMode, GdaError, ModelEntry, ProviderConfig, ProviderKind, mask_secret, new_id, now_ms,
};
use gda_llm::{LlmProvider, OpenAiCompatProvider};
use gda_storage::RuntimeStore;
use poem::http::StatusCode;
use poem::web::{Data, Json, Path, Query};
use poem::{IntoResponse, Response, handler};
use serde::Deserialize;

use crate::state::{AppState, error_response};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProviderInput {
    pub name: String,
    #[serde(default)]
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
    #[serde(default)]
    pub extra_headers: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProviderInput {
    pub name: Option<String>,
    pub kind: Option<ProviderKind>,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub clear_api_key: Option<bool>,
    pub extra_headers: Option<BTreeMap<String, String>>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelQuery {
    pub provider_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateModelInput {
    pub provider_id: String,
    pub model_slug: String,
    pub display_name: Option<String>,
    #[serde(default)]
    pub api_mode: ApiMode,
    #[serde(default = "default_context")]
    pub context_window: i64,
    #[serde(default = "default_max_output")]
    pub max_output_tokens: i64,
    #[serde(default)]
    pub supports_vision: bool,
    #[serde(default = "default_true")]
    pub supports_tools: bool,
    #[serde(default)]
    pub supports_reasoning: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateModelInput {
    pub display_name: Option<String>,
    pub api_mode: Option<ApiMode>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub supports_vision: Option<bool>,
    pub supports_tools: Option<bool>,
    pub supports_reasoning: Option<bool>,
    pub enabled: Option<bool>,
}

const fn default_true() -> bool {
    true
}

const fn default_context() -> i64 {
    128_000
}

const fn default_max_output() -> i64 {
    8_192
}

fn attach_masked_key(state: &AppState, mut provider: ProviderConfig) -> ProviderConfig {
    if let Some(ref_id) = provider.api_key_ref.as_deref()
        && let Ok(Some(secret)) = state.secrets.get_secret(ref_id)
        && !secret.trim().is_empty()
    {
        provider.has_api_key = true;
        provider.api_key_masked = Some(mask_secret(&secret));
    }
    provider
}

fn build_llm_client(
    state: &AppState,
    provider: &ProviderConfig,
) -> gda_core::Result<OpenAiCompatProvider> {
    let secret = provider
        .api_key_ref
        .as_deref()
        .and_then(|r| state.secrets.get_secret(r).ok().flatten())
        .filter(|s| !s.trim().is_empty());
    OpenAiCompatProvider::new(
        &provider.base_url,
        secret.as_deref(),
        &provider.extra_headers,
    )
}

#[handler]
pub async fn list_providers(Data(state): Data<&AppState>) -> Response {
    match state.db.list_providers().await {
        Ok(list) => {
            let enriched: Vec<ProviderConfig> = list
                .into_iter()
                .map(|p| attach_masked_key(state, p))
                .collect();
            Json(enriched).into_response()
        }
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_provider(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateProviderInput>,
) -> Response {
    if input.name.trim().is_empty() || input.base_url.trim().is_empty() {
        return error_response(GdaError::InvalidInput(
            "provider name and baseUrl are required".to_owned(),
        ));
    }

    let id = new_id();
    let ref_id = format!("provider:{id}");
    if let Some(key) = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Err(err) = state.secrets.set_secret(&ref_id, key)
    {
        return error_response(err);
    }

    let now = now_ms();
    let provider = ProviderConfig {
        id,
        name: input.name.trim().to_owned(),
        kind: input.kind,
        base_url: input.base_url.trim().trim_end_matches('/').to_owned(),
        api_key_ref: Some(ref_id),
        api_key_masked: None,
        has_api_key: false,
        extra_headers: input.extra_headers,
        enabled: input.enabled,
        is_builtin: false,
        created_at: now,
        updated_at: now,
    };

    if let Err(err) = state.db.upsert_provider(&provider).await {
        return error_response(err);
    }

    (
        StatusCode::CREATED,
        Json(attach_masked_key(state, provider)),
    )
        .into_response()
}

#[handler]
pub async fn update_provider(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateProviderInput>,
) -> Response {
    let mut provider = match state.db.get_provider(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("provider {id}"))),
        Err(err) => return error_response(err),
    };

    if let Some(name) = input.name {
        provider.name = name.trim().to_owned();
    }
    if let Some(kind) = input.kind {
        provider.kind = kind;
    }
    if let Some(base_url) = input.base_url {
        provider.base_url = base_url.trim().trim_end_matches('/').to_owned();
    }
    if let Some(extra_headers) = input.extra_headers {
        provider.extra_headers = extra_headers;
    }
    if let Some(enabled) = input.enabled {
        provider.enabled = enabled;
    }

    let ref_id = provider
        .api_key_ref
        .clone()
        .unwrap_or_else(|| format!("provider:{}", provider.id));
    provider.api_key_ref = Some(ref_id.clone());

    if input.clear_api_key == Some(true) {
        let _ = state.secrets.delete_secret(&ref_id);
    } else if let Some(key) = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Err(err) = state.secrets.set_secret(&ref_id, key)
    {
        return error_response(err);
    }

    provider.updated_at = now_ms();
    if let Err(err) = state.db.upsert_provider(&provider).await {
        return error_response(err);
    }

    Json(attach_masked_key(state, provider)).into_response()
}

#[handler]
pub async fn delete_provider(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    let existing = match state.db.get_provider(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("provider {id}"))),
        Err(err) => return error_response(err),
    };
    if let Some(ref_id) = existing.api_key_ref.as_deref() {
        let _ = state.secrets.delete_secret(ref_id);
    }
    match state.db.delete_provider(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn test_provider(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    let provider = match state.db.get_provider(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("provider {id}"))),
        Err(err) => return error_response(err),
    };
    let client = match build_llm_client(state, &provider) {
        Ok(c) => c,
        Err(err) => return error_response(err),
    };
    let result = client.test_connection().await;
    Json(result).into_response()
}

#[handler]
pub async fn sync_provider_models(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
) -> Response {
    let provider = match state.db.get_provider(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("provider {id}"))),
        Err(err) => return error_response(err),
    };
    let client = match build_llm_client(state, &provider) {
        Ok(c) => c,
        Err(err) => return error_response(err),
    };

    let remote_models = match client.list_models().await {
        Ok(list) => list,
        Err(err) => return error_response(err),
    };

    if let Ok(serialized) = serde_json::to_string(&remote_models) {
        let _ = state
            .runtime
            .cache_set(&format!("models:{id}"), &serialized, 900)
            .await;
    }

    let api_mode = match provider.kind {
        ProviderKind::OpenaiResponses => ApiMode::Responses,
        _ => ApiMode::ChatCompletions,
    };

    let mut saved = Vec::with_capacity(remote_models.len());
    for rm in remote_models {
        let model_id = format!("{id}:{}", rm.slug);
        let existing = state.db.get_model(&model_id).await.ok().flatten();
        let entry = ModelEntry {
            id: model_id,
            provider_id: id.clone(),
            model_slug: rm.slug,
            display_name: existing
                .as_ref()
                .map(|m| m.display_name.clone())
                .unwrap_or(rm.display_name),
            api_mode: existing.as_ref().map(|m| m.api_mode).unwrap_or(api_mode),
            context_window: existing
                .as_ref()
                .map(|m| m.context_window)
                .unwrap_or(rm.context_window),
            max_output_tokens: existing
                .as_ref()
                .map(|m| m.max_output_tokens)
                .unwrap_or(8_192),
            supports_vision: existing
                .as_ref()
                .map(|m| m.supports_vision)
                .unwrap_or(rm.supports_vision),
            supports_tools: existing.as_ref().map(|m| m.supports_tools).unwrap_or(true),
            supports_reasoning: existing
                .as_ref()
                .map(|m| m.supports_reasoning)
                .unwrap_or(rm.supports_reasoning),
            enabled: existing.as_ref().map(|m| m.enabled).unwrap_or(true),
        };
        if let Err(err) = state.db.upsert_model(&entry).await {
            return error_response(err);
        }
        saved.push(entry);
    }

    Json(saved).into_response()
}

#[handler]
pub async fn list_models(
    Data(state): Data<&AppState>,
    Query(query): Query<ModelQuery>,
) -> Response {
    match state.db.list_models(query.provider_id.as_deref()).await {
        Ok(models) => Json(models).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn create_model(
    Data(state): Data<&AppState>,
    Json(input): Json<CreateModelInput>,
) -> Response {
    let slug = input.model_slug.trim();
    if slug.is_empty() {
        return error_response(GdaError::InvalidInput("modelSlug is required".to_owned()));
    }
    let entry = ModelEntry {
        id: format!("{}:{slug}", input.provider_id),
        provider_id: input.provider_id,
        model_slug: slug.to_owned(),
        display_name: input
            .display_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| slug.to_owned()),
        api_mode: input.api_mode,
        context_window: input.context_window,
        max_output_tokens: input.max_output_tokens,
        supports_vision: input.supports_vision,
        supports_tools: input.supports_tools,
        supports_reasoning: input.supports_reasoning,
        enabled: input.enabled,
    };
    match state.db.upsert_model(&entry).await {
        Ok(()) => (StatusCode::CREATED, Json(entry)).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn update_model(
    Data(state): Data<&AppState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateModelInput>,
) -> Response {
    let mut model = match state.db.get_model(&id).await {
        Ok(Some(m)) => m,
        Ok(None) => return error_response(GdaError::NotFound(format!("model {id}"))),
        Err(err) => return error_response(err),
    };
    if let Some(v) = input.display_name {
        model.display_name = v;
    }
    if let Some(v) = input.api_mode {
        model.api_mode = v;
    }
    if let Some(v) = input.context_window {
        model.context_window = v;
    }
    if let Some(v) = input.max_output_tokens {
        model.max_output_tokens = v;
    }
    if let Some(v) = input.supports_vision {
        model.supports_vision = v;
    }
    if let Some(v) = input.supports_tools {
        model.supports_tools = v;
    }
    if let Some(v) = input.supports_reasoning {
        model.supports_reasoning = v;
    }
    if let Some(v) = input.enabled {
        model.enabled = v;
    }

    match state.db.upsert_model(&model).await {
        Ok(()) => Json(model).into_response(),
        Err(err) => error_response(err),
    }
}

#[handler]
pub async fn delete_model(Data(state): Data<&AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_model(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => error_response(err),
    }
}
