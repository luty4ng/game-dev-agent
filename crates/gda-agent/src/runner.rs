//! Core pure-Rust Agent Loop state machine.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dashmap::DashMap;
use futures::StreamExt;
use gda_core::{
    AgentStreamEvent, ApiMode, ApprovalDecision, AttachmentRef, ContentBlock, FinishReason,
    GdaError, Message, MessageRole, PermissionMode, Result, SessionStatus, SkillInfo, TokenUsage,
    ToolExecStatus, ToolExecution, new_id, now_ms,
};
use gda_llm::{LlmProvider, LlmRequest, LlmStreamChunk, LlmToolCall, OpenAiCompatProvider};
use gda_storage::{HybridRuntimeStore, RuntimeStore, SecretStore, SqliteStore};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use crate::context::{assemble_llm_messages, build_system_prompt, compact_session_messages};
use crate::dispatcher::{ApprovalHub, ToolDispatcher, ToolExecContext, ToolOutputChunk};

/// Request payload to launch a new agent run on a session.
#[derive(Debug, Clone)]
pub struct StartRunInput {
    pub session_id: String,
    pub prompt: String,
    pub attachments: Vec<AttachmentRef>,
    pub model_id: Option<String>,
    pub permission_mode: Option<PermissionMode>,
    pub enabled_skills: Vec<SkillInfo>,
    pub activated_skill_bodies: Vec<(String, String)>,
}

/// Active run metadata returned to callers.
#[derive(Debug, Clone)]
pub struct StartedRun {
    pub run_id: String,
    pub user_msg_id: String,
}

/// Orchestrates agent runs, streaming persistence, tool dispatch, approvals, and cancellation.
pub struct AgentRunner {
    db: SqliteStore,
    runtime: Arc<HybridRuntimeStore>,
    secrets: Arc<dyn SecretStore>,
    dispatcher: Arc<dyn ToolDispatcher>,
    approvals: Arc<ApprovalHub>,
    active_cancels: DashMap<String, CancellationToken>,
    session_active_run: DashMap<String, String>,
    /// Optional injected LLM provider override for deterministic automated testing.
    override_provider: Option<Arc<dyn LlmProvider>>,
}

