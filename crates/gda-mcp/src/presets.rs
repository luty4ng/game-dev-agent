//! Built-in game engine MCP presets (Unity / Blender / Unreal) and external config importer.

use gda_core::{GdaError, McpScope, McpServerConfig, McpTransport, Result, new_id, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Template preset displayed in Settings -> MCP Servers for one-click game engine setup.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpPresetTemplate {
    pub id: &'static str,
    pub display_name: &'static str,
    pub preset_tag: &'static str,
    pub description: &'static str,
    pub default_name: &'static str,
    pub transport: McpTransport,
    pub config_json: Value,
}

/// Returns built-in game engine MCP server presets.
#[must_use]
pub fn builtin_mcp_presets() -> Vec<McpPresetTemplate> {
    vec![
        McpPresetTemplate {
            id: "unity-mcp-http",
            display_name: "Unity MCP (Streamable HTTP)",
            preset_tag: "unity",
            description: "连接本地 Unity Editor MCP Bridge（默认端口 8080/mcp），支持场景层级、组件、脚本与运行控制。",
            default_name: "unity",
            transport: McpTransport::StreamableHttp,
            config_json: json!({
                "url": "http://127.0.0.1:8080/mcp",
                "headers": {}
            }),
        },
        McpPresetTemplate {
            id: "blender-mcp-stdio",
            display_name: "Blender MCP (uvx stdio)",
            preset_tag: "blender",
            description: "通过 uvx 启动 blender-mcp 连接本地 Blender Socket 插件，支持 3D 资产建模、材质与视口渲染。",
            default_name: "blender",
            transport: McpTransport::Stdio,
            config_json: json!({
                "command": "uvx",
                "args": ["blender-mcp"],
                "env": {
                    "BLENDER_HOST": "127.0.0.1",
                    "BLENDER_PORT": "9876"
                }
            }),
        },
        McpPresetTemplate {
            id: "unreal-mcp-stdio",
            display_name: "Unreal Engine MCP (stdio / bridge)",
            preset_tag: "unreal",
            description: "连接本地 Unreal Editor Python / MCP Bridge，支持 Actor 查询、蓝图与关卡编辑。",
            default_name: "unreal",
            transport: McpTransport::Stdio,
            config_json: json!({
                "command": "uvx",
                "args": ["unreal-mcp"],
                "env": {
                    "UNREAL_HOST": "127.0.0.1",
                    "UNREAL_PORT": "55557"
                }
            }),
        },
    ]
}

/// Parses Claude Desktop / Cursor / Antigravity `mcpServers` JSON into [`McpServerConfig`] entries.
///
/// # Errors
/// Returns [`GdaError::InvalidInput`] if JSON is malformed or missing server entries.
pub fn parse_external_mcp_json(
    raw_json: &str,
    scope: McpScope,
    project_id: Option<String>,
) -> Result<Vec<McpServerConfig>> {
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|e| GdaError::InvalidInput(format!("invalid MCP JSON: {e}")))?;

    let servers_obj = val
        .get("mcpServers")
        .or_else(|| val.get("mcp_servers"))
        .and_then(Value::as_object)
        .or_else(|| val.as_object())
        .ok_or_else(|| {
            GdaError::InvalidInput("expected JSON object containing 'mcpServers'".to_owned())
        })?;

    let now = now_ms();
    let mut out = Vec::new();
    for (name, cfg) in servers_obj {
        let Some(obj) = cfg.as_object() else {
            continue;
        };
        let (transport, config_json) = if let Some(url) = obj
            .get("url")
            .or_else(|| obj.get("serverUrl"))
            .and_then(Value::as_str)
        {
            let headers = obj
                .get("headers")
                .cloned()
                .unwrap_or_else(|| Value::Object(Default::default()));
            (
                McpTransport::StreamableHttp,
                json!({ "url": url, "headers": headers }),
            )
        } else if let Some(command) = obj.get("command").and_then(Value::as_str) {
            let args = obj
                .get("args")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new()));
            let env = obj
                .get("env")
                .cloned()
                .unwrap_or_else(|| Value::Object(Default::default()));
            let cwd = obj.get("cwd").cloned();
            let mut body = json!({
                "command": command,
                "args": args,
                "env": env,
            });
            if let Some(c) = cwd {
                body["cwd"] = c;
            }
            (McpTransport::Stdio, body)
        } else {
            continue;
        };

        let lower = name.to_ascii_lowercase();
        let preset_tag = if lower.contains("unity") {
            Some("unity".to_owned())
        } else if lower.contains("blender") {
            Some("blender".to_owned())
        } else if lower.contains("unreal") {
            Some("unreal".to_owned())
        } else {
            Some("custom".to_owned())
        };

        out.push(McpServerConfig {
            id: new_id(),
            scope,
            project_id: project_id.clone(),
            name: name.clone(),
            transport,
            config_json,
            preset_tag,
            enabled: true,
            auto_approve: Vec::new(),
            created_at: now,
            updated_at: now,
        });
    }

    if out.is_empty() {
        return Err(GdaError::InvalidInput(
            "no valid MCP server entries found in JSON".to_owned(),
        ));
    }
    Ok(out)
}
