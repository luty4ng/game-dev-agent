//! Pure-Rust ComfyUI-style DAG workflow execution engine with parallel layers,
//! finite retries, conditional branching, human approval gates, and SSE event streaming.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dashmap::DashMap;
use futures::StreamExt;
use gda_agent::StartRunInput;
use gda_core::{
    GdaError, Result, Session, SessionStatus, WorkflowDef, WorkflowGraph, WorkflowNode,
    WorkflowNodeKind, WorkflowNodeRunState, WorkflowRun, WorkflowStreamEvent, new_id, now_ms,
};
use gda_llm::{LlmMessage, LlmProvider, LlmRequest, LlmStreamChunk, OpenAiCompatProvider};
use gda_tools::{BuiltinExecRequest, execute_builtin_tool};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::state::AppState;

/// Decision sent by the user when a workflow pauses at an `ApprovalOutput` gate.
#[derive(Debug, Clone)]
pub struct WorkflowApprovalPayload {
    pub approved: bool,
    pub edited_text: Option<String>,
}

/// Shared runtime hub tracking active workflow executions, approvals, and SSE streams.
#[derive(Default)]
pub struct WorkflowRuntime {
    cancels: DashMap<String, CancellationToken>,
    approvals: DashMap<String, oneshot::Sender<WorkflowApprovalPayload>>,
    streams: DashMap<String, broadcast::Sender<WorkflowStreamEvent>>,
}

impl WorkflowRuntime {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Subscribes to live SSE events for `run_id`.
    #[must_use]
    pub fn subscribe(&self, run_id: &str) -> Option<broadcast::Receiver<WorkflowStreamEvent>> {
        self.streams.get(run_id).map(|tx| tx.subscribe())
    }

    /// Signals cancellation for an active workflow run.
    pub fn cancel(&self, run_id: &str) -> bool {
        if let Some(tok) = self.cancels.get(run_id) {
            tok.cancel();
            true
        } else {
            false
        }
    }

    /// Resolves a paused approval gate node (`key = "{run_id}:{node_id}"`).
    pub fn resolve_approval(
        &self,
        run_id: &str,
        node_id: &str,
        payload: WorkflowApprovalPayload,
    ) -> bool {
        let key = format!("{run_id}:{node_id}");
        if let Some((_, tx)) = self.approvals.remove(&key) {
            tx.send(payload).is_ok()
        } else {
            false
        }
    }

    fn emit(&self, run_id: &str, event: WorkflowStreamEvent) {
        if let Some(tx) = self.streams.get(run_id) {
            let _ = tx.send(event);
        }
    }
}

/// Validates a workflow graph and computes topological layers for parallel execution.
///
/// # Errors
/// Returns [`GdaError::InvalidInput`] if the graph has cycles, empty nodes, or dangling edges.
pub fn compute_topological_layers(graph: &WorkflowGraph) -> Result<Vec<Vec<String>>> {
    if graph.nodes.is_empty() {
        return Err(GdaError::InvalidInput("工作流至少需要包含 1 个节点".into()));
    }

    let mut in_degree: HashMap<&str, usize> = HashMap::new();
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for n in &graph.nodes {
        in_degree.insert(n.id.as_str(), 0);
        adj.entry(n.id.as_str()).or_default();
    }

    for e in &graph.edges {
        if !in_degree.contains_key(e.source.as_str()) || !in_degree.contains_key(e.target.as_str())
        {
            return Err(GdaError::InvalidInput(format!(
                "连线 {} 引用了不存在的节点",
                e.id
            )));
        }
        adj.entry(e.source.as_str())
            .or_default()
            .push(e.target.as_str());
        if let Some(deg) = in_degree.get_mut(e.target.as_str()) {
            *deg += 1;
        }
    }

    let mut queue: VecDeque<&str> = in_degree
        .iter()
        .filter(|(_, deg)| **deg == 0)
        .map(|(id, _)| *id)
        .collect();

    let mut layers: Vec<Vec<String>> = Vec::new();
    let mut visited = 0usize;

    while !queue.is_empty() {
        let mut layer = Vec::with_capacity(queue.len());
        let layer_len = queue.len();
        for _ in 0..layer_len {
            if let Some(id) = queue.pop_front() {
                layer.push(id.to_owned());
                visited += 1;
                if let Some(neighbors) = adj.get(id) {
                    for next in neighbors {
                        if let Some(deg) = in_degree.get_mut(next) {
                            *deg -= 1;
                            if *deg == 0 {
                                queue.push_back(next);
                            }
                        }
                    }
                }
            }
        }
        layer.sort();
        layers.push(layer);
    }

    if visited != graph.nodes.len() {
        return Err(GdaError::InvalidInput(
            "检测到工作流存在环路（DAG 不允许循环连线，请改用节点重试或批处理）".into(),
        ));
    }

    Ok(layers)
}

