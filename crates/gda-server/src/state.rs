//! Shared application state injected into `poem` route handlers.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use dashmap::DashMap;
use gda_agent::{AgentRunner, ToolDispatcher};
use gda_core::{GdaError, ProviderConfig};
use gda_mcp::McpManager;
use gda_storage::{
    HybridRuntimeStore, KeyringSecretStore, MemorySecretStore, SecretStore, SqliteStore,
};
use poem::http::StatusCode;
use poem::{IntoResponse, Response};

use crate::dispatcher::WorkbenchToolDispatcher;
use crate::workflow_engine::WorkflowRuntime;

/// In-memory tracking record for short-lived browser OAuth / Device Code flows.
#[derive(Debug, Clone)]
pub struct OAuthFlowRecord {
    pub kind: String,
    pub status: String,
    pub message: Option<String>,
    pub provider: Option<ProviderConfig>,
    pub device_code: Option<String>,
    pub created_at: i64,
}

/// Shared backend state for the embedded `poem` server.
#[derive(Clone)]
pub struct AppState {
    pub token: Arc<String>,
    pub data_dir: PathBuf,
    pub version: &'static str,
    pub db: SqliteStore,
    pub runtime: Arc<HybridRuntimeStore>,
    pub secrets: Arc<dyn SecretStore>,
    pub mcp: Arc<McpManager>,
    pub agent: Arc<AgentRunner>,
    pub oauth_flows: Arc<DashMap<String, OAuthFlowRecord>>,
    pub workflow_rt: Arc<WorkflowRuntime>,
}

impl AppState {
    /// Initializes persistent SQLite, OS keyring, Redis (with memory fallback), MCP, and AgentRunner.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot be opened or migrated.
    pub async fn initialize(token: String, data_dir: PathBuf) -> Result<Self> {
        let db_path = data_dir.join("data.db");
        let db = SqliteStore::open(&db_path)
            .await
            .with_context(|| format!("opening SQLite at {}", db_path.display()))?;
        let settings = db.load_settings().await.unwrap_or_default();
        let runtime = Arc::new(
            HybridRuntimeStore::connect(&settings.redis_url, settings.redis_enabled).await,
        );
        let secrets: Arc<dyn SecretStore> = Arc::new(KeyringSecretStore::new());
        let mcp = McpManager::new();
        let skill_reader: gda_tools::SkillReaderFn = Arc::new(gda_skills::load_skill_body_by_name);
        let dispatcher: Arc<dyn ToolDispatcher> =
            WorkbenchToolDispatcher::new(Some(skill_reader), Arc::clone(&mcp));
        let agent = AgentRunner::new(
            db.clone(),
            Arc::clone(&runtime),
            Arc::clone(&secrets),
            dispatcher,
        );

        // Background auto-connect enabled MCP servers so startup stays instant
        let db_clone = db.clone();
        let mcp_clone = Arc::clone(&mcp);
        tokio::spawn(async move {
            if let Ok(servers) = db_clone.list_mcp_servers(None).await {
                for srv in servers {
                    if srv.enabled {
                        let _ = mcp_clone.connect_server(&srv).await;
                    }
                }
            }
        });

        Ok(Self {
            token: Arc::new(token),
            data_dir,
            version: env!("CARGO_PKG_VERSION"),
            db,
            runtime,
            secrets,
            mcp,
            agent,
            oauth_flows: Arc::new(DashMap::new()),
            workflow_rt: WorkflowRuntime::new(),
        })
    }

    /// Creates an isolated in-memory state for automated integration tests.
    ///
    /// # Errors
    /// Returns an error if in-memory SQLite initialization fails.
    pub async fn for_testing(token: String) -> Result<Self> {
        let db = SqliteStore::open_in_memory().await?;
        let runtime = Arc::new(HybridRuntimeStore::memory_only());
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let mcp = McpManager::new();
        let skill_reader: gda_tools::SkillReaderFn = Arc::new(gda_skills::load_skill_body_by_name);
        let dispatcher: Arc<dyn ToolDispatcher> =
            WorkbenchToolDispatcher::new(Some(skill_reader), Arc::clone(&mcp));
        let agent = AgentRunner::new(
            db.clone(),
            Arc::clone(&runtime),
            Arc::clone(&secrets),
            dispatcher,
        );
        Ok(Self {
            token: Arc::new(token),
            data_dir: PathBuf::from(".test-data"),
            version: env!("CARGO_PKG_VERSION"),
            db,
            runtime,
            secrets,
            mcp,
            agent,
            oauth_flows: Arc::new(DashMap::new()),
            workflow_rt: WorkflowRuntime::new(),
        })
    }
}

/// Converts a domain [`GdaError`] into a structured HTTP JSON response.
#[must_use]
pub fn error_response(err: GdaError) -> Response {
    let status = match &err {
        GdaError::NotFound(_) => StatusCode::NOT_FOUND,
        GdaError::InvalidInput(_) => StatusCode::BAD_REQUEST,
        GdaError::PermissionDenied(_) => StatusCode::FORBIDDEN,
        GdaError::Conflict(_) => StatusCode::CONFLICT,
        GdaError::Cancelled(_) => StatusCode::REQUEST_TIMEOUT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    let body = serde_json::json!({ "error": err.to_string() }).to_string();
    Response::builder()
        .status(status)
        .content_type("application/json")
        .body(body)
        .into_response()
}
