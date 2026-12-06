//! Domain models for v2 Persistent Bots and ComfyUI-style Visual Workflow DAGs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::PermissionMode;

// ==================== Intelligent Bots ====================

/// Six-state lifecycle for Bot work items (aligned with local Orca Bot model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BotItemStatus {
    #[default]
    Planned,
    Working,
    Waiting,
    NeedsYou,
    Done,
    Canceled,
}

impl BotItemStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::NeedsYou => "needs_you",
            Self::Done => "done",
            Self::Canceled => "canceled",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "working" => Self::Working,
            "waiting" => Self::Waiting,
            "needs_you" => Self::NeedsYou,
            "done" => Self::Done,
            "canceled" => Self::Canceled,
            _ => Self::Planned,
        }
    }
}

/// Trigger mechanism that wakes a persistent Bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BotTriggerKind {
    #[default]
    Cron,
    Once,
    Webhook,
}

impl BotTriggerKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cron => "cron",
            Self::Once => "once",
            Self::Webhook => "webhook",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "once" => Self::Once,
            "webhook" => Self::Webhook,
            _ => Self::Cron,
        }
    }
}

/// Persistent autonomous Bot configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotConfig {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub role_tag: String,
    pub project_id: Option<String>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub permission_mode: PermissionMode,
    pub home_dir: String,
    pub project_sync_enabled: bool,
    pub enabled_skills: Vec<String>,
    pub enabled_mcp: Vec<String>,
    pub muted: bool,
    pub enabled: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A tracked work item belonging to a Bot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotItem {
    pub id: String,
    pub bot_id: String,
    pub title: String,
    pub description: String,
    pub done_means: String,
    pub status: BotItemStatus,
    pub choices: Vec<String>,
    pub snoozed_until: Option<i64>,
    pub session_id: Option<String>,
    pub last_activity_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Scheduled or webhook trigger attached to a Bot (can run Bot prompt or a linked Workflow).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTrigger {
    pub id: String,
    pub bot_id: String,
    pub kind: BotTriggerKind,
    pub label: String,
    pub schedule_expr: String,
    pub prompt_template: String,
    pub target_workflow_id: Option<String>,
    pub webhook_token: String,
    pub enabled: bool,
    pub last_fired_at: Option<i64>,
    pub next_fire_at: Option<i64>,
    pub created_at: i64,
}

/// Execution history record for a Bot wake-up.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRun {
    pub id: String,
    pub bot_id: String,
    pub trigger_id: Option<String>,
    pub item_id: Option<String>,
    pub session_id: Option<String>,
    pub workflow_run_id: Option<String>,
    pub status: String,
    pub summary: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

// ==================== Visual Workflow Canvas (ComfyUI-style DAG) ====================

/// Ten core game-development workflow node categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowNodeKind {
    TextInput,
    FilePicker,
    LlmChat,
    AgentTask,
    JsonExtract,
    FileIo,
    ShellCmd,
    McpTool,
    ConditionForeach,
    ApprovalOutput,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodePosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNode {
    pub id: String,
    pub kind: WorkflowNodeKind,
    pub label: String,
    pub position: NodePosition,
    #[serde(default)]
    pub config: Value,
    #[serde(default)]
    pub max_retries: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEdge {
    pub id: String,
    pub source: String,
    #[serde(default)]
    pub source_handle: Option<String>,
    pub target: String,
    #[serde(default)]
    pub target_handle: Option<String>,
    #[serde(default)]
    pub port_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraph {
    #[serde(default)]
    pub nodes: Vec<WorkflowNode>,
    #[serde(default)]
    pub edges: Vec<WorkflowEdge>,
}

/// Saved visual workflow definition (contains zero plaintext secrets).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub project_id: Option<String>,
    pub schema_version: i64,
    pub graph: WorkflowGraph,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Runtime state of a single node within a workflow run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNodeRunState {
    pub node_id: String,
    pub status: String,
    pub output: Option<Value>,
    pub error: Option<String>,
    pub duration_ms: Option<u64>,
    pub attempt: u8,
}

/// Persisted execution record for a visual workflow run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRun {
    pub id: String,
    pub workflow_id: String,
    pub status: String,
    pub inputs: Value,
    pub outputs: Value,
    pub node_states: BTreeMap<String, WorkflowNodeRunState>,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

/// Real-time SSE events emitted during DAG execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkflowStreamEvent {
    #[serde(rename_all = "camelCase")]
    RunStarted { run_id: String, workflow_id: String },
    #[serde(rename_all = "camelCase")]
    NodeStarted { node_id: String, attempt: u8 },
    #[serde(rename_all = "camelCase")]
    NodeWaitingApproval {
        node_id: String,
        prompt: String,
        preview: Value,
    },
    #[serde(rename_all = "camelCase")]
    NodeSucceeded {
        node_id: String,
        output: Value,
        duration_ms: u64,
    },
    #[serde(rename_all = "camelCase")]
    NodeSkipped { node_id: String, reason: String },
    #[serde(rename_all = "camelCase")]
    NodeFailed {
        node_id: String,
        error: String,
        duration_ms: u64,
    },
    #[serde(rename_all = "camelCase")]
    RunFinished {
        run_id: String,
        status: String,
        error: Option<String>,
    },
}
