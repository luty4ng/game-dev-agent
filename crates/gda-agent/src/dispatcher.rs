//! Tool dispatch trait and approval gate hub for the pure-Rust Agent Loop.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use dashmap::DashMap;
use gda_core::{
    ApprovalDecision, GdaError, PermissionMode, Result, RiskLevel, StreamChannel, ToolSource,
};
use gda_llm::LlmToolDef;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// Output chunk emitted while a tool (such as `run_command`) is actively executing.
#[derive(Debug, Clone)]
pub struct ToolOutputChunk {
    pub stream: StreamChannel,
    pub delta: String,
}

/// Metadata describing a resolved tool call before execution.
#[derive(Debug, Clone)]
pub struct ToolCallMeta {
    pub source: ToolSource,
    pub server_name: Option<String>,
    pub display_name: String,
    pub risk_level: RiskLevel,
    pub is_read_only: bool,
    pub is_workspace_edit: bool,
    pub is_hard_blocked: bool,
    pub summary: String,
    pub diff_preview: Option<String>,
}

/// Final outcome returned by a tool execution.
#[derive(Debug, Clone)]
pub struct ToolRunResult {
    pub succeeded: bool,
    pub output: String,
    pub diff_patch: Option<String>,
}

/// Execution context passed to the [`ToolDispatcher`] on each invocation.
#[derive(Debug, Clone)]
pub struct ToolExecContext {
    pub session_id: String,
    pub project_id: Option<String>,
    pub workspace_root: Option<PathBuf>,
    pub preferred_shell: String,
    pub ignore_patterns: Vec<String>,
}

/// Trait abstracting built-in tools and MCP tools so `gda-agent` remains decoupled.
#[async_trait]
pub trait ToolDispatcher: Send + Sync {
    /// Lists all tool definitions visible to the LLM for the given context.
    async fn list_tools(&self, ctx: &ToolExecContext) -> Vec<LlmToolDef>;

    /// Inspects a requested tool call to classify risk, compute diff previews, and detect hard blocks.
    async fn inspect_call(
        &self,
        tool_name: &str,
        args: &Value,
        ctx: &ToolExecContext,
    ) -> ToolCallMeta;

    /// Executes a tool call, optionally streaming stdout/stderr to `output_tx`.
    async fn execute_call(
        &self,
        tool_name: &str,
        args: &Value,
        ctx: &ToolExecContext,
        output_tx: mpsc::Sender<ToolOutputChunk>,
        cancel: CancellationToken,
    ) -> ToolRunResult;
}

/// No-op dispatcher used in tests or when no tools are registered.
#[derive(Debug, Default)]
pub struct EmptyToolDispatcher;

#[async_trait]
impl ToolDispatcher for EmptyToolDispatcher {
    async fn list_tools(&self, _ctx: &ToolExecContext) -> Vec<LlmToolDef> {
        Vec::new()
    }

    async fn inspect_call(
        &self,
        tool_name: &str,
        _args: &Value,
        _ctx: &ToolExecContext,
    ) -> ToolCallMeta {
        ToolCallMeta {
            source: ToolSource::Builtin,
            server_name: None,
            display_name: tool_name.to_owned(),
            risk_level: RiskLevel::Low,
            is_read_only: true,
            is_workspace_edit: false,
            is_hard_blocked: false,
            summary: format!("Invoke {tool_name}"),
            diff_preview: None,
        }
    }

    async fn execute_call(
        &self,
        tool_name: &str,
        _args: &Value,
        _ctx: &ToolExecContext,
        _output_tx: mpsc::Sender<ToolOutputChunk>,
        _cancel: CancellationToken,
    ) -> ToolRunResult {
        ToolRunResult {
            succeeded: false,
            output: format!("Tool '{tool_name}' is not registered."),
            diff_patch: None,
        }
    }
}

/// Coordinates pending user approvals and per-session tool allowlists.
#[derive(Default)]
pub struct ApprovalHub {
    pending: DashMap<String, oneshot::Sender<ApprovalDecision>>,
    session_allowlist: DashMap<String, HashSet<String>>,
}

impl ApprovalHub {
    /// Creates a new empty approval hub.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Evaluates whether a tool call requires interactive user approval under `mode`.
    #[must_use]
    pub fn needs_approval(
        &self,
        session_id: &str,
        tool_name: &str,
        meta: &ToolCallMeta,
        mode: PermissionMode,
    ) -> bool {
        if meta.is_hard_blocked {
            return true;
        }
        if meta.is_read_only {
            return false;
        }
        if let Some(allowed) = self.session_allowlist.get(session_id)
            && allowed.contains(tool_name)
        {
            return false;
        }
        match mode {
            PermissionMode::Ask => true,
            PermissionMode::AcceptEdits => !meta.is_workspace_edit,
            PermissionMode::Auto => false,
        }
    }

    /// Registers a pending approval waiter and returns the receiver.
    pub fn register(&self, approval_id: &str) -> oneshot::Receiver<ApprovalDecision> {
        let (tx, rx) = oneshot::channel();
        self.pending.insert(approval_id.to_owned(), tx);
        rx
    }

    /// Resolves a pending approval with the user's decision.
    ///
    /// # Errors
    /// Returns [`GdaError::NotFound`] if the approval ID has expired or was already resolved.
    pub fn resolve(&self, approval_id: &str, decision: ApprovalDecision) -> Result<()> {
        let Some((_, tx)) = self.pending.remove(approval_id) else {
            return Err(GdaError::NotFound(format!("approval {approval_id}")));
        };
        tx.send(decision)
            .map_err(|_| GdaError::Conflict("approval waiter already closed".to_owned()))
    }

    /// Records a tool name as approved for the remainder of `session_id`.
    pub fn allow_for_session(&self, session_id: &str, tool_name: &str) {
        self.session_allowlist
            .entry(session_id.to_owned())
            .or_default()
            .insert(tool_name.to_owned());
    }

    /// Cleans up a pending approval if the run was cancelled while waiting.
    pub fn remove_pending(&self, approval_id: &str) {
        self.pending.remove(approval_id);
    }
}