/// Starts asynchronous DAG execution for `wf` and returns the initial [`WorkflowRun`] record.
pub async fn start_workflow_run(
    state: AppState,
    wf: WorkflowDef,
    inputs: Value,
) -> Result<WorkflowRun> {
    let layers = compute_topological_layers(&wf.graph)?;
    let run_id = new_id();
    let started_at = now_ms();

    let mut node_states = BTreeMap::new();
    for node in &wf.graph.nodes {
        node_states.insert(
            node.id.clone(),
            WorkflowNodeRunState {
                node_id: node.id.clone(),
                status: "pending".into(),
                output: None,
                error: None,
                duration_ms: None,
                attempt: 0,
            },
        );
    }

    let run = WorkflowRun {
        id: run_id.clone(),
        workflow_id: wf.id.clone(),
        status: "running".into(),
        inputs: inputs.clone(),
        outputs: Value::Object(Default::default()),
        node_states,
        error: None,
        started_at,
        finished_at: None,
    };

    state.db.upsert_workflow_run(&run).await?;

    let (tx, _) = broadcast::channel::<WorkflowStreamEvent>(256);
    let cancel = CancellationToken::new();
    state.workflow_rt.streams.insert(run_id.clone(), tx);
    state
        .workflow_rt
        .cancels
        .insert(run_id.clone(), cancel.clone());

    let run_clone = run.clone();
    tokio::spawn(async move {
        execute_workflow_loop(state, wf, run_clone, layers, inputs, cancel).await;
    });

    Ok(run)
}

