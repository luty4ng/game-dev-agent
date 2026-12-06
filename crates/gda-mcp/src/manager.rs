//! `rmcp`-based MCP client manager supporting `stdio` and `Streamable HTTP / SSE`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use dashmap::DashMap;
use gda_core::{GdaError, McpScope, McpServerConfig, McpTransport, Result};
use rmcp::model::{CallToolRequestParams, JsonObject};
use rmcp::service::{RoleClient, RunningService, ServiceExt};
use rmcp::transport::TokioChildProcess;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;
use tracing::{info, warn};

const MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const MCP_CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Summary of a discovered MCP tool exposed to the UI and Agent Loop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredMcpTool {
    pub server_id: String,
    pub server_name: String,
    pub raw_name: String,
    pub namespaced_name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only_hint: bool,
    pub auto_approved: bool,
}

/// Runtime status snapshot for a single configured MCP server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerRuntime {
    pub connected: bool,
    pub last_error: Option<String>,
    pub tools: Vec<DiscoveredMcpTool>,
}

struct ConnectedClient {
    config: McpServerConfig,
    service: Arc<RunningService<RoleClient, ()>>,
    tools: Vec<DiscoveredMcpTool>,
}

/// Manages multiple live MCP client connections and tool namespace routing.
#[derive(Default)]
pub struct McpManager {
    clients: DashMap<String, ConnectedClient>,
    errors: DashMap<String, String>,
    /// Bidirectional lookup: `mcp__<server>__<tool>` -> `(server_id, server_name, raw_tool_name)`.
    tool_routes: DashMap<String, (String, String, String, bool, bool)>,
}

impl McpManager {
    /// Creates an empty MCP manager.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Sanitizes and namespaces an MCP tool name to match OpenAI function-name rules `[a-zA-Z0-9_-]{1,64}`.
    #[must_use]
    pub fn sanitize_namespaced_name(server_name: &str, tool_name: &str) -> String {
        let clean = |s: &str| -> String {
            s.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect()
        };
        let combined = format!("mcp__{}__{}", clean(server_name), clean(tool_name));
        if combined.len() <= 64 {
            return combined;
        }
        // Truncate deterministically while keeping a 6-char hash suffix to avoid collisions
        let mut hash: u32 = 2_166_136_261;
        for b in combined.as_bytes() {
            hash ^= u32::from(*b);
            hash = hash.wrapping_mul(16_777_619);
        }
        let prefix: String = combined.chars().take(55).collect();
        format!("{prefix}_{:08x}", hash)
    }

    /// Connects (or reconnects) a configured MCP server and discovers its tools.
    pub async fn connect_server(&self, cfg: &McpServerConfig) -> McpServerRuntime {
        self.disconnect_server(&cfg.id).await;
        if !cfg.enabled {
            self.errors.remove(&cfg.id);
            return McpServerRuntime {
                connected: false,
                last_error: None,
                tools: Vec::new(),
            };
        }

        match self.establish_connection(cfg).await {
            Ok((service, tools)) => {
                for t in &tools {
                    self.tool_routes.insert(
                        t.namespaced_name.clone(),
                        (
                            t.server_id.clone(),
                            t.server_name.clone(),
                            t.raw_name.clone(),
                            t.read_only_hint,
                            t.auto_approved,
                        ),
                    );
                }
                self.errors.remove(&cfg.id);
                info!(
                    server = %cfg.name,
                    tools = tools.len(),
                    "connected to MCP server"
                );
                self.clients.insert(
                    cfg.id.clone(),
                    ConnectedClient {
                        config: cfg.clone(),
                        service,
                        tools: tools.clone(),
                    },
                );
                McpServerRuntime {
                    connected: true,
                    last_error: None,
                    tools,
                }
            }
            Err(err) => {
                let msg = err.to_string();
                warn!(server = %cfg.name, error = %msg, "failed to connect MCP server");
                self.errors.insert(cfg.id.clone(), msg.clone());
                McpServerRuntime {
                    connected: false,
                    last_error: Some(msg),
                    tools: Vec::new(),
                }
            }
        }
    }

