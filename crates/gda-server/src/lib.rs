//! Embedded `poem` local HTTP / SSE / WebSocket server for GameDev Agent.

pub mod auth;
pub mod dispatcher;
pub mod routes;
pub mod state;
pub mod workflow_engine;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use poem::http::{HeaderName, HeaderValue, Method};
use poem::listener::{Acceptor, Listener, TcpListener};
use poem::middleware::Cors;
use poem::{Endpoint, EndpointExt, Response, Route, Server, get, post};
use tokio::sync::oneshot;
use tracing::{info, warn};

pub use auth::{AuthMiddleware, generate_session_token, is_allowed_origin};
pub use state::AppState;

/// Configuration for launching the embedded `poem` backend server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Port to bind on `127.0.0.1` (`0` selects an ephemeral OS-assigned port).
    pub port: u16,
    /// Optional fixed session token; when `None`, a fresh 256-bit random token is generated.
    pub token: Option<String>,
    /// Application data directory (SQLite DB and logs).
    pub data_dir: PathBuf,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 0,
            token: None,
            data_dir: PathBuf::from(".gda-data"),
        }
    }
}

/// Handle to a running embedded `poem` server instance.
pub struct ServerHandle {
    pub base_url: String,
    pub port: u16,
    pub token: String,
    pub data_dir: PathBuf,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl ServerHandle {
    /// Requests a graceful server shutdown.
    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Builds the configured `poem` route tree with CORS, Auth, and State middleware.
pub fn build_app(state: AppState) -> impl Endpoint {
    let cors = Cors::new()
        .allow_origins_fn(is_allowed_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            HeaderName::from_static("authorization"),
            HeaderName::from_static("content-type"),
            HeaderName::from_static("last-event-id"),
        ])
        .expose_headers([HeaderName::from_static("content-type")])
        .max_age(600);

    let auth = AuthMiddleware {
        expected_token: Arc::clone(&state.token),
    };

    let api = Route::new()
        // System & Settings
        .at("/health", get(routes::system::health_handler))
        .at(
            "/settings",
            get(routes::system::get_settings).patch(routes::system::patch_settings),
        )
        .at("/system/redis/test", post(routes::system::test_redis))
        // BYOK Providers & Models
        .at(
            "/providers",
            get(routes::providers::list_providers).post(routes::providers::create_provider),
        )
        .at(
            "/providers/:id",
            poem::patch(routes::providers::update_provider)
                .delete(routes::providers::delete_provider),
        )
        .at(
            "/providers/:id/test",
            post(routes::providers::test_provider),
        )
        .at(
            "/providers/:id/sync-models",
            post(routes::providers::sync_provider_models),
        )
        // Subscription Login & OAuth Flows
        .at(
            "/providers/oauth/openrouter/start",
            post(routes::subscriptions::start_openrouter_oauth),
        )
        .at(
            "/providers/oauth/github/start",
            post(routes::subscriptions::start_github_device_flow),
        )
        .at(
            "/providers/oauth/github/poll/:flow_id",
            post(routes::subscriptions::poll_github_device_flow),
        )
        .at(
            "/providers/oauth/flows/:flow_id",
            get(routes::subscriptions::get_oauth_flow_status),
        )
        .at(
            "/providers/subscription/detect",
            post(routes::subscriptions::detect_local_subscription),
        )
        .at(
            "/providers/subscription/import",
            post(routes::subscriptions::import_subscription),
        )
        .at(
            "/models",
            get(routes::providers::list_models).post(routes::providers::create_model),
        )
        .at(
            "/models/:id",
            poem::patch(routes::providers::update_model).delete(routes::providers::delete_model),
        )
        // Projects
        .at(
            "/projects",
            get(routes::projects::list_projects).post(routes::projects::create_project),
        )
        .at(
            "/projects/:id",
            poem::patch(routes::projects::update_project).delete(routes::projects::delete_project),
        )
        // Sessions & Branches
        .at(
            "/sessions",
            get(routes::sessions::list_sessions).post(routes::sessions::create_session),
        )
        .at(
            "/sessions/batch-delete",
            post(routes::sessions::batch_delete_sessions),
        )
        .at(
            "/sessions/:id",
            get(routes::sessions::get_session_detail)
                .patch(routes::sessions::update_session)
                .delete(routes::sessions::delete_session),
        )
        .at(
            "/sessions/:id/branch",
            post(routes::sessions::branch_session),
        )
        .at(
            "/sessions/:id/compact",
            post(routes::sessions::compact_session),
        )
        // Agent Runs, SSE & Approvals
        .at("/sessions/:id/runs", post(routes::runs::start_run))
        .at("/runs/:run_id/events", get(routes::runs::stream_run_events))
        .at("/runs/:run_id/cancel", post(routes::runs::cancel_run))
        .at(
            "/approvals/:approval_id",
            post(routes::runs::submit_approval),
        )
        // WorkPanel (Files, Git Diff Review, ConPTY Terminal WebSocket)
        .at(
            "/projects/:id/files",
            get(routes::workpanel::list_project_files),
        )
        .at(
            "/projects/:id/files-flat",
            get(routes::workpanel::list_project_files_flat),
        )
        .at(
            "/projects/:id/file-content",
            get(routes::workpanel::get_project_file_content),
        )
        .at(
            "/projects/:id/git/diff",
            get(routes::workpanel::get_project_git_diff),
        )
        .at("/ws/terminal", get(routes::workpanel::terminal_ws))
        // Skills Management
        .at("/skills", get(routes::skills::list_skills))
        .at("/skills/reload", post(routes::skills::reload_skills))
        .at("/skills/content", get(routes::skills::get_skill_content))
        .at(
            "/skills/external",
            get(routes::skills::list_external_skills),
        )
        .at("/skills/import", post(routes::skills::import_skills))
        .at(
            "/skills/:skill_key",
            poem::patch(routes::skills::patch_skill_state),
        )
        // MCP Servers & Game Engine Presets
        .at("/mcp/presets", get(routes::mcp::list_mcp_presets))
        .at(
            "/mcp/servers",
            get(routes::mcp::list_mcp_servers).post(routes::mcp::create_mcp_server),
        )
        .at(
            "/mcp/servers/:id",
            poem::patch(routes::mcp::update_mcp_server).delete(routes::mcp::delete_mcp_server),
        )
        .at(
            "/mcp/servers/:id/reconnect",
            post(routes::mcp::reconnect_mcp_server),
        )
        .at(
            "/mcp/servers/:id/tools",
            get(routes::mcp::list_mcp_server_tools),
        )
        .at("/mcp/import", post(routes::mcp::import_mcp_servers))
        // v2 Intelligent Bots (SOUL/MEMORY, 6-state Items, Triggers, Runs)
        .at(
            "/bots",
            get(routes::bots::list_bots).post(routes::bots::create_bot),
        )
        .at("/bots/items", get(routes::bots::list_bot_items))
        .at(
            "/bots/items/:item_id",
            poem::patch(routes::bots::update_bot_item).delete(routes::bots::delete_bot_item),
        )
        .at(
            "/bots/items/:item_id/respond",
            post(routes::bots::respond_bot_item),
        )
        .at(
            "/bots/triggers/:trigger_id",
            poem::patch(routes::bots::update_bot_trigger).delete(routes::bots::delete_bot_trigger),
        )
        .at(
            "/bots/:id",
            poem::patch(routes::bots::update_bot).delete(routes::bots::delete_bot),
        )
        .at(
            "/bots/:id/home",
            get(routes::bots::get_bot_home).put(routes::bots::save_bot_home),
        )
        .at("/bots/:id/memory", post(routes::bots::append_bot_memory))
        .at("/bots/:id/items", post(routes::bots::create_bot_item))
        .at(
            "/bots/:id/triggers",
            get(routes::bots::list_bot_triggers).post(routes::bots::create_bot_trigger),
        )
        .at("/bots/:id/wake", post(routes::bots::wake_bot))
        .at("/bots/:id/runs", get(routes::bots::list_bot_runs))
        // v2 Visual Workflow Canvas (ComfyUI-style DAG)
        .at(
            "/workflows",
            get(routes::workflows::list_workflows).post(routes::workflows::create_workflow),
        )
        .at(
            "/workflows/:id",
            get(routes::workflows::get_workflow)
                .patch(routes::workflows::update_workflow)
                .delete(routes::workflows::delete_workflow),
        )
        .at(
            "/workflows/:id/runs",
            get(routes::workflows::list_workflow_runs)
                .post(routes::workflows::trigger_workflow_run),
        )
        .at(
            "/workflow-runs/:run_id",
            get(routes::workflows::get_workflow_run),
        )
        .at(
            "/workflow-runs/:run_id/events",
            get(routes::workflows::stream_workflow_events),
        )
        .at(
            "/workflow-runs/:run_id/cancel",
            post(routes::workflows::cancel_workflow_run),
        )
        .at(
            "/workflow-runs/:run_id/approve",
            post(routes::workflows::approve_workflow_node),
        );

    Route::new()
        .nest("/api/v1", api)
        .with(auth)
        .with(cors)
        .data(state)
        .after(|res: poem::Result<Response>| async move {
            let mut resp = res?;
            resp.headers_mut().insert(
                HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            );
            Ok(resp)
        })
}

/// Starts the embedded `poem` server bound exclusively to `127.0.0.1`.
///
/// # Errors
/// Returns an error if storage initialization or binding the local TCP listener fails.
pub async fn start_server(config: ServerConfig) -> Result<ServerHandle> {
    let token = config.token.unwrap_or_else(generate_session_token);
    let state = AppState::initialize(token.clone(), config.data_dir.clone()).await?;
    routes::bots::spawn_bot_scheduler(state.clone());

    let addr = SocketAddr::from(([127, 0, 0, 1], config.port));
    let acceptor = TcpListener::bind(addr)
        .into_acceptor()
        .await
        .with_context(|| format!("binding poem listener on {addr}"))?;

    let local_addr = acceptor
        .local_addr()
        .into_iter()
        .next()
        .and_then(|a| a.as_socket_addr().copied())
        .context("resolving bound socket address")?;

    let app = build_app(state);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let server = Server::new_with_acceptor(acceptor);
        let result = server
            .run_with_graceful_shutdown(
                app,
                async move {
                    let _ = shutdown_rx.await;
                },
                None,
            )
            .await;
        if let Err(err) = result {
            warn!(error = %err, "embedded poem server exited with error");
        }
    });

    let base_url = format!("http://127.0.0.1:{}", local_addr.port());
    info!(base_url = %base_url, "embedded poem server listening");

    Ok(ServerHandle {
        base_url,
        port: local_addr.port(),
        token,
        data_dir: config.data_dir,
        shutdown_tx: Some(shutdown_tx),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use poem::http::StatusCode;
    use poem::test::TestClient;

    #[tokio::test]
    async fn health_and_byok_provider_keyring_flow() {
        let state = AppState::for_testing("secret-token-123".to_owned())
            .await
            .unwrap();
        let cli = TestClient::new(build_app(state));

        // Missing token -> 401
        let resp = cli.get("/api/v1/health").send().await;
        resp.assert_status(StatusCode::UNAUTHORIZED);

        // Bad origin -> 403
        let resp = cli
            .get("/api/v1/health")
            .header("Origin", "https://evil.example.com")
            .header("Authorization", "Bearer secret-token-123")
            .send()
            .await;
        resp.assert_status(StatusCode::FORBIDDEN);

        // Valid token -> 200 & sqlite ok
        let resp = cli
            .get("/api/v1/health")
            .header("Origin", "http://tauri.localhost")
            .header("Authorization", "Bearer secret-token-123")
            .send()
            .await;
        resp.assert_status_is_ok();
        let body: serde_json::Value = resp.json().await.value().deserialize();
        assert_eq!(body["sqlite"], "ok");

        // Create BYOK provider with API key -> returned masked, never plaintext
        let resp = cli
            .post("/api/v1/providers")
            .header("Authorization", "Bearer secret-token-123")
            .body_json(&serde_json::json!({
                "name": "Custom Relay",
                "kind": "openai_compatible",
                "baseUrl": "https://relay.example.com/v1",
                "apiKey": "sk-secret1234567890abcd"
            }))
            .send()
            .await;
        resp.assert_status(StatusCode::CREATED);
        let created: serde_json::Value = resp.json().await.value().deserialize();
        assert_eq!(created["hasApiKey"], true);
        assert_eq!(created["apiKeyMasked"], "sk-****abcd");

        // Import subscription token -> stored encrypted & returned masked
        let resp = cli
            .post("/api/v1/providers/subscription/import")
            .header("Authorization", "Bearer secret-token-123")
            .body_json(&serde_json::json!({
                "serviceId": "kimi_sub",
                "name": "Kimi Code（订阅制）",
                "kind": "openai_compatible",
                "baseUrl": "https://api.kimi.com/coding/v1",
                "useDetected": false,
                "manualToken": "sk-kimi-sub-9876543210wxyz"
            }))
            .send()
            .await;
        resp.assert_status(StatusCode::CREATED);
        let sub_created: serde_json::Value = resp.json().await.value().deserialize();
        assert_eq!(sub_created["hasApiKey"], true);
        assert_eq!(sub_created["apiKeyMasked"], "sk-****wxyz");
    }

    #[tokio::test]
    async fn end_to_end_projects_workpanel_skills_and_mcp_routes() {
        let token = "e2e-token-999";
        let auth = format!("Bearer {token}");
        let state = AppState::for_testing(token.to_owned()).await.unwrap();
        let cli = TestClient::new(build_app(state));

        // Create temporary Unity-like workspace
        let tmp = std::env::temp_dir().join(format!("gda-e2e-unity-{}", gda_core::new_id()));
        std::fs::create_dir_all(tmp.join("ProjectSettings")).unwrap();
        std::fs::create_dir_all(tmp.join("Library")).unwrap();
        std::fs::create_dir_all(tmp.join("Assets/Scripts")).unwrap();
        std::fs::write(
            tmp.join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 6000.0.23f1\n",
        )
        .unwrap();
        std::fs::write(tmp.join("Library/huge_cache.bin"), "ignored").unwrap();
        std::fs::write(
            tmp.join("Assets/Scripts/Player.cs"),
            "public class Player {}\n",
        )
        .unwrap();

        // Register project -> auto-detects Unity
        let resp = cli
            .post("/api/v1/projects")
            .header("Authorization", &auth)
            .body_json(&serde_json::json!({
                "rootPath": tmp.to_string_lossy()
            }))
            .send()
            .await;
        resp.assert_status(StatusCode::CREATED);
        let proj: serde_json::Value = resp.json().await.value().deserialize();
        assert_eq!(proj["engineHint"], "unity");
        let pid = proj["id"].as_str().unwrap().to_owned();

        // WorkPanel file tree ignores Library/
        let resp = cli
            .get(format!("/api/v1/projects/{pid}/files"))
            .header("Authorization", &auth)
            .send()
            .await;
        resp.assert_status_is_ok();
        let files: Vec<serde_json::Value> = resp.json().await.value().deserialize();
        assert!(files.iter().any(|f| f["name"] == "Assets"));
        assert!(!files.iter().any(|f| f["name"] == "Library"));

        // WorkPanel blocks path traversal escape
        let resp = cli
            .get(format!("/api/v1/projects/{pid}/file-content"))
            .query("path", &"../../Windows/win.ini")
            .header("Authorization", &auth)
            .send()
            .await;
        resp.assert_status(StatusCode::FORBIDDEN);

        // Skills discovery returns built-in skills + user skills
        let resp = cli
            .get(format!("/api/v1/skills?projectId={pid}"))
            .header("Authorization", &auth)
            .send()
            .await;
        resp.assert_status_is_ok();
        let skills: Vec<serde_json::Value> = resp.json().await.value().deserialize();
        assert!(skills.iter().any(|s| s["name"] == "gamedev-triage"));

        // MCP presets endpoint returns Unity / Blender / Unreal
        let resp = cli
            .get("/api/v1/mcp/presets")
            .header("Authorization", &auth)
            .send()
            .await;
        resp.assert_status_is_ok();
        let presets: Vec<serde_json::Value> = resp.json().await.value().deserialize();
        assert!(presets.len() >= 3);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