async fn execute_workflow_loop(
    state: AppState,
    wf: WorkflowDef,
    mut run: WorkflowRun,
    layers: Vec<Vec<String>>,
    runtime_inputs: Value,
    cancel: CancellationToken,
) {
    let run_id = run.id.clone();
    state.workflow_rt.emit(
        &run_id,
        WorkflowStreamEvent::RunStarted {
            run_id: run_id.clone(),
            workflow_id: wf.id.clone(),
        },
    );

    let workspace_root: Option<PathBuf> = if let Some(pid) = wf.project_id.as_deref() {
        state
            .db
            .get_project(pid)
            .await
            .ok()
            .flatten()
            .map(|p| PathBuf::from(p.root_path))
    } else {
        None
    };

    let node_map: HashMap<String, WorkflowNode> = wf
        .graph
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.clone()))
        .collect();

    let mut outputs_by_node: HashMap<String, Value> = HashMap::new();
    let mut skipped_nodes: HashSet<String> = HashSet::new();
    let mut final_error: Option<String> = None;

    'outer: for layer in layers {
        if cancel.is_cancelled() {
            final_error = Some("工作流已被用户取消".into());
            break;
        }

        let mut join_set = JoinSet::new();
        for node_id in layer {
            let Some(node) = node_map.get(&node_id).cloned() else {
                continue;
            };

            // Check incoming edges for conditional branch skipping
            let incoming: Vec<_> = wf
                .graph
                .edges
                .iter()
                .filter(|e| e.target == node_id)
                .collect();

            if !incoming.is_empty() {
                let mut any_active = false;
                for edge in &incoming {
                    if skipped_nodes.contains(&edge.source) {
                        continue;
                    }
                    if let Some(src_out) = outputs_by_node.get(&edge.source) {
                        if let Some(handle) = edge.source_handle.as_deref()
                            && (handle == "true" || handle == "false")
                            && let Some(branch) = src_out.get("branch").and_then(Value::as_bool)
                        {
                            if (handle == "true" && branch) || (handle == "false" && !branch) {
                                any_active = true;
                            }
                            continue;
                        }
                        any_active = true;
                    }
                }

                if !any_active {
                    skipped_nodes.insert(node_id.clone());
                    run.node_states.insert(
                        node_id.clone(),
                        WorkflowNodeRunState {
                            node_id: node_id.clone(),
                            status: "skipped".into(),
                            output: None,
                            error: None,
                            duration_ms: Some(0),
                            attempt: 0,
                        },
                    );
                    state.workflow_rt.emit(
                        &run_id,
                        WorkflowStreamEvent::NodeSkipped {
                            node_id,
                            reason: "条件分支未命中".into(),
                        },
                    );
                    continue;
                }
            }

            // Gather upstream inputs for this node
            let mut upstream_vals: BTreeMap<String, Value> = BTreeMap::new();
            let mut primary_input = String::new();
            for edge in &incoming {
                if let Some(val) = outputs_by_node.get(&edge.source) {
                    upstream_vals.insert(edge.source.clone(), val.clone());
                    if primary_input.is_empty() {
                        primary_input = value_to_text(val);
                    }
                }
            }

            let state_c = state.clone();
            let run_id_c = run_id.clone();
            let project_id_c = wf.project_id.clone();
            let ws_c = workspace_root.clone();
            let rt_in_c = runtime_inputs.clone();
            let cancel_c = cancel.clone();

            join_set.spawn(async move {
                run_node_with_retries(
                    &state_c,
                    &run_id_c,
                    project_id_c.as_deref(),
                    ws_c.as_deref(),
                    &node,
                    &primary_input,
                    &upstream_vals,
                    &rt_in_c,
                    cancel_c,
                )
                .await
            });
        }

        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok((node_id, Ok((out_val, duration_ms, attempt)))) => {
                    outputs_by_node.insert(node_id.clone(), out_val.clone());
                    run.node_states.insert(
                        node_id.clone(),
                        WorkflowNodeRunState {
                            node_id: node_id.clone(),
                            status: "succeeded".into(),
                            output: Some(out_val.clone()),
                            error: None,
                            duration_ms: Some(duration_ms),
                            attempt,
                        },
                    );
                    state.workflow_rt.emit(
                        &run_id,
                        WorkflowStreamEvent::NodeSucceeded {
                            node_id,
                            output: out_val,
                            duration_ms,
                        },
                    );
                }
                Ok((node_id, Err((err_msg, duration_ms, attempt)))) => {
                    run.node_states.insert(
                        node_id.clone(),
                        WorkflowNodeRunState {
                            node_id: node_id.clone(),
                            status: "failed".into(),
                            output: None,
                            error: Some(err_msg.clone()),
                            duration_ms: Some(duration_ms),
                            attempt,
                        },
                    );
                    state.workflow_rt.emit(
                        &run_id,
                        WorkflowStreamEvent::NodeFailed {
                            node_id: node_id.clone(),
                            error: err_msg.clone(),
                            duration_ms,
                        },
                    );
                    final_error = Some(format!("节点 `{node_id}` 执行失败: {err_msg}"));
                    cancel.cancel();
                    break 'outer;
                }
                Err(join_err) => {
                    final_error = Some(format!("节点任务异常退出: {join_err}"));
                    cancel.cancel();
                    break 'outer;
                }
            }
        }

        let _ = state.db.upsert_workflow_run(&run).await;
    }

    run.outputs =
        serde_json::to_value(&outputs_by_node).unwrap_or(Value::Object(Default::default()));
    run.finished_at = Some(now_ms());
    run.status = if cancel.is_cancelled() && final_error.as_deref() == Some("工作流已被用户取消")
    {
        "cancelled".into()
    } else if final_error.is_some() {
        "failed".into()
    } else {
        "succeeded".into()
    };
    run.error = final_error.clone();

    if let Err(err) = state.db.upsert_workflow_run(&run).await {
        warn!(run_id = %run_id, error = %err, "failed persisting final workflow run");
    }

    state.workflow_rt.emit(
        &run_id,
        WorkflowStreamEvent::RunFinished {
            run_id: run_id.clone(),
            status: run.status.clone(),
            error: final_error,
        },
    );
    state.workflow_rt.cancels.remove(&run_id);
    info!(run_id = %run_id, status = %run.status, "workflow run finished");
}