    /// Disconnects a server and removes its routes.
    pub async fn disconnect_server(&self, server_id: &str) {
        if let Some((_, client)) = self.clients.remove(server_id) {
            for t in &client.tools {
                self.tool_routes.remove(&t.namespaced_name);
            }
            drop(client.service);
        }
    }

    /// Returns the runtime status snapshot for `server_id`.
    #[must_use]
    pub fn status_of(&self, server_id: &str) -> McpServerRuntime {
        if let Some(c) = self.clients.get(server_id) {
            return McpServerRuntime {
                connected: true,
                last_error: None,
                tools: c.tools.clone(),
            };
        }
        McpServerRuntime {
            connected: false,
            last_error: self.errors.get(server_id).map(|e| e.clone()),
            tools: Vec::new(),
        }
    }

    /// Lists all active MCP tools visible to `project_id` (Global + matching Project scope).
    #[must_use]
    pub fn list_active_tools(&self, project_id: Option<&str>) -> Vec<DiscoveredMcpTool> {
        let mut out = Vec::new();
        for entry in &self.clients {
            let cfg = &entry.value().config;
            let visible = match cfg.scope {
                McpScope::Global => true,
                McpScope::Project => cfg.project_id.as_deref() == project_id,
            };
            if visible {
                out.extend(entry.value().tools.clone());
            }
        }
        out.sort_by(|a, b| a.namespaced_name.cmp(&b.namespaced_name));
        out
    }

    /// Resolves route metadata for a namespaced MCP tool call.
    #[must_use]
    pub fn resolve_route(
        &self,
        namespaced_name: &str,
    ) -> Option<(String, String, String, bool, bool)> {
        self.tool_routes.get(namespaced_name).map(|v| v.clone())
    }

    /// Executes an MCP tool call by its sanitized namespaced name.
    ///
    /// # Errors
    /// Returns [`GdaError::Mcp`] if the server is disconnected or the RPC fails.
    pub async fn call_tool(&self, namespaced_name: &str, args: &Value) -> Result<(bool, String)> {
        let (server_id, _server_name, raw_name, _, _) = self
            .resolve_route(namespaced_name)
            .ok_or_else(|| GdaError::Mcp(format!("MCP tool '{namespaced_name}' not found")))?;

        let service = self
            .clients
            .get(&server_id)
            .map(|c| Arc::clone(&c.service))
            .ok_or_else(|| GdaError::Mcp(format!("MCP server '{server_id}' not connected")))?;

        let mut params = CallToolRequestParams::new(raw_name.clone());
        if let Some(obj) = args.as_object() {
            let json_obj: JsonObject = obj.clone();
            params = params.with_arguments(json_obj);
        }

        let res = tokio::time::timeout(MCP_CALL_TIMEOUT, service.peer().call_tool(params))
            .await
            .map_err(|_| GdaError::Mcp(format!("MCP tool '{raw_name}' timed out")))?
            .map_err(|e| GdaError::Mcp(format!("MCP call '{raw_name}' failed: {e}")))?;

        let is_err = res.is_error.unwrap_or(false);
        let mut parts = Vec::new();
        for block in &res.content {
            if let Ok(val) = serde_json::to_value(block) {
                if let Some(text) = val.get("text").and_then(Value::as_str) {
                    parts.push(text.to_owned());
                } else {
                    parts.push(val.to_string());
                }
            }
        }
        if let Some(sc) = &res.structured_content {
            parts.push(sc.to_string());
        }
        let output = if parts.is_empty() {
            "(empty MCP tool result)".to_owned()
        } else {
            parts.join("\n")
        };

        Ok((!is_err, output))
    }

