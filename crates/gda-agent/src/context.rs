//! Context assembly and automatic/manual conversation compaction.

use gda_core::{
    ContentBlock, EngineHint, Message, MessageRole, Project, SkillInfo, new_id, now_ms,
};
use gda_llm::{LlmMessage, LlmToolCall, estimate_tokens};
use gda_storage::SqliteStore;

/// Builds the game-development system prompt with workspace metadata and progressive skill index.
#[must_use]
pub fn build_system_prompt(
    project: Option<&Project>,
    enabled_skills: &[SkillInfo],
    activated_skill_bodies: &[(String, String)],
) -> String {
    let mut prompt = String::from(
        "You are GameDev Agent, an expert desktop AI engineering workbench built for Windows game developers.\n\
         - Be precise, practical, and concise. Prefer concrete fixes, verifiable commands, and minimal safe diffs.\n\
         - When inspecting files or running commands, always respect workspace boundaries and avoid scanning binary caches.\n\
         - When referencing files, use paths relative to the workspace root when inside a project.\n",
    );

    if let Some(proj) = project {
        let engine_label = match proj.engine_hint {
            EngineHint::Unity => "Unity (C# / URP / HDRP / ShaderLab)",
            EngineHint::Unreal => "Unreal Engine (C++ / UBT / Blueprints / HLSL)",
            EngineHint::Godot => "Godot (GDScript / C# / GLSL)",
            EngineHint::Web => "Web Game (TypeScript / WebGL / Canvas)",
            EngineHint::Generic => "General Game Project",
        };
        prompt.push_str(&format!(
            "\n## Active Project Workspace\n- Name: {}\n- Root Path: {}\n- Detected Engine: {}\n",
            proj.name, proj.root_path, engine_label
        ));
    }

    if !enabled_skills.is_empty() {
        prompt.push_str("\n## Available Skills (Progressive Disclosure)\n");
        prompt.push_str(
            "Call `read_skill` with the skill name when a task matches a skill's description:\n",
        );
        for sk in enabled_skills {
            prompt.push_str(&format!("- `{}`: {}\n", sk.name, sk.description));
        }
    }

    if !activated_skill_bodies.is_empty() {
        prompt.push_str("\n## Explicitly Activated Skills For This Turn\n");
        for (name, body) in activated_skill_bodies {
            prompt.push_str(&format!("### Skill: {name}\n{body}\n\n"));
        }
    }

    prompt
}

/// Converts persisted non-compacted SQLite messages into normalized [`LlmMessage`] items
/// and returns the estimated total token count.
#[must_use]
pub fn assemble_llm_messages(system_prompt: String, history: &[Message]) -> (Vec<LlmMessage>, i64) {
    let mut out = Vec::with_capacity(history.len() + 1);
    let mut tokens = estimate_tokens(&system_prompt);
    out.push(LlmMessage::System {
        content: system_prompt,
    });

    for msg in history {
        if msg.is_compacted {
            continue;
        }
        match msg.role {
            MessageRole::System => {
                let text = extract_text(&msg.content);
                if !text.is_empty() {
                    tokens += estimate_tokens(&text);
                    out.push(LlmMessage::System { content: text });
                }
            }
            MessageRole::Summary => {
                let text = extract_text(&msg.content);
                if !text.is_empty() {
                    let wrapped = format!("[Compacted Conversation Summary]\n{text}");
                    tokens += estimate_tokens(&wrapped);
                    out.push(LlmMessage::System { content: wrapped });
                }
            }
            MessageRole::User => {
                let mut text_parts = Vec::new();
                let mut image_urls = Vec::new();
                for block in &msg.content {
                    match block {
                        ContentBlock::Text { text } => text_parts.push(text.clone()),
                        ContentBlock::FileRef {
                            path,
                            name,
                            snippet,
                        } => {
                            if let Some(s) = snippet {
                                text_parts.push(format!(
                                    "\n[Attached File: {name} ({path})]\n```\n{s}\n```"
                                ));
                            } else {
                                text_parts.push(format!("\n[Referenced File: {name} ({path})]"));
                            }
                        }
                        ContentBlock::Image { data_url, .. } => {
                            image_urls.push(data_url.clone());
                            tokens += 512;
                        }
                        _ => {}
                    }
                }
                let content = text_parts.join("\n");
                tokens += estimate_tokens(&content);
                out.push(LlmMessage::User {
                    content,
                    image_urls,
                });
            }
            MessageRole::Assistant => {
                let text = extract_text(&msg.content);
                let tool_calls: Vec<LlmToolCall> = msg
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::ToolUse {
                            call_id,
                            tool_name,
                            arguments,
                            ..
                        } => Some(LlmToolCall {
                            call_id: call_id.clone(),
                            name: tool_name.clone(),
                            arguments_json: arguments.to_string(),
                        }),
                        _ => None,
                    })
                    .collect();
                tokens += estimate_tokens(&text);
                for tc in &tool_calls {
                    tokens += estimate_tokens(&tc.name) + estimate_tokens(&tc.arguments_json);
                }
                if !text.is_empty() || !tool_calls.is_empty() {
                    out.push(LlmMessage::Assistant {
                        content: text,
                        tool_calls,
                    });
                }
            }
            MessageRole::Tool => {
                for block in &msg.content {
                    if let ContentBlock::ToolResult {
                        call_id, output, ..
                    } = block
                    {
                        tokens += estimate_tokens(output);
                        out.push(LlmMessage::Tool {
                            call_id: call_id.clone(),
                            content: output.clone(),
                        });
                    }
                }
            }
        }
    }

    (out, tokens)
}

