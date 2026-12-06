//! Domain entities mapped to SQLite tables and REST API payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Detected game engine hint for a project workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EngineHint {
    #[default]
    Generic,
    Unity,
    Unreal,
    Godot,
    Web,
}

impl EngineHint {
    /// Returns the canonical database string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Unity => "unity",
            Self::Unreal => "unreal",
            Self::Godot => "godot",
            Self::Web => "web",
        }
    }

    /// Parses a stored engine hint string, defaulting to `Generic`.
    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "unity" => Self::Unity,
            "unreal" => Self::Unreal,
            "godot" => Self::Godot,
            "web" => Self::Web,
            _ => Self::Generic,
        }
    }
}

/// Workspace project representing a local game repository or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub engine_hint: EngineHint,
    pub default_model_id: Option<String>,
    pub ignore_patterns: Vec<String>,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Three-tier permission policy aligned with PI-Desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    /// Prompt before edits, shell commands, and non-read-only MCP calls.
    #[default]
    Ask,
    /// Auto-allow workspace reads and edits; prompt on shell and destructive calls.
    AcceptEdits,
    /// Auto-allow everything except hard-blocked catastrophic commands.
    Auto,
}

impl PermissionMode {
    /// Returns the canonical database string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AcceptEdits => "accept_edits",
            Self::Auto => "auto",
        }
    }

    /// Parses a stored permission mode string, defaulting to `Ask`.
    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "accept_edits" => Self::AcceptEdits,
            "auto" => Self::Auto,
            _ => Self::Ask,
        }
    }
}

/// Runtime lifecycle status of a chat session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    #[default]
    Idle,
    Running,
    AwaitingApproval,
    Error,
}

impl SessionStatus {
    /// Returns the canonical database string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Error => "error",
        }
    }

    /// Parses a stored status string, defaulting to `Idle`.
    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "awaiting_approval" => Self::AwaitingApproval,
            "error" => Self::Error,
            _ => Self::Idle,
        }
    }
}

/// Chat session belonging to a project (or standalone when `project_id` is `None`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub project_id: Option<String>,
    pub parent_session_id: Option<String>,
    pub forked_from_msg_id: Option<String>,
    pub title: String,
    pub permission_mode: PermissionMode,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub status: SessionStatus,
    pub archived: bool,
    pub pinned: bool,
    pub context_tokens_used: i64,
    pub context_tokens_max: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Role of a persisted conversation message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
    Summary,
}

impl MessageRole {
    /// Returns the canonical database string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
            Self::Summary => "summary",
        }
    }

    /// Parses a stored role string.
    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "system" => Self::System,
            "assistant" => Self::Assistant,
            "tool" => Self::Tool,
            "summary" => Self::Summary,
            _ => Self::User,
        }
    }
}

/// Reference to a user-attached file, image, or code snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRef {
    pub kind: String,
    pub name: String,
    pub path: Option<String>,
    pub mime_type: Option<String>,
    pub data_url: Option<String>,
    pub text_snippet: Option<String>,
}

/// Structured content block stored inside a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    Image {
        #[serde(rename = "dataUrl")]
        data_url: String,
        #[serde(rename = "mimeType", skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    FileRef {
        path: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        snippet: Option<String>,
    },
    ToolUse {
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
        #[serde(rename = "callId")]
        call_id: String,
        source: ToolSource,
        #[serde(rename = "serverName", skip_serializing_if = "Option::is_none")]
        server_name: Option<String>,
        #[serde(rename = "toolName")]
        tool_name: String,
        arguments: Value,
    },
    ToolResult {
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
        #[serde(rename = "callId")]
        call_id: String,
        status: ToolExecStatus,
        output: String,
        #[serde(rename = "diffPatch", skip_serializing_if = "Option::is_none")]
        diff_patch: Option<String>,
    },
}

/// Token consumption metrics reported by an LLM response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    #[serde(default)]
    pub cached_tokens: i64,
}

/// Persisted message within a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub session_id: String,
    pub parent_msg_id: Option<String>,
    pub role: MessageRole,
    pub content: Vec<ContentBlock>,
    pub reasoning_text: Option<String>,
    pub usage: Option<TokenUsage>,
    pub is_compacted: bool,
    pub created_at: i64,
}

/// Origin of a tool (built-in workspace tool or external MCP server tool).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    Builtin,
    Mcp,
}

impl ToolSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Mcp => "mcp",
        }
    }

    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "mcp" => Self::Mcp,
            _ => Self::Builtin,
        }
    }
}

/// Execution lifecycle status of a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolExecStatus {
    PendingApproval,
    Approved,
    Rejected,
    Running,
    Succeeded,
    Failed,
}

impl ToolExecStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PendingApproval => "pending_approval",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "pending_approval" => Self::PendingApproval,
            "approved" => Self::Approved,
            "rejected" => Self::Rejected,
            "running" => Self::Running,
            "succeeded" => Self::Succeeded,
            _ => Self::Failed,
        }
    }
}