    async fn establish_connection(
        &self,
        cfg: &McpServerConfig,
    ) -> Result<(Arc<RunningService<RoleClient, ()>>, Vec<DiscoveredMcpTool>)> {
        let service: RunningService<RoleClient, ()> = match cfg.transport {
            McpTransport::Stdio => {
                let cmd = build_stdio_command(&cfg.config_json)?;
                let transport = TokioChildProcess::new(cmd)
                    .map_err(|e| GdaError::Mcp(format!("spawning stdio MCP: {e}")))?;
                tokio::time::timeout(MCP_CONNECT_TIMEOUT, ().serve(transport))
                    .await
                    .map_err(|_| GdaError::Mcp("MCP stdio initialize timed out".to_owned()))?
                    .map_err(|e| GdaError::Mcp(format!("MCP stdio handshake failed: {e}")))?
            }
            McpTransport::StreamableHttp | McpTransport::Sse => {
                let url = cfg
                    .config_json
                    .get("url")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        GdaError::InvalidInput("HTTP MCP config requires 'url'".to_owned())
                    })?;

                let mut transport_cfg = StreamableHttpClientTransportConfig::with_uri(url);
                if let Some(headers) = cfg.config_json.get("headers").and_then(Value::as_object) {
                    let mut custom = HashMap::new();
                    for (k, v) in headers {
                        if let Some(vs) = v.as_str() {
                            if k.eq_ignore_ascii_case("authorization") {
                                transport_cfg.auth_header =
                                    Some(vs.trim_start_matches("Bearer ").to_owned());
                            } else if let (Ok(hn), Ok(hv)) = (
                                rmcp::transport::streamable_http_client::SseError::from_header_name(
                                    k,
                                ),
                                hv_parse(vs),
                            ) {
                                custom.insert(hn, hv);
                            }
                        }
                    }
                    transport_cfg.custom_headers = custom;
                }

                let http_client = reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .build()
                    .map_err(|e| GdaError::Mcp(format!("reqwest client error: {e}")))?;

                let transport =
                    StreamableHttpClientTransport::with_client(http_client, transport_cfg);
                tokio::time::timeout(MCP_CONNECT_TIMEOUT, ().serve(transport))
                    .await
                    .map_err(|_| GdaError::Mcp("MCP HTTP initialize timed out".to_owned()))?
                    .map_err(|e| GdaError::Mcp(format!("MCP HTTP handshake failed: {e}")))?
            }
        };

        let raw_tools = tokio::time::timeout(MCP_CONNECT_TIMEOUT, service.peer().list_all_tools())
            .await
            .map_err(|_| GdaError::Mcp("MCP tools/list timed out".to_owned()))?
            .map_err(|e| GdaError::Mcp(format!("MCP tools/list failed: {e}")))?;

        let mut discovered = Vec::with_capacity(raw_tools.len());
        for t in raw_tools {
            let raw_name = t.name.to_string();
            let namespaced = Self::sanitize_namespaced_name(&cfg.name, &raw_name);
            let schema_val = serde_json::to_value(t.input_schema.as_ref())
                .unwrap_or_else(|_| serde_json::json!({ "type": "object", "properties": {} }));
            let read_only_hint = t
                .annotations
                .as_ref()
                .and_then(|a| a.read_only_hint)
                .unwrap_or(false);
            let auto_approved = cfg.auto_approve.iter().any(|a| a == &raw_name || a == "*");

            discovered.push(DiscoveredMcpTool {
                server_id: cfg.id.clone(),
                server_name: cfg.name.clone(),
                raw_name,
                namespaced_name: namespaced,
                description: t.description.map(|d| d.to_string()).unwrap_or_default(),
                input_schema: schema_val,
                read_only_hint,
                auto_approved,
            });
        }

        Ok((Arc::new(service), discovered))
    }
}

fn hv_parse(v: &str) -> std::result::Result<reqwest::header::HeaderValue, ()> {
    reqwest::header::HeaderValue::from_str(v).map_err(|_| ())
}

trait HeaderNameHelper {
    fn from_header_name(k: &str) -> std::result::Result<reqwest::header::HeaderName, ()>;
}