/// Extracts concatenated plain text from content blocks.
#[must_use]
pub fn extract_text(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Deterministically compacts older messages in a session while preserving the most recent turns.
///
/// # Errors
/// Returns an error if SQLite persistence fails.
pub async fn compact_session_messages(
    db: &SqliteStore,
    session_id: &str,
    keep_recent: usize,
) -> gda_core::Result<(Message, i64)> {
    let messages = db.list_messages(session_id).await?;
    let active: Vec<Message> = messages
        .into_iter()
        .filter(|m| !m.is_compacted && m.role != MessageRole::Summary)
        .collect();

    if active.len() <= keep_recent {
        let fallback_summary = Message {
            id: new_id(),
            session_id: session_id.to_owned(),
            parent_msg_id: None,
            role: MessageRole::Summary,
            content: vec![ContentBlock::Text {
                text: "当前上下文已处于精简状态，无需压缩更早轮次。".to_owned(),
            }],
            reasoning_text: None,
            usage: None,
            is_compacted: false,
            created_at: now_ms(),
        };
        let used = estimate_history_tokens(&active);
        return Ok((fallback_summary, used));
    }

    let split_idx = active.len().saturating_sub(keep_recent);
    let to_compact = &active[..split_idx];
    let kept = &active[split_idx..];

    let mut summary_lines = Vec::new();
    summary_lines.push(format!(
        "已压缩前 {} 条历史消息的关键上下文：",
        to_compact.len()
    ));
    for m in to_compact {
        let role_tag = match m.role {
            MessageRole::User => "User",
            MessageRole::Assistant => "Assistant",
            MessageRole::Tool => "Tool",
            MessageRole::System => "System",
            MessageRole::Summary => "Summary",
        };
        let mut snippet = extract_text(&m.content);
        if snippet.is_empty() {
            for b in &m.content {
                if let ContentBlock::ToolUse { tool_name, .. } = b {
                    snippet = format!("[called tool `{tool_name}`]");
                    break;
                }
                if let ContentBlock::ToolResult { status, output, .. } = b {
                    let preview: String = output.chars().take(120).collect();
                    snippet = format!("[tool {:?}: {preview}]", status);
                    break;
                }
            }
        }
        let compact_line: String = snippet.replace('\n', " ").chars().take(180).collect();
        if !compact_line.is_empty() {
            summary_lines.push(format!("- {role_tag}: {compact_line}"));
        }
    }

    let summary_text = summary_lines.join("\n");
    let compact_ids: Vec<String> = to_compact.iter().map(|m| m.id.clone()).collect();
    db.mark_messages_compacted(&compact_ids).await?;

    let summary_msg = Message {
        id: new_id(),
        session_id: session_id.to_owned(),
        parent_msg_id: None,
        role: MessageRole::Summary,
        content: vec![ContentBlock::Text {
            text: summary_text.clone(),
        }],
        reasoning_text: None,
        usage: None,
        is_compacted: false,
        created_at: now_ms(),
    };
    db.insert_message(&summary_msg).await?;

    let new_tokens = estimate_tokens(&summary_text) + estimate_history_tokens(kept);
    Ok((summary_msg, new_tokens))
}

fn estimate_history_tokens(msgs: &[Message]) -> i64 {
    msgs.iter()
        .map(|m| estimate_tokens(&extract_text(&m.content)))
        .sum()
}
