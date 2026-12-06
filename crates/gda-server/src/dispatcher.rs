//! Composite tool dispatcher wiring built-in tools (M3), skills (M4), and MCP servers (M5).

use std::sync::Arc;

use async_trait::async_trait;
use gda_agent::{ToolCallMeta, ToolDispatcher, ToolExecContext, ToolOutputChunk, ToolRunResult};
use gda_core::{RiskLevel, ToolSource};
use gda_llm::LlmToolDef;
use gda_mcp::McpManager;
use gda_tools::{
    BuiltinExecRequest, SkillReaderFn, builtin_tool_schemas, execute_builtin_tool,
    inspect_builtin_call, is_builtin_tool,
};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Dispatches tool calls across built-in workspace tools and external MCP servers.
pub struct WorkbenchToolDispatcher {
    skill_reader: Option<SkillReaderFn>,
    mcp: Arc<McpManager>,
}

impl WorkbenchToolDispatcher {
    /// Creates a new composite dispatcher.
    #[must_use]
    pub fn new(skill_reader: Option<SkillReaderFn>, mcp: Arc<McpManager>) -> Arc<Self> {
        Arc::new(Self { skill_reader, mcp })
    }
}

#[async_trait]
impl ToolDispatcher for WorkbenchToolDispatcher {
    async fn list_tools(&self, ctx: &ToolExecContext) -> Vec<LlmToolDef> {
        let mut defs: Vec<LlmToolDef> = builtin_tool_schemas()
            .into_iter()
            .map(|s| LlmToolDef {
                name: s.name.to_owned(),
                description: s.description.to_owned(),
                parameters: s.parameters,
            })
            .collect();

        for mcp_tool in self.mcp.list_active_tools(ctx.project_id.as_deref()) {
            defs.push(LlmToolDef {
                name: mcp_tool.namespaced_name,
                description: format!("[MCP:{}] {}", mcp_tool.server_name, mcp_tool.description),
                parameters: mcp_tool.input_schema,
            });
        }
        defs
    }

    async fn inspect_call(
        &self,
        tool_name: &str,
        args: &Value,
        ctx: &ToolExecContext,
    ) -> ToolCallMeta {
        if is_builtin_tool(tool_name) {
            let insp = inspect_builtin_call(tool_name, args, ctx.workspace_root.as_deref());
            return ToolCallMeta {
                source: insp.source,
                server_name: None,
                display_name: tool_name.to_owned(),
                risk_level: insp.risk_level,
                is_read_only: insp.is_read_only,
                is_workspace_edit: insp.is_workspace_edit,
                is_hard_blocked: insp.is_hard_blocked,
                summary: insp.summary,
                diff_preview: insp.diff_preview,
            };
        }

        if let Some((_, server_name, raw_name, read_only_hint, auto_approved)) =
            self.mcp.resolve_route(tool_name)
        {
            return ToolCallMeta {
                source: ToolSource::Mcp,
                server_name: Some(server_name.clone()),
                display_name: raw_name.clone(),
                risk_level: if read_only_hint {
                    RiskLevel::Low
                } else {
                    RiskLevel::Medium
                },
                is_read_only: read_only_hint || auto_approved,
                is_workspace_edit: false,
                is_hard_blocked: false,
                summary: format!("调用 MCP 工具 {server_name}/{raw_name}"),
                diff_preview: None,
            };
        }

        ToolCallMeta {
            source: ToolSource::Builtin,
            server_name: None,
            display_name: tool_name.to_owned(),
            risk_level: RiskLevel::Medium,
            is_read_only: false,
            is_workspace_edit: false,
            is_hard_blocked: false,
            summary: format!("调用未知工具 `{tool_name}`"),
            diff_preview: None,
        }
    }

    async fn execute_call(
        &self,
        tool_name: &str,
        args: &Value,
        ctx: &ToolExecContext,
        output_tx: mpsc::Sender<ToolOutputChunk>,
        cancel: CancellationToken,
    ) -> ToolRunResult {
        if is_builtin_tool(tool_name) {
            let (tx, mut rx) = mpsc::channel::<gda_tools::CommandStreamChunk>(64);
            let relay = tokio::spawn(async move {
                while let Some(chunk) = rx.recv().await {
                    if output_tx
                        .send(ToolOutputChunk {
                            stream: chunk.stream,
                            delta: chunk.delta,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });

            let outcome = execute_builtin_tool(BuiltinExecRequest {
                tool_name,
                args,
                workspace_root: ctx.workspace_root.as_deref(),
                preferred_shell: &ctx.preferred_shell,
                ignore_patterns: &ctx.ignore_patterns,
                skill_reader: self.skill_reader.as_ref(),
                output_tx: tx,
                cancel,
            })
            .await;
            let _ = relay.await;

            return ToolRunResult {
                succeeded: outcome.succeeded,
                output: outcome.output,
                diff_patch: outcome.diff_patch,
            };
        }

        if self.mcp.resolve_route(tool_name).is_some() {
            return match self.mcp.call_tool(tool_name, args).await {
                Ok((succeeded, output)) => ToolRunResult {
                    succeeded,
                    output,
                    diff_patch: None,
                },
                Err(err) => ToolRunResult {
                    succeeded: false,
                    output: format!("MCP Error: {err}"),
                    diff_patch: None,
                },
            };
        }

        ToolRunResult {
            succeeded: false,
            output: format!("Unknown tool '{tool_name}'."),
            diff_patch: None,
        }
    }
}