impl AgentRunner {
    /// Creates a production [`AgentRunner`].
    #[must_use]
    pub fn new(
        db: SqliteStore,
        runtime: Arc<HybridRuntimeStore>,
        secrets: Arc<dyn SecretStore>,
        dispatcher: Arc<dyn ToolDispatcher>,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            runtime,
            secrets,
            dispatcher,
            approvals: ApprovalHub::new(),
            active_cancels: DashMap::new(),
            session_active_run: DashMap::new(),
            override_provider: None,
        })
    }

    /// Creates an [`AgentRunner`] with a mocked [`LlmProvider`] for unit/integration tests.
    #[must_use]
    pub fn with_mock_provider(
        db: SqliteStore,
        runtime: Arc<HybridRuntimeStore>,
        secrets: Arc<dyn SecretStore>,
        dispatcher: Arc<dyn ToolDispatcher>,
        provider: Arc<dyn LlmProvider>,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            runtime,
            secrets,
            dispatcher,
            approvals: ApprovalHub::new(),
            active_cancels: DashMap::new(),
            session_active_run: DashMap::new(),
            override_provider: Some(provider),
        })
    }

    /// Returns the active `run_id` for a session if one is currently executing.
    #[must_use]
    pub fn active_run_for_session(&self, session_id: &str) -> Option<String> {
        self.session_active_run.get(session_id).map(|v| v.clone())
    }

    /// Signals cancellation for a running agent turn.
    pub async fn cancel_run(&self, run_id: &str) -> Result<()> {
        let _ = self.runtime.signal_cancel(run_id).await;
        if let Some(token) = self.active_cancels.get(run_id) {
            token.cancel();
        }
        Ok(())
    }

    /// Resolves a pending tool approval card.
    pub fn resolve_approval(&self, approval_id: &str, decision: ApprovalDecision) -> Result<()> {
        self.approvals.resolve(approval_id, decision)
    }

    /// Manually compacts a session's older messages into a summary.
    pub async fn compact_session(&self, session_id: &str) -> Result<(Message, i64)> {
        let session = self
            .db
            .get_session(session_id)
            .await?
            .ok_or_else(|| GdaError::NotFound(format!("session {session_id}")))?;
        let (summary, tokens) = compact_session_messages(&self.db, session_id, 6).await?;
        self.db
            .update_session_context(session_id, tokens, session.context_tokens_max)
            .await?;
        Ok((summary, tokens))
    }

    /// Starts an asynchronous agent run on `input.session_id` and returns its `run_id`.
    ///
    /// # Errors
    /// Returns [`GdaError::NotFound`] if the session/model is missing, or [`GdaError::Conflict`]
    /// if another run already holds the session lock.
    pub async fn start_run(self: &Arc<Self>, input: StartRunInput) -> Result<StartedRun> {
        let mut session = self
            .db
            .get_session(&input.session_id)
            .await?
            .ok_or_else(|| GdaError::NotFound(format!("session {}", input.session_id)))?;

        let settings = self.db.load_settings().await.unwrap_or_default();
        let run_id = new_id();

        if !self
            .runtime
            .acquire_session_lock(&session.id, &run_id)
            .await?
        {
            return Err(GdaError::Conflict(
                "session already has an active agent run".to_owned(),
            ));
        }

        // Resolve model & provider
        let effective_model_id = input
            .model_id
            .clone()
            .or_else(|| session.model_id.clone())
            .or_else(|| settings.default_model_id.clone());

        let (model_slug, api_mode, context_max, max_output, provider_client) =
            if let Some(mock) = &self.override_provider {
                (
                    effective_model_id
                        .clone()
                        .unwrap_or_else(|| "mock:model".to_owned()),
                    ApiMode::ChatCompletions,
                    128_000i64,
                    4096i64,
                    Arc::clone(mock),
                )
            } else {
                let model = match effective_model_id.as_deref() {
                    Some(mid) => self.db.get_model(mid).await?,
                    None => self
                        .db
                        .list_models(None)
                        .await?
                        .into_iter()
                        .find(|m| m.enabled),
                };
                let Some(model) = model else {
                    let _ = self
                        .runtime
                        .release_session_lock(&session.id, &run_id)
                        .await;
                    return Err(GdaError::InvalidInput(
                        "未配置可用模型，请先在「设置 -> Providers & Models」配置 API Key 与模型"
                            .to_owned(),
                    ));
                };

                let provider_cfg = self
                    .db
                    .get_provider(&model.provider_id)
                    .await?
                    .ok_or_else(|| GdaError::NotFound(format!("provider {}", model.provider_id)))?;

                let secret = provider_cfg
                    .api_key_ref
                    .as_deref()
                    .and_then(|r| self.secrets.get_secret(r).ok().flatten())
                    .filter(|s| !s.trim().is_empty());

                let client = OpenAiCompatProvider::new(
                    &provider_cfg.base_url,
                    secret.as_deref(),
                    &provider_cfg.extra_headers,
                )?;
                session.provider_id = Some(provider_cfg.id);
                session.model_id = Some(model.id.clone());
                (
                    model.model_slug,
                    model.api_mode,
                    model.context_window,
                    model.max_output_tokens,
                    Arc::new(client) as Arc<dyn LlmProvider>,
                )
            };

        if let Some(pm) = input.permission_mode {
            session.permission_mode = pm;
        }
        session.context_tokens_max = context_max;
        session.status = SessionStatus::Running;
        // Auto-title untitled sessions from first user prompt
        if session.title == "新会话"
            || session.title == "New Chat"
            || session.title.trim().is_empty()
        {
            let first_line = input.prompt.lines().next().unwrap_or("新会话").trim();
            let truncated: String = first_line.chars().take(42).collect();
            if !truncated.is_empty() {
                session.title = truncated;
            }
        }
        session.updated_at = now_ms();
        self.db.upsert_session(&session).await?;

        // Persist user message immediately
        let mut user_blocks = Vec::new();
        if !input.prompt.is_empty() {
            user_blocks.push(ContentBlock::Text {
                text: input.prompt.clone(),
            });
        }
        for att in &input.attachments {
            if att.kind == "image"
                && let Some(url) = &att.data_url
            {
                user_blocks.push(ContentBlock::Image {
                    data_url: url.clone(),
                    mime_type: att.mime_type.clone(),
                    name: Some(att.name.clone()),
                });
            } else {
                user_blocks.push(ContentBlock::FileRef {
                    path: att.path.clone().unwrap_or_else(|| att.name.clone()),
                    name: att.name.clone(),
                    snippet: att.text_snippet.clone(),
                });
            }
        }

        let user_msg = Message {
            id: new_id(),
            session_id: session.id.clone(),
            parent_msg_id: None,
            role: MessageRole::User,
            content: user_blocks,
            reasoning_text: None,
            usage: None,
            is_compacted: false,
            created_at: now_ms(),
        };
        self.db.insert_message(&user_msg).await?;

        let cancel_token = CancellationToken::new();
        self.active_cancels
            .insert(run_id.clone(), cancel_token.clone());
        self.session_active_run
            .insert(session.id.clone(), run_id.clone());

        let runner = Arc::clone(self);
        let run_id_clone = run_id.clone();
        let session_id = session.id.clone();
        let project_id = session.project_id.clone();
        let permission_mode = session.permission_mode;

        tokio::spawn(async move {
            runner
                .execute_loop(LoopArgs {
                    run_id: run_id_clone,
                    session_id,
                    project_id,
                    permission_mode,
                    model_slug,
                    api_mode,
                    context_max,
                    max_output: u32::try_from(max_output.clamp(256, 65_536)).unwrap_or(8192),
                    max_steps: settings.max_agent_steps.clamp(1, 100),
                    auto_compact_threshold: settings.auto_compact_threshold,
                    max_retries: settings.provider_max_retries,
                    preferred_shell: settings.preferred_shell,
                    enabled_skills: input.enabled_skills,
                    activated_skill_bodies: input.activated_skill_bodies,
                    provider: provider_client,
                    cancel: cancel_token,
                })
                .await;
        });

        Ok(StartedRun {
            run_id,
            user_msg_id: user_msg.id,
        })
    }

    async fn emit(&self, run_id: &str, event: AgentStreamEvent) {
        if let Err(err) = self.runtime.append_run_event(run_id, &event).await {
            warn!(run_id = %run_id, error = %err, "failed to emit stream event");
        }
    }

    async fn execute_loop(self: Arc<Self>, args: LoopArgs) {
        let project = match args.project_id.as_deref() {
            Some(pid) => self.db.get_project(pid).await.ok().flatten(),
            None => None,
        };

        let tool_ctx = ToolExecContext {
            session_id: args.session_id.clone(),
            project_id: args.project_id.clone(),
            workspace_root: project.as_ref().map(|p| PathBuf::from(&p.root_path)),
            preferred_shell: args.preferred_shell.clone(),
            ignore_patterns: project
                .as_ref()
                .map(|p| p.ignore_patterns.clone())
                .unwrap_or_default(),
        };

        let mut finish_reason = FinishReason::Stop;
        let mut finish_error: Option<String> = None;

        for step in 0..args.max_steps {
            if args.cancel.is_cancelled()
                || self
                    .runtime
                    .is_cancelled(&args.run_id)
                    .await
                    .unwrap_or(false)
            {
                finish_reason = FinishReason::Cancelled;
                break;
            }

            let assistant_msg_id = new_id();
            if step == 0 {
                self.emit(
                    &args.run_id,
                    AgentStreamEvent::RunStarted {
                        run_id: args.run_id.clone(),
                        session_id: args.session_id.clone(),
                        assistant_msg_id: assistant_msg_id.clone(),
                    },
                )
                .await;
            }

            // Assemble context & check auto-compaction
            let history = match self.db.list_messages(&args.session_id).await {
                Ok(h) => h,
                Err(err) => {
                    finish_reason = FinishReason::Error;
                    finish_error = Some(err.to_string());
                    break;
                }
            };
            let system_prompt = build_system_prompt(
                project.as_ref(),
                &args.enabled_skills,
                &args.activated_skill_bodies,
            );
            let (mut llm_messages, mut estimated_tokens) =
                assemble_llm_messages(system_prompt.clone(), &history);

            let threshold_tokens =
                (args.context_max as f64 * f64::from(args.auto_compact_threshold)) as i64;
            let mut compacted_now = false;
            if estimated_tokens > threshold_tokens
                && history.len() > 8
                && let Ok((_, new_tokens)) =
                    compact_session_messages(&self.db, &args.session_id, 6).await
                && let Ok(reloaded) = self.db.list_messages(&args.session_id).await
            {
                let (msgs, est) = assemble_llm_messages(system_prompt, &reloaded);
                llm_messages = msgs;
                estimated_tokens = est.max(new_tokens);
                compacted_now = true;
            }

            let _ = self
                .db
                .update_session_context(&args.session_id, estimated_tokens, args.context_max)
                .await;
            self.emit(
                &args.run_id,
                AgentStreamEvent::ContextUsage {
                    used_tokens: estimated_tokens,
                    max_tokens: args.context_max,
                    compacted: if compacted_now { Some(true) } else { None },
                },
            )
            .await;

            // Create placeholder assistant message in SQLite
            let placeholder_msg = Message {
                id: assistant_msg_id.clone(),
                session_id: args.session_id.clone(),
                parent_msg_id: None,
                role: MessageRole::Assistant,
                content: Vec::new(),
                reasoning_text: None,
                usage: None,
                is_compacted: false,
                created_at: now_ms(),
            };
            let _ = self.db.insert_message(&placeholder_msg).await;

            let tools = self.dispatcher.list_tools(&tool_ctx).await;
            let llm_req = LlmRequest {
                model_slug: args.model_slug.clone(),
                api_mode: args.api_mode,
                messages: llm_messages,
                tools,
                max_output_tokens: Some(args.max_output),
                temperature: None,
                max_retries: args.max_retries,
            };

            let mut stream = match args
                .provider
                .stream_turn(llm_req, args.cancel.clone())
                .await
            {
                Ok(s) => s,
                Err(GdaError::Cancelled(_)) => {
                    finish_reason = FinishReason::Cancelled;
                    break;
                }
                Err(err) => {
                    error!(run_id = %args.run_id, error = %err, "LLM call failed");
                    finish_reason = FinishReason::Error;
                    finish_error = Some(err.to_string());
                    break;
                }
            };

            let mut text_acc = String::new();
            let mut thinking_acc = String::new();
            let mut usage_acc: Option<TokenUsage> = None;
            let mut raw_tool_calls: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
            let mut stream_aborted = false;

            while let Some(chunk_res) = stream.next().await {
                match chunk_res {
                    Ok(LlmStreamChunk::ThinkingDelta(delta)) => {
                        thinking_acc.push_str(&delta);
                        self.emit(&args.run_id, AgentStreamEvent::ThinkingDelta { delta })
                            .await;
                    }
                    Ok(LlmStreamChunk::TextDelta(delta)) => {
                        text_acc.push_str(&delta);
                        self.emit(&args.run_id, AgentStreamEvent::TextDelta { delta })
                            .await;
                    }
                    Ok(LlmStreamChunk::ToolCallDelta {
                        index,
                        call_id,
                        name,
                        arguments_delta,
                    }) => {
                        let entry = raw_tool_calls
                            .entry(index)
                            .or_insert_with(|| (new_id(), String::new(), String::new()));
                        if let Some(cid) = call_id.filter(|s| !s.is_empty()) {
                            entry.0 = cid;
                        }
                        if let Some(n) = name.filter(|s| !s.is_empty()) {
                            entry.1.push_str(&n);
                        }
                        entry.2.push_str(&arguments_delta);
                    }
                    Ok(LlmStreamChunk::Usage(u)) => {
                        usage_acc = Some(u);
                        let total = u.prompt_tokens + u.completion_tokens;
                        if total > 0 {
                            let _ = self
                                .db
                                .update_session_context(&args.session_id, total, args.context_max)
                                .await;
                            self.emit(
                                &args.run_id,
                                AgentStreamEvent::ContextUsage {
                                    used_tokens: total,
                                    max_tokens: args.context_max,
                                    compacted: None,
                                },
                            )
                            .await;
                        }
                    }
                    Ok(LlmStreamChunk::Done) => break,
                    Err(GdaError::Cancelled(_)) => {
                        finish_reason = FinishReason::Cancelled;
                        stream_aborted = true;
                        break;
                    }
                    Err(err) => {
                        finish_reason = FinishReason::Error;
                        finish_error = Some(err.to_string());
                        stream_aborted = true;
                        break;
                    }
                }
            }

            // Assemble assistant blocks
            let mut assistant_blocks = Vec::new();
            if !thinking_acc.is_empty() {
                assistant_blocks.push(ContentBlock::Thinking {
                    text: thinking_acc.clone(),
                });
            }
            if !text_acc.is_empty() {
                assistant_blocks.push(ContentBlock::Text {
                    text: text_acc.clone(),
                });
            }

            let parsed_calls: Vec<LlmToolCall> = raw_tool_calls
                .into_values()
                .filter(|(_, name, _)| !name.is_empty())
                .map(|(call_id, name, arguments_json)| LlmToolCall {
                    call_id,
                    name,
                    arguments_json,
                })
                .collect();

            let mut prepared_calls = Vec::with_capacity(parsed_calls.len());
            for tc in parsed_calls {
                let tool_exec_id = new_id();
                let args_val: Value = serde_json::from_str(&tc.arguments_json)
                    .unwrap_or_else(|_| serde_json::json!({ "raw": tc.arguments_json }));
                let meta = self
                    .dispatcher
                    .inspect_call(&tc.name, &args_val, &tool_ctx)
                    .await;

                assistant_blocks.push(ContentBlock::ToolUse {
                    tool_exec_id: tool_exec_id.clone(),
                    call_id: tc.call_id.clone(),
                    source: meta.source,
                    server_name: meta.server_name.clone(),
                    tool_name: tc.name.clone(),
                    arguments: args_val.clone(),
                });

                prepared_calls.push((tool_exec_id, tc, args_val, meta));
            }

            let _ = self
                .db
                .update_message_content(
                    &assistant_msg_id,
                    &assistant_blocks,
                    if thinking_acc.is_empty() {
                        None
                    } else {
                        Some(thinking_acc.as_str())
                    },
                    usage_acc.as_ref(),
                )
                .await;

            if stream_aborted {
                break;
            }

            // If no tool calls, normal stop!
            if prepared_calls.is_empty() {
                finish_reason = FinishReason::Stop;
                break;
            }

            // Execute tool calls through PermissionGate -> ApprovalHub -> ToolDispatcher
            let mut tool_result_blocks = Vec::with_capacity(prepared_calls.len());
            for (tool_exec_id, tc, args_val, meta) in prepared_calls {
                let args_preview: String = tc.arguments_json.chars().take(240).collect();
                self.emit(
                    &args.run_id,
                    AgentStreamEvent::ToolCallDetected {
                        tool_exec_id: tool_exec_id.clone(),
                        call_id: tc.call_id.clone(),
                        source: meta.source,
                        server_name: meta.server_name.clone(),
                        tool_name: meta.display_name.clone(),
                        args_preview,
                    },
                )
                .await;

                let mut exec_record = ToolExecution {
                    id: tool_exec_id.clone(),
                    session_id: args.session_id.clone(),
                    message_id: assistant_msg_id.clone(),
                    tool_call_id: tc.call_id.clone(),
                    source: meta.source,
                    server_name: meta.server_name.clone(),
                    tool_name: meta.display_name.clone(),
                    arguments_json: tc.arguments_json.clone(),
                    status: ToolExecStatus::PendingApproval,
                    result_text: None,
                    diff_patch: meta.diff_preview.clone(),
                    started_at: Some(now_ms()),
                    finished_at: None,
                };
                let _ = self.db.upsert_tool_execution(&exec_record).await;

                // Hard block check
                if meta.is_hard_blocked {
                    let msg = format!("Blocked high-risk command: {}", meta.summary);
                    exec_record.status = ToolExecStatus::Rejected;
                    exec_record.result_text = Some(msg.clone());
                    exec_record.finished_at = Some(now_ms());
                    let _ = self.db.upsert_tool_execution(&exec_record).await;
                    self.emit(
                        &args.run_id,
                        AgentStreamEvent::ToolCallFinished {
                            tool_exec_id: tool_exec_id.clone(),
                            status: ToolExecStatus::Rejected,
                            result_preview: msg.clone(),
                            diff_patch: None,
                            duration_ms: 0,
                        },
                    )
                    .await;
                    tool_result_blocks.push(ContentBlock::ToolResult {
                        tool_exec_id,
                        call_id: tc.call_id,
                        status: ToolExecStatus::Rejected,
                        output: msg,
                        diff_patch: None,
                    });
                    continue;
                }

                // Permission check
                let needs_approval = self.approvals.needs_approval(
                    &args.session_id,
                    &tc.name,
                    &meta,
                    args.permission_mode,
                );

                let mut approved = true;
                if needs_approval {
                    let approval_id = new_id();
                    let rx = self.approvals.register(&approval_id);
                    let _ = self
                        .db
                        .update_session_status(&args.session_id, SessionStatus::AwaitingApproval)
                        .await;
                    self.emit(
                        &args.run_id,
                        AgentStreamEvent::ApprovalRequired {
                            approval_id: approval_id.clone(),
                            tool_exec_id: tool_exec_id.clone(),
                            tool_name: meta.display_name.clone(),
                            risk_level: meta.risk_level,
                            summary: meta.summary.clone(),
                            args: args_val.clone(),
                            diff_preview: meta.diff_preview.clone(),
                        },
                    )
                    .await;

                    let decision = tokio::select! {
                        () = args.cancel.cancelled() => {
                            self.approvals.remove_pending(&approval_id);
                            finish_reason = FinishReason::Cancelled;
                            stream_aborted = true;
                            ApprovalDecision::Reject
                        }
                        res = rx => res.unwrap_or(ApprovalDecision::Reject),
                    };

                    let _ = self
                        .db
                        .update_session_status(&args.session_id, SessionStatus::Running)
                        .await;

                    match decision {
                        ApprovalDecision::AllowOnce => approved = true,
                        ApprovalDecision::AllowSession => {
                            self.approvals.allow_for_session(&args.session_id, &tc.name);
                            approved = true;
                        }
                        ApprovalDecision::Reject => approved = false,
                    }
                }

                if stream_aborted {
                    break;
                }

                if !approved {
                    let msg = "User rejected this tool execution.".to_owned();
                    exec_record.status = ToolExecStatus::Rejected;
                    exec_record.result_text = Some(msg.clone());
                    exec_record.finished_at = Some(now_ms());
                    let _ = self.db.upsert_tool_execution(&exec_record).await;
                    self.emit(
                        &args.run_id,
                        AgentStreamEvent::ToolCallFinished {
                            tool_exec_id: tool_exec_id.clone(),
                            status: ToolExecStatus::Rejected,
                            result_preview: msg.clone(),
                            diff_patch: None,
                            duration_ms: 0,
                        },
                    )
                    .await;
                    tool_result_blocks.push(ContentBlock::ToolResult {
                        tool_exec_id,
                        call_id: tc.call_id,
                        status: ToolExecStatus::Rejected,
                        output: msg,
                        diff_patch: None,
                    });
                    continue;
                }

                // Execute tool and stream output chunks
                exec_record.status = ToolExecStatus::Running;
                exec_record.started_at = Some(now_ms());
                let _ = self.db.upsert_tool_execution(&exec_record).await;
                self.emit(
                    &args.run_id,
                    AgentStreamEvent::ToolCallStarted {
                        tool_exec_id: tool_exec_id.clone(),
                    },
                )
                .await;

                let (out_tx, mut out_rx) = mpsc::channel::<ToolOutputChunk>(64);
                let runner_for_out = Arc::clone(&self);
                let run_id_for_out = args.run_id.clone();
                let exec_id_for_out = tool_exec_id.clone();
                let relay_task = tokio::spawn(async move {
                    while let Some(chunk) = out_rx.recv().await {
                        runner_for_out
                            .emit(
                                &run_id_for_out,
                                AgentStreamEvent::ToolCallOutputDelta {
                                    tool_exec_id: exec_id_for_out.clone(),
                                    stream: chunk.stream,
                                    delta: chunk.delta,
                                },
                            )
                            .await;
                    }
                });

                let started = Instant::now();
                let result = self
                    .dispatcher
                    .execute_call(&tc.name, &args_val, &tool_ctx, out_tx, args.cancel.clone())
                    .await;
                let _ = relay_task.await;
                let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);

                let status = if result.succeeded {
                    ToolExecStatus::Succeeded
                } else {
                    ToolExecStatus::Failed
                };
                let preview: String = result.output.chars().take(600).collect();

                exec_record.status = status;
                exec_record.result_text = Some(result.output.clone());
                exec_record.diff_patch = result.diff_patch.clone();
                exec_record.finished_at = Some(now_ms());
                let _ = self.db.upsert_tool_execution(&exec_record).await;

                self.emit(
                    &args.run_id,
                    AgentStreamEvent::ToolCallFinished {
                        tool_exec_id: tool_exec_id.clone(),
                        status,
                        result_preview: preview,
                        diff_patch: result.diff_patch.clone(),
                        duration_ms,
                    },
                )
                .await;

                tool_result_blocks.push(ContentBlock::ToolResult {
                    tool_exec_id,
                    call_id: tc.call_id,
                    status,
                    output: result.output,
                    diff_patch: result.diff_patch,
                });
            }

            if !tool_result_blocks.is_empty() {
                let tool_msg = Message {
                    id: new_id(),
                    session_id: args.session_id.clone(),
                    parent_msg_id: Some(assistant_msg_id),
                    role: MessageRole::Tool,
                    content: tool_result_blocks,
                    reasoning_text: None,
                    usage: None,
                    is_compacted: false,
                    created_at: now_ms(),
                };
                let _ = self.db.insert_message(&tool_msg).await;
            }

            if stream_aborted {
                break;
            }

            if step + 1 >= args.max_steps {
                finish_reason = FinishReason::MaxSteps;
            }
        }

        // Finalize: emit terminal event, update session status, release locks
        self.emit(
            &args.run_id,
            AgentStreamEvent::RunFinished {
                finish_reason,
                error: finish_error,
            },
        )
        .await;

        let final_status = match finish_reason {
            FinishReason::Error => SessionStatus::Error,
            _ => SessionStatus::Idle,
        };
        let _ = self
            .db
            .update_session_status(&args.session_id, final_status)
            .await;
        let _ = self
            .runtime
            .release_session_lock(&args.session_id, &args.run_id)
            .await;
        self.active_cancels.remove(&args.run_id);
        self.session_active_run.remove(&args.session_id);
        info!(run_id = %args.run_id, reason = ?finish_reason, "agent run finalized");
    }
}