#[allow(clippy::too_many_arguments)]
async fn run_node_with_retries(
    state: &AppState,
    run_id: &str,
    project_id: Option<&str>,
    workspace_root: Option<&std::path::Path>,
    node: &WorkflowNode,
    primary_input: &str,
    upstream: &BTreeMap<String, Value>,
    runtime_inputs: &Value,
    cancel: CancellationToken,
) -> (
    String,
    std::result::Result<(Value, u64, u8), (String, u64, u8)>,
) {
    let max_attempts = node.max_retries.min(5).saturating_add(1);
    let started = Instant::now();
    let mut last_err = String::new();

    for attempt in 1..=max_attempts {
        if cancel.is_cancelled() {
            return (
                node.id.clone(),
                Err((
                    "执行已取消".into(),
                    started.elapsed().as_millis() as u64,
                    attempt,
                )),
            );
        }

        state.workflow_rt.emit(
            run_id,
            WorkflowStreamEvent::NodeStarted {
                node_id: node.id.clone(),
                attempt,
            },
        );

        match execute_single_node(
            state,
            run_id,
            project_id,
            workspace_root,
            node,
            primary_input,
            upstream,
            runtime_inputs,
            cancel.clone(),
        )
        .await
        {
            Ok(val) => {
                return (
                    node.id.clone(),
                    Ok((val, started.elapsed().as_millis() as u64, attempt)),
                );
            }
            Err(err) => {
                last_err = err.to_string();
                if attempt < max_attempts {
                    tokio::time::sleep(std::time::Duration::from_millis(400 * u64::from(attempt)))
                        .await;
                }
            }
        }
    }

    (
        node.id.clone(),
        Err((last_err, started.elapsed().as_millis() as u64, max_attempts)),
    )
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_node(
    state: &AppState,
    run_id: &str,
    project_id: Option<&str>,
    workspace_root: Option<&std::path::Path>,
    node: &WorkflowNode,
    primary_input: &str,
    upstream: &BTreeMap<String, Value>,
    runtime_inputs: &Value,
    cancel: CancellationToken,
) -> Result<Value> {
    let cfg = &node.config;
    match node.kind {
        WorkflowNodeKind::TextInput => {
            let override_text = runtime_inputs
                .get(&node.id)
                .and_then(Value::as_str)
                .or_else(|| runtime_inputs.get("prompt").and_then(Value::as_str));
            let text = override_text
                .or_else(|| cfg.get("text").and_then(Value::as_str))
                .unwrap_or("")
                .to_owned();
            Ok(json!({ "text": text }))
        }

        WorkflowNodeKind::FilePicker => {
            let rel_path = render_template(
                cfg.get("path").and_then(Value::as_str).unwrap_or(""),
                primary_input,
                upstream,
            );
            let (tx, _rx) = mpsc::channel(8);
            let outcome = execute_builtin_tool(BuiltinExecRequest {
                tool_name: "read_file",
                args: &json!({ "path": rel_path }),
                workspace_root,
                preferred_shell: "pwsh",
                ignore_patterns: &[],
                skill_reader: None,
                output_tx: tx,
                cancel,
            })
            .await;
            if !outcome.succeeded {
                return Err(GdaError::Tool(outcome.output));
            }
            Ok(json!({ "path": rel_path, "text": outcome.output }))
        }

        WorkflowNodeKind::LlmChat => {
            let prompt_tpl = cfg
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("{{input}}");
            let system_prompt = cfg
                .get("systemPrompt")
                .and_then(Value::as_str)
                .unwrap_or("你是 GameDev Agent 工作流节点助手，请精准简洁地输出当前步骤结果。");
            let rendered = render_template(prompt_tpl, primary_input, upstream);
            let model_id = cfg
                .get("modelId")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty());
            let text = run_single_llm_completion(state, model_id, system_prompt, &rendered, cancel)
                .await?;
            Ok(json!({ "text": text }))
        }

        WorkflowNodeKind::AgentTask => {
            let prompt_tpl = cfg
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("{{input}}");
            let rendered = render_template(prompt_tpl, primary_input, upstream);
            let model_id = cfg
                .get("modelId")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned);
            let session_id = new_id();
            let now = now_ms();
            let session = Session {
                id: session_id.clone(),
                project_id: project_id.map(str::to_owned),
                parent_session_id: None,
                forked_from_msg_id: None,
                title: format!("工作流节点 · {}", node.label),
                permission_mode: gda_core::PermissionMode::AcceptEdits,
                provider_id: None,
                model_id: model_id.clone(),
                status: SessionStatus::Idle,
                archived: true,
                pinned: false,
                context_tokens_used: 0,
                context_tokens_max: 128_000,
                created_at: now,
                updated_at: now,
            };
            state.db.upsert_session(&session).await?;
            let _started = state
                .agent
                .start_run(StartRunInput {
                    session_id: session_id.clone(),
                    prompt: rendered,
                    attachments: Vec::new(),
                    model_id,
                    permission_mode: Some(gda_core::PermissionMode::AcceptEdits),
                    enabled_skills: Vec::new(),
                    activated_skill_bodies: Vec::new(),
                })
                .await?;
            // Wait until agent session settles (or cancelled)
            loop {
                if cancel.is_cancelled() {
                    if let Some(active) = state.agent.active_run_for_session(&session_id) {
                        let _ = state.agent.cancel_run(&active).await;
                    }
                    return Err(GdaError::Cancelled("Agent 节点已取消".into()));
                }
                if state.agent.active_run_for_session(&session_id).is_none() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            let msgs = state.db.list_messages(&session_id).await?;
            let last_text = msgs
                .iter()
                .rev()
                .find(|m| m.role == gda_core::MessageRole::Assistant)
                .map(|m| {
                    m.content
                        .iter()
                        .filter_map(|b| match b {
                            gda_core::ContentBlock::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            Ok(json!({ "text": last_text, "sessionId": session_id }))
        }

        WorkflowNodeKind::JsonExtract => {
            let field = cfg.get("fieldPath").and_then(Value::as_str).unwrap_or("");
            let parsed: Value = serde_json::from_str(primary_input.trim())
                .or_else(|_| extract_json_block(primary_input))
                .unwrap_or_else(|_| json!({ "raw": primary_input }));
            let extracted = if field.trim().is_empty() {
                parsed
            } else {
                let mut cur = &parsed;
                for seg in field.split('.') {
                    if let Some(next) = cur.get(seg) {
                        cur = next;
                    } else {
                        cur = &Value::Null;
                        break;
                    }
                }
                cur.clone()
            };
            Ok(json!({ "json": extracted, "text": value_to_text(&extracted) }))
        }

        WorkflowNodeKind::FileIo => {
            let mode = cfg.get("mode").and_then(Value::as_str).unwrap_or("read");
            let path = render_template(
                cfg.get("path").and_then(Value::as_str).unwrap_or(""),
                primary_input,
                upstream,
            );
            let (tx, _rx) = mpsc::channel(8);
            let args = if mode == "write" {
                let content = render_template(
                    cfg.get("content")
                        .and_then(Value::as_str)
                        .unwrap_or("{{input}}"),
                    primary_input,
                    upstream,
                );
                json!({ "path": path, "content": content })
            } else {
                json!({ "path": path })
            };
            let tool = if mode == "write" {
                "write_file"
            } else {
                "read_file"
            };
            let outcome = execute_builtin_tool(BuiltinExecRequest {
                tool_name: tool,
                args: &args,
                workspace_root,
                preferred_shell: "pwsh",
                ignore_patterns: &[],
                skill_reader: None,
                output_tx: tx,
                cancel,
            })
            .await;
            if !outcome.succeeded {
                return Err(GdaError::Tool(outcome.output));
            }
            Ok(json!({ "path": path, "text": outcome.output, "diff": outcome.diff_patch }))
        }

        WorkflowNodeKind::ShellCmd => {
            let cmd = render_template(
                cfg.get("command").and_then(Value::as_str).unwrap_or(""),
                primary_input,
                upstream,
            );
            if cmd.trim().is_empty() {
                return Err(GdaError::InvalidInput("脚本命令节点未配置 command".into()));
            }
            let (tx, _rx) = mpsc::channel(32);
            let settings = state.db.load_settings().await.unwrap_or_default();
            let outcome = execute_builtin_tool(BuiltinExecRequest {
                tool_name: "run_command",
                args: &json!({ "command": cmd }),
                workspace_root,
                preferred_shell: &settings.preferred_shell,
                ignore_patterns: &[],
                skill_reader: None,
                output_tx: tx,
                cancel,
            })
            .await;
            if !outcome.succeeded {
                return Err(GdaError::Tool(outcome.output));
            }
            Ok(json!({ "text": outcome.output }))
        }

        WorkflowNodeKind::McpTool => {
            let tool_name = cfg
                .get("toolName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if tool_name.is_empty() {
                return Err(GdaError::InvalidInput("MCP 节点未选择目标工具名称".into()));
            }
            let raw_args = cfg.get("argsJson").and_then(Value::as_str).unwrap_or("{}");
            let rendered_args = render_template(raw_args, primary_input, upstream);
            let args_val: Value =
                serde_json::from_str(&rendered_args).unwrap_or_else(|_| json!({}));
            let (ok, output) = state.mcp.call_tool(tool_name, &args_val).await?;
            if !ok {
                return Err(GdaError::Mcp(output));
            }
            Ok(json!({ "text": output }))
        }

        WorkflowNodeKind::ConditionForeach => {
            let mode = cfg
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("condition");
            if mode == "foreach" {
                let items: Vec<Value> = if let Ok(Value::Array(arr)) =
                    serde_json::from_str::<Value>(primary_input.trim())
                {
                    arr
                } else {
                    primary_input
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(|l| Value::String(l.to_owned()))
                        .collect()
                };
                let joined = items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!("{}. {}", i + 1, value_to_text(v)))
                    .collect::<Vec<_>>()
                    .join("\n");
                return Ok(json!({
                    "items": items,
                    "count": items.len(),
                    "branch": !items.is_empty(),
                    "text": joined
                }));
            }

            let op = cfg
                .get("operator")
                .and_then(Value::as_str)
                .unwrap_or("contains");
            let needle = cfg.get("matchValue").and_then(Value::as_str).unwrap_or("");
            let matched = match op {
                "equals" => primary_input.trim() == needle.trim(),
                "not_contains" => !primary_input.contains(needle),
                "non_empty" => !primary_input.trim().is_empty(),
                _ => primary_input.contains(needle),
            };
            Ok(json!({ "branch": matched, "text": primary_input }))
        }

        WorkflowNodeKind::ApprovalOutput => {
            let require_approval = cfg
                .get("requireApproval")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut text = render_template(
                cfg.get("template")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("{{input}}"),
                primary_input,
                upstream,
            );

            if require_approval {
                let prompt = cfg
                    .get("approvalPrompt")
                    .and_then(Value::as_str)
                    .unwrap_or("请确认当前节点输出并放行后续步骤")
                    .to_owned();
                let (tx, rx) = oneshot::channel::<WorkflowApprovalPayload>();
                let key = format!("{run_id}:{}", node.id);
                state.workflow_rt.approvals.insert(key.clone(), tx);
                state.workflow_rt.emit(
                    run_id,
                    WorkflowStreamEvent::NodeWaitingApproval {
                        node_id: node.id.clone(),
                        prompt,
                        preview: json!({ "text": text }),
                    },
                );

                let decision = tokio::select! {
                    _ = cancel.cancelled() => {
                        state.workflow_rt.approvals.remove(&key);
                        return Err(GdaError::Cancelled("审批等待已取消".into()));
                    }
                    res = rx => res.map_err(|_| GdaError::Cancelled("审批通道已关闭".into()))?,
                };
                if !decision.approved {
                    return Err(GdaError::PermissionDenied(
                        "人工审批拒绝了该节点输出".into(),
                    ));
                }
                if let Some(edited) = decision.edited_text {
                    text = edited;
                }
            }

            Ok(json!({ "text": text, "approved": true }))
        }
    }
}

async fn run_single_llm_completion(
    state: &AppState,
    model_id: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
    cancel: CancellationToken,
) -> Result<String> {
    let models = state.db.list_models(None).await?;
    let model = if let Some(mid) = model_id {
        models
            .into_iter()
            .find(|m| m.id == mid)
            .ok_or_else(|| GdaError::NotFound(format!("找不到工作流指定模型 {mid}")))?
    } else {
        models.into_iter().find(|m| m.enabled).ok_or_else(|| {
            GdaError::InvalidInput("尚未配置可用 AI 模型，请先在设置中心添加 AI 服务".into())
        })?
    };

    let provider = state
        .db
        .get_provider(&model.provider_id)
        .await?
        .ok_or_else(|| GdaError::NotFound("模型对应服务商不存在".into()))?;

    let secret = provider
        .api_key_ref
        .as_deref()
        .and_then(|r| state.secrets.get_secret(r).ok().flatten())
        .filter(|s| !s.trim().is_empty());

    let client = OpenAiCompatProvider::new(
        &provider.base_url,
        secret.as_deref(),
        &provider.extra_headers,
    )?;

    let req = LlmRequest {
        model_slug: model.model_slug,
        api_mode: model.api_mode,
        messages: vec![
            LlmMessage::System {
                content: system_prompt.to_owned(),
            },
            LlmMessage::User {
                content: user_prompt.to_owned(),
                image_urls: Vec::new(),
            },
        ],
        tools: Vec::new(),
        max_output_tokens: Some(model.max_output_tokens as u32),
        temperature: Some(0.3),
        max_retries: 2,
    };

    let mut stream = client.stream_turn(req, cancel).await?;
    let mut out = String::new();
    while let Some(chunk) = stream.next().await {
        match chunk? {
            LlmStreamChunk::TextDelta(t) => out.push_str(&t),
            LlmStreamChunk::Done => break,
            _ => {}
        }
    }
    Ok(out)
}

fn value_to_text(val: &Value) -> String {
    if let Some(t) = val.get("text").and_then(Value::as_str) {
        return t.to_owned();
    }
    if let Some(s) = val.as_str() {
        return s.to_owned();
    }
    serde_json::to_string_pretty(val).unwrap_or_default()
}

fn render_template(tpl: &str, primary_input: &str, upstream: &BTreeMap<String, Value>) -> String {
    let mut out = tpl.replace("{{input}}", primary_input);
    for (nid, val) in upstream {
        let token = format!("{{{{{nid}}}}}");
        if out.contains(&token) {
            out = out.replace(&token, &value_to_text(val));
        }
    }
    out
}

fn extract_json_block(text: &str) -> std::result::Result<Value, serde_json::Error> {
    if let Some(start) = text.find('{')
        && let Some(end) = text.rfind('}')
        && end > start
    {
        return serde_json::from_str(&text[start..=end]);
    }
    serde_json::from_str(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gda_core::{NodePosition, WorkflowEdge};

    fn make_node(id: &str, kind: WorkflowNodeKind, config: Value) -> WorkflowNode {
        WorkflowNode {
            id: id.into(),
            kind,
            label: id.into(),
            position: NodePosition { x: 0.0, y: 0.0 },
            config,
            max_retries: 0,
        }
    }

    #[test]
    fn topo_layers_groups_parallel_nodes_and_rejects_cycles() {
        let dag = WorkflowGraph {
            nodes: vec![
                make_node("a", WorkflowNodeKind::TextInput, json!({})),
                make_node("b", WorkflowNodeKind::TextInput, json!({})),
                make_node("c", WorkflowNodeKind::TextInput, json!({})),
                make_node("d", WorkflowNodeKind::ApprovalOutput, json!({})),
            ],
            edges: vec![
                WorkflowEdge {
                    id: "e1".into(),
                    source: "a".into(),
                    source_handle: None,
                    target: "b".into(),
                    target_handle: None,
                    port_type: None,
                },
                WorkflowEdge {
                    id: "e2".into(),
                    source: "a".into(),
                    source_handle: None,
                    target: "c".into(),
                    target_handle: None,
                    port_type: None,
                },
                WorkflowEdge {
                    id: "e3".into(),
                    source: "b".into(),
                    source_handle: None,
                    target: "d".into(),
                    target_handle: None,
                    port_type: None,
                },
                WorkflowEdge {
                    id: "e4".into(),
                    source: "c".into(),
                    source_handle: None,
                    target: "d".into(),
                    target_handle: None,
                    port_type: None,
                },
            ],
        };
        let layers = compute_topological_layers(&dag).unwrap();
        assert_eq!(layers, vec![vec!["a"], vec!["b", "c"], vec!["d"]]);

        let mut cyclic = dag;
        cyclic.edges.push(WorkflowEdge {
            id: "e5".into(),
            source: "d".into(),
            source_handle: None,
            target: "a".into(),
            target_handle: None,
            port_type: None,
        });
        assert!(compute_topological_layers(&cyclic).is_err());
    }

    #[tokio::test]
    async fn workflow_executes_condition_branch_and_approval_gate() {
        let state = AppState::for_testing("wf-tok".into()).await.unwrap();
        let now = now_ms();
        let wf = WorkflowDef {
            id: new_id(),
            name: "审批分支测试".into(),
            description: String::new(),
            project_id: None,
            schema_version: 1,
            graph: WorkflowGraph {
                nodes: vec![
                    make_node(
                        "in",
                        WorkflowNodeKind::TextInput,
                        json!({ "text": "Unity Error CS0103" }),
                    ),
                    make_node(
                        "cond",
                        WorkflowNodeKind::ConditionForeach,
                        json!({ "mode": "condition", "operator": "contains", "matchValue": "CS0103" }),
                    ),
                    make_node(
                        "yes_gate",
                        WorkflowNodeKind::ApprovalOutput,
                        json!({ "requireApproval": true, "template": "命中: {{input}}" }),
                    ),
                    make_node(
                        "no_out",
                        WorkflowNodeKind::ApprovalOutput,
                        json!({ "requireApproval": false, "template": "未命中" }),
                    ),
                ],
                edges: vec![
                    WorkflowEdge {
                        id: "e1".into(),
                        source: "in".into(),
                        source_handle: None,
                        target: "cond".into(),
                        target_handle: None,
                        port_type: Some("TEXT".into()),
                    },
                    WorkflowEdge {
                        id: "e2".into(),
                        source: "cond".into(),
                        source_handle: Some("true".into()),
                        target: "yes_gate".into(),
                        target_handle: None,
                        port_type: Some("BOOL".into()),
                    },
                    WorkflowEdge {
                        id: "e3".into(),
                        source: "cond".into(),
                        source_handle: Some("false".into()),
                        target: "no_out".into(),
                        target_handle: None,
                        port_type: Some("BOOL".into()),
                    },
                ],
            },
            created_at: now,
            updated_at: now,
        };
        state.db.upsert_workflow(&wf).await.unwrap();

        let run = start_workflow_run(state.clone(), wf, json!({}))
            .await
            .unwrap();
        let mut rx = state.workflow_rt.subscribe(&run.id).unwrap();

        // Wait for approval pause then approve with edited text
        let mut saw_waiting = false;
        while let Ok(ev) = tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv()).await
        {
            match ev {
                Ok(WorkflowStreamEvent::NodeWaitingApproval { node_id, .. }) => {
                    assert_eq!(node_id, "yes_gate");
                    saw_waiting = true;
                    assert!(state.workflow_rt.resolve_approval(
                        &run.id,
                        &node_id,
                        WorkflowApprovalPayload {
                            approved: true,
                            edited_text: Some("已人工放行修复方案".into()),
                        }
                    ));
                }
                Ok(WorkflowStreamEvent::RunFinished { status, .. }) => {
                    assert_eq!(status, "succeeded");
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_waiting);
        let final_run = state.db.get_workflow_run(&run.id).await.unwrap().unwrap();
        assert_eq!(final_run.status, "succeeded");
        assert_eq!(final_run.node_states["no_out"].status, "skipped");
        assert_eq!(final_run.outputs["yes_gate"]["text"], "已人工放行修复方案");
    }
}
