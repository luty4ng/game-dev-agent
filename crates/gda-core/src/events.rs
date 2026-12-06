//! Real-time streaming event definitions shared between Agent Loop, RuntimeStore, SSE, and UI.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{ToolExecStatus, ToolSource};

/// Risk classification displayed on inline approval cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    /// Safe read-only or low-impact operation.
    Low,
    /// Workspace file modification or standard external tool call.
    Medium,
    /// Shell execution, destructive action, or out-of-workspace access.
    High,
}

/// Output stream type for streaming command output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamChannel {
    /// Standard output stream.
    Stdout,
    /// Standard error stream.
    Stderr,
}

/// Reason why an agent run terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    /// Normal assistant completion with no further tool calls.
    Stop,
    /// Explicitly cancelled by the user.
    Cancelled,
    /// Reached configured maximum agent loop steps.
    MaxSteps,
    /// Unrecoverable execution error.
    Error,
}

/// Decision submitted by the user for a pending tool approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// Allow only this single invocation.
    AllowOnce,
    /// Allow this tool automatically for the rest of the current session.
    AllowSession,
    /// Reject this tool invocation and report rejection back to the LLM.
    Reject,
}

/// Event emitted over SSE and persisted in the Redis/in-memory run event stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentStreamEvent {
    /// Run started and assistant placeholder message created.
    RunStarted {
        #[serde(rename = "runId")]
        run_id: String,
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "assistantMsgId")]
        assistant_msg_id: String,
    },
    /// Incremental reasoning / chain-of-thought chunk.
    ThinkingDelta { delta: String },
    /// Incremental assistant text chunk.
    TextDelta { delta: String },
    /// LLM emitted a tool call request.
    ToolCallDetected {
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
        #[serde(rename = "callId")]
        call_id: String,
        source: ToolSource,
        #[serde(rename = "serverName", skip_serializing_if = "Option::is_none")]
        server_name: Option<String>,
        #[serde(rename = "toolName")]
        tool_name: String,
        #[serde(rename = "argsPreview")]
        args_preview: String,
    },
    /// Agent loop paused awaiting user approval for a tool execution.
    ApprovalRequired {
        #[serde(rename = "approvalId")]
        approval_id: String,
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
        #[serde(rename = "toolName")]
        tool_name: String,
        #[serde(rename = "riskLevel")]
        risk_level: RiskLevel,
        summary: String,
        args: Value,
        #[serde(rename = "diffPreview", skip_serializing_if = "Option::is_none")]
        diff_preview: Option<String>,
    },
    /// Tool execution actually began running.
    ToolCallStarted {
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
    },
    /// Incremental stdout/stderr output from a running tool (e.g. `run_command`).
    ToolCallOutputDelta {
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
        stream: StreamChannel,
        delta: String,
    },
    /// Tool execution finished (succeeded, failed, or rejected).
    ToolCallFinished {
        #[serde(rename = "toolExecId")]
        tool_exec_id: String,
        status: ToolExecStatus,
        #[serde(rename = "resultPreview")]
        result_preview: String,
        #[serde(rename = "diffPatch", skip_serializing_if = "Option::is_none")]
        diff_patch: Option<String>,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
    },
    /// Updated context token usage for the session.
    ContextUsage {
        #[serde(rename = "usedTokens")]
        used_tokens: i64,
        #[serde(rename = "maxTokens")]
        max_tokens: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        compacted: Option<bool>,
    },
    /// Terminal event for the run.
    RunFinished {
        #[serde(rename = "finishReason")]
        finish_reason: FinishReason,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}