struct LoopArgs {
    run_id: String,
    session_id: String,
    project_id: Option<String>,
    permission_mode: PermissionMode,
    model_slug: String,
    api_mode: ApiMode,
    context_max: i64,
    max_output: u32,
    max_steps: u32,
    auto_compact_threshold: f32,
    max_retries: u32,
    preferred_shell: String,
    enabled_skills: Vec<SkillInfo>,
    activated_skill_bodies: Vec<(String, String)>,
    provider: Arc<dyn LlmProvider>,
    cancel: CancellationToken,
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use gda_core::Session;
    use gda_llm::{ConnectionTestResult, LlmChunkStream, RemoteModelInfo};
    use gda_storage::MemorySecretStore;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockProvider {
        turn: AtomicUsize,
    }

    #[async_trait]
    impl LlmProvider for MockProvider {
        async fn stream_turn(
            &self,
            _request: LlmRequest,
            _cancel: CancellationToken,
        ) -> Result<LlmChunkStream> {
            let t = self.turn.fetch_add(1, Ordering::SeqCst);
            let chunks = if t == 0 {
                vec![
                    Ok(LlmStreamChunk::ThinkingDelta(
                        "Checking project.".to_owned(),
                    )),
                    Ok(LlmStreamChunk::TextDelta(
                        "Hello from GameDev Agent!".to_owned(),
                    )),
                    Ok(LlmStreamChunk::Done),
                ]
            } else {
                vec![
                    Ok(LlmStreamChunk::TextDelta("Follow-up.".to_owned())),
                    Ok(LlmStreamChunk::Done),
                ]
            };
            Ok(Box::pin(futures::stream::iter(chunks)))
        }