impl HeaderNameHelper for rmcp::transport::streamable_http_client::SseError {
    fn from_header_name(k: &str) -> std::result::Result<reqwest::header::HeaderName, ()> {
        reqwest::header::HeaderName::from_bytes(k.trim().as_bytes()).map_err(|_| ())
    }
}

fn build_stdio_command(cfg: &Value) -> Result<Command> {
    let command = cfg
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GdaError::InvalidInput("stdio MCP config requires 'command'".to_owned()))?;

    let args: Vec<String> = cfg
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    // On Windows, `npx` / `npm` / `pnpm` are `.cmd` shims that require `cmd.exe /C` unless explicit .exe
    let mut cmd = if cfg!(windows)
        && matches!(
            command.to_ascii_lowercase().as_str(),
            "npx" | "npm" | "pnpm" | "yarn"
        ) {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(command);
        for a in &args {
            c.arg(a);
        }
        c
    } else {
        let mut c = Command::new(command);
        for a in &args {
            c.arg(a);
        }
        c
    };

    if let Some(cwd) = cfg
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        cmd.current_dir(cwd);
    }

    cmd.env("PYTHONUTF8", "1");
    if let Some(env_map) = cfg.get("env").and_then(Value::as_object) {
        for (k, v) in env_map {
            if let Some(vs) = v.as_str() {
                cmd.env(k, vs);
            }
        }
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gda_core::{new_id, now_ms};
    use serde_json::json;

    #[test]
    fn sanitize_tool_name_enforces_openai_constraints() {
        let clean = McpManager::sanitize_namespaced_name("unity.editor", "scene/get objects");
        assert_eq!(clean, "mcp__unity_editor__scene_get_objects");
        assert!(clean.len() <= 64);

        let long_name = McpManager::sanitize_namespaced_name(
            "very_long_game_engine_server_name",
            "extremely_verbose_tool_identifier_exceeding_sixty_four_characters",
        );
        assert!(long_name.len() <= 64);
    }

    #[tokio::test]
    async fn real_stdio_mcp_handshake_discover_and_call_tool() {
        // Real end-to-end stdio MCP server in inline Python proving rmcp client works on Windows
        let py_server = r#"
import sys, json
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": msg.get("params", {}).get("protocolVersion", "2025-03-26"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "mock-unity-mcp", "version": "0.1.0"}
            }
        }
        print(json.dumps(resp), flush=True)
    elif method == "tools/list":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "tools": [{
                    "name": "ping_scene",
                    "description": "Returns active Unity scene name",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"scene": {"type": "string"}},
                        "required": ["scene"]
                    }
                }]
            }
        }
        print(json.dumps(resp), flush=True)
    elif method == "tools/call":
        scene = msg.get("params", {}).get("arguments", {}).get("scene", "Main")
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "content": [{"type": "text", "text": f"Scene {scene} active with 42 GameObjects"}]
            }
        }
        print(json.dumps(resp), flush=True)
"#;

        let manager = McpManager::new();
        let cfg = McpServerConfig {
            id: new_id(),
            scope: McpScope::Global,
            project_id: None,
            name: "unity_test".to_owned(),
            transport: McpTransport::Stdio,
            config_json: json!({
                "command": "python",
                "args": ["-u", "-c", py_server]
            }),
            preset_tag: Some("unity".to_owned()),
            enabled: true,
            auto_approve: vec!["ping_scene".to_owned()],
            created_at: now_ms(),
            updated_at: now_ms(),
        };

        let status = manager.connect_server(&cfg).await;
        assert!(
            status.connected,
            "MCP connect failed: {:?}",
            status.last_error
        );
        assert_eq!(status.tools.len(), 1);
        assert_eq!(
            status.tools[0].namespaced_name,
            "mcp__unity_test__ping_scene"
        );

        let (ok, text) = manager
            .call_tool(
                "mcp__unity_test__ping_scene",
                &json!({ "scene": "DungeonLevel01" }),
            )
            .await
            .unwrap();
        assert!(ok);
        assert!(text.contains("DungeonLevel01 active with 42 GameObjects"));

        manager.disconnect_server(&cfg.id).await;
    }
}