/// Persisted record of a tool invocation for review, diff auditing, and collapsible groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecution {
    pub id: String,
    pub session_id: String,
    pub message_id: String,
    pub tool_call_id: String,
    pub source: ToolSource,
    pub server_name: Option<String>,
    pub tool_name: String,
    pub arguments_json: String,
    pub status: ToolExecStatus,
    pub result_text: Option<String>,
    pub diff_patch: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

/// Supported provider protocol kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[default]
    OpenaiCompatible,
    OpenaiResponses,
    AnthropicReserved,
    GeminiReserved,
}

impl ProviderKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenaiCompatible => "openai_compatible",
            Self::OpenaiResponses => "openai_responses",
            Self::AnthropicReserved => "anthropic_reserved",
            Self::GeminiReserved => "gemini_reserved",
        }
    }

    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "openai_responses" => Self::OpenaiResponses,
            "anthropic_reserved" => Self::AnthropicReserved,
            "gemini_reserved" => Self::GeminiReserved,
            _ => Self::OpenaiCompatible,
        }
    }
}

/// BYOK provider configuration (never holds plaintext API keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key_ref: Option<String>,
    /// Masked display value such as `sk-****1234`, computed from keyring when loaded.
    #[serde(default)]
    pub api_key_masked: Option<String>,
    #[serde(default)]
    pub has_api_key: bool,
    pub extra_headers: BTreeMap<String, String>,
    pub enabled: bool,
    pub is_builtin: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// API mode used to invoke an OpenAI-compatible model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ApiMode {
    #[default]
    ChatCompletions,
    Responses,
}

impl ApiMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chat_completions",
            Self::Responses => "responses",
        }
    }

    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "responses" => Self::Responses,
            _ => Self::ChatCompletions,
        }
    }
}

/// Registered LLM model belonging to a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub id: String,
    pub provider_id: String,
    pub model_slug: String,
    pub display_name: String,
    pub api_mode: ApiMode,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_vision: bool,
    pub supports_tools: bool,
    pub supports_reasoning: bool,
    pub enabled: bool,
}

/// Configuration scope for MCP servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpScope {
    #[default]
    Global,
    Project,
}

impl McpScope {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
        }
    }

    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "project" => Self::Project,
            _ => Self::Global,
        }
    }
}

/// Supported MCP transport protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum McpTransport {
    #[default]
    Stdio,
    StreamableHttp,
    Sse,
}

impl McpTransport {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::StreamableHttp => "streamable_http",
            Self::Sse => "sse",
        }
    }

    #[must_use]
    pub fn from_db(s: &str) -> Self {
        match s {
            "streamable_http" => Self::StreamableHttp,
            "sse" => Self::Sse,
            _ => Self::Stdio,
        }
    }
}

/// Persisted MCP server entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub scope: McpScope,
    pub project_id: Option<String>,
    pub name: String,
    pub transport: McpTransport,
    pub config_json: Value,
    pub preset_tag: Option<String>,
    pub enabled: bool,
    pub auto_approve: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Discovery scope of a `SKILL.md` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    Builtin,
    Global,
    Project,
}

impl SkillScope {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Global => "global",
            Self::Project => "project",
        }
    }
}

/// Parsed skill metadata discovered from disk plus persisted enabled/pinned flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub skill_key: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub scope: SkillScope,
    pub project_id: Option<String>,
    pub path: String,
    pub enabled: bool,
    pub pinned: bool,
}

/// Health status reported by the runtime hot-state store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RuntimeHealth {
    RedisConnected {
        #[serde(rename = "latencyMs")]
        latency_ms: u64,
        url: String,
    },
    MemoryFallback {
        reason: String,
        #[serde(rename = "configuredUrl")]
        configured_url: String,
    },
}

/// Global user preferences stored in `app_settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub font_scale: f32,
    pub density: String,
    pub auto_collapse_thinking: bool,
    pub auto_collapse_settled_groups: bool,
    pub context_display_mode: String,
    pub send_on_enter: bool,
    pub default_permission_mode: PermissionMode,
    pub max_agent_steps: u32,
    pub auto_compact_threshold: f32,
    pub preferred_shell: String,
    pub provider_max_retries: u32,
    pub redis_url: String,
    pub redis_enabled: bool,
    pub close_to_tray: bool,
    pub default_model_id: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_owned(),
            font_scale: 1.0,
            density: "comfortable".to_owned(),
            auto_collapse_thinking: true,
            auto_collapse_settled_groups: true,
            context_display_mode: "used".to_owned(),
            send_on_enter: true,
            default_permission_mode: PermissionMode::Ask,
            max_agent_steps: 30,
            auto_compact_threshold: 0.85,
            preferred_shell: "pwsh".to_owned(),
            provider_max_retries: 3,
            redis_url: "redis://127.0.0.1:6379/0".to_owned(),
            redis_enabled: true,
            close_to_tray: false,
            default_model_id: None,
        }
    }
}