        async fn list_models(&self) -> Result<Vec<RemoteModelInfo>> {
            Ok(Vec::new())
        }

        async fn test_connection(&self) -> ConnectionTestResult {
            ConnectionTestResult {
                ok: true,
                latency_ms: 1,
                model_count: 1,
                message: "ok".to_owned(),
            }
        }
    }

    #[tokio::test]
    async fn agent_loop_streams_and_persists_assistant_reply() {
        let db = SqliteStore::open_in_memory().await.unwrap();
        let runtime = Arc::new(HybridRuntimeStore::memory_only());
        let secrets = Arc::new(MemorySecretStore::new());
        let dispatcher = Arc::new(crate::dispatcher::EmptyToolDispatcher);
        let provider = Arc::new(MockProvider {
            turn: AtomicUsize::new(0),
        });

        let session = Session {
            id: new_id(),
            project_id: None,
            parent_session_id: None,
            forked_from_msg_id: None,
            title: "新会话".to_owned(),
            permission_mode: PermissionMode::Ask,
            provider_id: None,
            model_id: None,
            status: SessionStatus::Idle,
            archived: false,
            pinned: false,
            context_tokens_used: 0,
            context_tokens_max: 128_000,
            created_at: now_ms(),
            updated_at: now_ms(),
        };
        db.upsert_session(&session).await.unwrap();

        let runner = AgentRunner::with_mock_provider(
            db.clone(),
            Arc::clone(&runtime),
            secrets,
            dispatcher,
            provider,
        );

        let started = runner
            .start_run(StartRunInput {
                session_id: session.id.clone(),
                prompt: "How do I fix URP depth texture?".to_owned(),
                attachments: Vec::new(),
                model_id: None,
                permission_mode: None,
                enabled_skills: Vec::new(),
                activated_skill_bodies: Vec::new(),
            })
            .await
            .unwrap();

        // Wait briefly for mock loop completion
        for _ in 0..40 {
            let evs = runtime
                .read_run_events_since(&started.run_id, None)
                .await
                .unwrap();
            if evs
                .iter()
                .any(|(_, e)| matches!(e, AgentStreamEvent::RunFinished { .. }))
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        let msgs = db.list_messages(&session.id).await.unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].reasoning_text.as_deref(), Some("Checking project."));
        let updated_session = db.get_session(&session.id).await.unwrap().unwrap();
        assert_eq!(updated_session.status, SessionStatus::Idle);
        assert_eq!(updated_session.title, "How do I fix URP depth texture?");
    }

    #[tokio::test]
    async fn agent_loop_pauses_for_approval_in_ask_mode_and_executes_after_allow() {
        use crate::dispatcher::ToolCallMeta;
        use gda_core::{RiskLevel, ToolSource};

        struct ToolCallMockProvider {
            turn: AtomicUsize,
        }

        #[async_trait]
        impl LlmProvider for ToolCallMockProvider {
            async fn stream_turn(
                &self,
                _request: LlmRequest,
                _cancel: CancellationToken,
            ) -> Result<LlmChunkStream> {
                let t = self.turn.fetch_add(1, Ordering::SeqCst);
                let chunks = if t == 0 {
                    vec![
                        Ok(LlmStreamChunk::ToolCallDelta {
                            index: 0,
                            call_id: Some("call_1".to_owned()),
                            name: Some("write_file".to_owned()),
                            arguments_delta: "{\"path\":\"a.cs\",\"content\":\"// ok\"}".to_owned(),
                        }),
                        Ok(LlmStreamChunk::Done),
                    ]
                } else {
                    vec![
                        Ok(LlmStreamChunk::TextDelta("File written!".to_owned())),
                        Ok(LlmStreamChunk::Done),
                    ]
                };
                Ok(Box::pin(futures::stream::iter(chunks)))
            }

            async fn list_models(&self) -> Result<Vec<RemoteModelInfo>> {
                Ok(Vec::new())
            }

            async fn test_connection(&self) -> ConnectionTestResult {
                ConnectionTestResult {
                    ok: true,
                    latency_ms: 1,
                    model_count: 1,
                    message: "ok".to_owned(),
                }
            }
        }

        struct FakeWriteDispatcher;

        #[async_trait]
        impl ToolDispatcher for FakeWriteDispatcher {
            async fn list_tools(&self, _ctx: &ToolExecContext) -> Vec<gda_llm::LlmToolDef> {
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
                    risk_level: RiskLevel::Medium,
                    is_read_only: false,
                    is_workspace_edit: true,
                    is_hard_blocked: false,
                    summary: "write a.cs".to_owned(),
                    diff_preview: Some("+ // ok".to_owned()),
                }
            }

            async fn execute_call(
                &self,
                _tool_name: &str,
                _args: &Value,
                _ctx: &ToolExecContext,
                _output_tx: mpsc::Sender<ToolOutputChunk>,
                _cancel: CancellationToken,
            ) -> crate::dispatcher::ToolRunResult {
                crate::dispatcher::ToolRunResult {
                    succeeded: true,
                    output: "Wrote a.cs".to_owned(),
                    diff_patch: Some("+ // ok".to_owned()),
                }
            }
        }

        let db = SqliteStore::open_in_memory().await.unwrap();
        let runtime = Arc::new(HybridRuntimeStore::memory_only());
        let secrets = Arc::new(MemorySecretStore::new());
        let runner = AgentRunner::with_mock_provider(
            db.clone(),
            Arc::clone(&runtime),
            secrets,
            Arc::new(FakeWriteDispatcher),
            Arc::new(ToolCallMockProvider {
                turn: AtomicUsize::new(0),
            }),
        );

        let session = Session {
            id: new_id(),
            project_id: None,
            parent_session_id: None,
            forked_from_msg_id: None,
            title: "Approval Test".to_owned(),
            permission_mode: PermissionMode::Ask,
            provider_id: None,
            model_id: None,
            status: SessionStatus::Idle,
            archived: false,
            pinned: false,
            context_tokens_used: 0,
            context_tokens_max: 128_000,
            created_at: now_ms(),
            updated_at: now_ms(),
        };
        db.upsert_session(&session).await.unwrap();

        let started = runner
            .start_run(StartRunInput {
                session_id: session.id.clone(),
                prompt: "Write a.cs".to_owned(),
                attachments: Vec::new(),
                model_id: None,
                permission_mode: Some(PermissionMode::Ask),
                enabled_skills: Vec::new(),
                activated_skill_bodies: Vec::new(),
            })
            .await
            .unwrap();

        // Wait for ApprovalRequired event and approve it
        let mut approved = false;
        for _ in 0..60 {
            let evs = runtime
                .read_run_events_since(&started.run_id, None)
                .await
                .unwrap();
            if !approved {
                for (_, ev) in &evs {
                    if let AgentStreamEvent::ApprovalRequired { approval_id, .. } = ev {
                        runner
                            .resolve_approval(approval_id, ApprovalDecision::AllowOnce)
                            .unwrap();
                        approved = true;
                    }
                }
            }
            if evs
                .iter()
                .any(|(_, e)| matches!(e, AgentStreamEvent::RunFinished { .. }))
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }

        assert!(approved, "Ask mode must emit ApprovalRequired");
        let execs = db.list_tool_executions(&session.id).await.unwrap();
        assert_eq!(execs.len(), 1);
        assert_eq!(execs[0].status, ToolExecStatus::Succeeded);
    }
}
