//! OpenAI-compatible & Responses API provider powered by `async-openai` with BYOK tolerance.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use async_openai::Client;
use async_openai::config::OpenAIConfig;
use async_trait::async_trait;
use futures::StreamExt;
use gda_core::{ApiMode, GdaError, Result, TokenUsage};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::provider::{
    ConnectionTestResult, LlmChunkStream, LlmMessage, LlmProvider, LlmRequest, LlmStreamChunk,
    RemoteModelInfo,
};

/// OpenAI-compatible provider supporting Chat Completions, Responses API, custom Base URL,
/// extra headers, DeepSeek `reasoning_content`, and exponential backoff retries.
#[derive(Clone)]
pub struct OpenAiCompatProvider {
    client: Client<OpenAIConfig>,
    base_url: String,
}

impl OpenAiCompatProvider {
    /// Builds a new OpenAI-compatible BYOK provider client.
    ///
    /// # Errors
    /// Returns [`GdaError::Llm`] if custom headers or the HTTP client cannot be constructed.
    pub fn new(
        base_url: &str,
        api_key: Option<&str>,
        extra_headers: &BTreeMap<String, String>,
    ) -> Result<Self> {
        let normalized_base = base_url.trim().trim_end_matches('/').to_owned();
        let key_value = api_key.unwrap_or("gda-no-key");

        let mut default_headers = HeaderMap::new();
        for (k, v) in extra_headers {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.trim().as_bytes()),
                HeaderValue::from_str(v.trim()),
            ) {
                default_headers.insert(name, val);
            }
        }

        let http_client = reqwest::Client::builder()
            .default_headers(default_headers)
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| GdaError::Llm(format!("building reqwest client: {e}")))?;

        let cfg = OpenAIConfig::new()
            .with_api_base(&normalized_base)
            .with_api_key(key_value);

        let client = Client::with_config(cfg).with_http_client(http_client);
        Ok(Self {
            client,
            base_url: normalized_base,
        })
    }

    async fn open_chat_stream(
        &self,
        request: &LlmRequest,
    ) -> Result<
        std::pin::Pin<
            Box<
                dyn futures::Stream<
                        Item = std::result::Result<Value, async_openai::error::OpenAIError>,
                    > + Send,
            >,
        >,
    > {
        let payload = build_chat_payload(request);
        let stream = self
            .client
            .chat()
            .create_stream_byot::<Value, Value>(payload)
            .await
            .map_err(|e| GdaError::Llm(format!("chat stream error: {e}")))?;
        Ok(stream)
    }

    async fn open_responses_stream(
        &self,
        request: &LlmRequest,
    ) -> Result<
        std::pin::Pin<
            Box<
                dyn futures::Stream<
                        Item = std::result::Result<Value, async_openai::error::OpenAIError>,
                    > + Send,
            >,
        >,
    > {
        let payload = build_responses_payload(request);
        let stream = self
            .client
            .responses()
            .create_stream_byot::<Value, Value>(payload)
            .await
            .map_err(|e| GdaError::Llm(format!("responses stream error: {e}")))?;
        Ok(stream)
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    async fn stream_turn(
        &self,
        request: LlmRequest,
        cancel: CancellationToken,
    ) -> Result<LlmChunkStream> {
        let max_retries = request.max_retries.min(5);
        let mut attempt = 0u32;

        let raw_stream = loop {
            if cancel.is_cancelled() {
                return Err(GdaError::Cancelled("cancelled before LLM call".to_owned()));
            }
            let res = match request.api_mode {
                ApiMode::ChatCompletions => self.open_chat_stream(&request).await,
                ApiMode::Responses => self.open_responses_stream(&request).await,
            };
            match res {
                Ok(s) => break s,
                Err(err) if attempt < max_retries && is_retryable_error(&err.to_string()) => {
                    attempt += 1;
                    let backoff = Duration::from_millis(500 * u64::from(1u32 << attempt.min(4)));
                    warn!(
                        attempt = attempt,
                        backoff_ms = backoff.as_millis(),
                        error = %err,
                        "retryable LLM error; backing off"
                    );
                    tokio::select! {
                        () = cancel.cancelled() => {
                            return Err(GdaError::Cancelled("cancelled during retry backoff".to_owned()));
                        }
                        () = tokio::time::sleep(backoff) => {}
                    }
                }
                Err(err) => return Err(err),
            }
        };

        let (tx, rx) = mpsc::channel::<Result<LlmStreamChunk>>(128);
        let api_mode = request.api_mode;

        tokio::spawn(async move {
            let mut stream = raw_stream;
            let mut responses_tool_indices: BTreeMap<String, usize> = BTreeMap::new();
            let mut next_tool_idx = 0usize;

            loop {
                let next_item = tokio::select! {
                    () = cancel.cancelled() => {
                        let _ = tx.send(Err(GdaError::Cancelled("LLM stream cancelled".to_owned()))).await;
                        return;
                    }
                    item = stream.next() => item,
                };

                let Some(item) = next_item else {
                    let _ = tx.send(Ok(LlmStreamChunk::Done)).await;
                    return;
                };

                match item {
                    Ok(chunk_json) => {
                        let parsed = match api_mode {
                            ApiMode::ChatCompletions => parse_chat_chunk(&chunk_json),
                            ApiMode::Responses => parse_responses_chunk(
                                &chunk_json,
                                &mut responses_tool_indices,
                                &mut next_tool_idx,
                            ),
                        };
                        for chunk in parsed {
                            if tx.send(Ok(chunk)).await.is_err() {
                                return;
                            }
                        }
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        // Some OpenAI-compatible proxies emit trailing malformed keepalive frames; ignore empty EOF
                        if msg.contains("Stream ended") {
                            let _ = tx.send(Ok(LlmStreamChunk::Done)).await;
                        } else {
                            let _ = tx.send(Err(GdaError::Llm(msg))).await;
                        }
                        return;
                    }
                }
            }
        });

        Ok(Box::pin(ReceiverStream::new(rx)))
    }

    async fn list_models(&self) -> Result<Vec<RemoteModelInfo>> {
        let raw: Value = self
            .client
            .models()
            .list_byot::<Value>()
            .await
            .map_err(|e| GdaError::Llm(format!("listing models from {}: {e}", self.base_url)))?;

        let items = raw
            .get("data")
            .and_then(Value::as_array)
            .or_else(|| raw.as_array())
            .cloned()
            .unwrap_or_default();

        let mut models = Vec::with_capacity(items.len());
        for item in items {
            let Some(slug) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let lower = slug.to_ascii_lowercase();
            let supports_reasoning = lower.contains("reasoner")
                || lower.contains("r1")
                || lower.starts_with("o1")
                || lower.starts_with("o3")
                || lower.starts_with("o4")
                || lower.contains("thinking");
            let supports_vision = lower.contains("gpt-4")
                || lower.contains("gpt-5")
                || lower.contains("claude")
                || lower.contains("gemini")
                || lower.contains("vision")
                || lower.contains("vl");
            let context_window = item
                .get("context_length")
                .or_else(|| item.get("context_window"))
                .and_then(Value::as_i64)
                .unwrap_or(128_000);

            models.push(RemoteModelInfo {
                slug: slug.to_owned(),
                display_name: slug.to_owned(),
                supports_vision,
                supports_reasoning,
                context_window,
            });
        }

        models.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(models)
    }

    async fn test_connection(&self) -> ConnectionTestResult {
        let start = Instant::now();
        match self.list_models().await {
            Ok(models) => ConnectionTestResult {
                ok: true,
                latency_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(1),
                model_count: models.len(),
                message: format!("Connected ({} models available)", models.len()),
            },
            Err(err) => ConnectionTestResult {
                ok: false,
                latency_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(1),
                model_count: 0,
                message: err.to_string(),
            },
        }
    }
}

fn is_retryable_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("429")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
        || lower.contains("rate limit")
        || lower.contains("timed out")
        || lower.contains("connection reset")
}

/// Builds a tolerant OpenAI Chat Completions streaming JSON payload.
#[must_use]
pub fn build_chat_payload(request: &LlmRequest) -> Value {
    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|m| match m {
            LlmMessage::System { content } => json!({ "role": "system", "content": content }),
            LlmMessage::User {
                content,
                image_urls,
            } => {
                if image_urls.is_empty() {
                    json!({ "role": "user", "content": content })
                } else {
                    let mut parts = vec![json!({ "type": "text", "text": content })];
                    for url in image_urls {
                        parts.push(json!({
                            "type": "image_url",
                            "image_url": { "url": url }
                        }));
                    }
                    json!({ "role": "user", "content": parts })
                }
            }
            LlmMessage::Assistant {
                content,
                tool_calls,
            } => {
                let mut obj = json!({
                    "role": "assistant",
                    "content": if content.is_empty() && !tool_calls.is_empty() { Value::Null } else { Value::String(content.clone()) }
                });
                if !tool_calls.is_empty() {
                    let calls: Vec<Value> = tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.call_id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": tc.arguments_json,
                                }
                            })
                        })
                        .collect();
                    obj["tool_calls"] = Value::Array(calls);
                }
                obj
            }
            LlmMessage::Tool { call_id, content } => json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": content,
            }),
        })
        .collect();

    let mut payload = json!({
        "model": request.model_slug,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });

    if let Some(max_tokens) = request.max_output_tokens {
        payload["max_tokens"] = json!(max_tokens);
    }
    if let Some(temp) = request.temperature {
        payload["temperature"] = json!(temp);
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        payload["tools"] = Value::Array(tools);
    }

    payload
}

/// Builds an OpenAI Responses API streaming JSON payload.
#[must_use]
pub fn build_responses_payload(request: &LlmRequest) -> Value {
    let mut instructions = String::new();
    let mut input_items: Vec<Value> = Vec::new();

    for m in &request.messages {
        match m {
            LlmMessage::System { content } => {
                if !instructions.is_empty() {
                    instructions.push_str("\n\n");
                }
                instructions.push_str(content);
            }
            LlmMessage::User {
                content,
                image_urls,
            } => {
                let mut parts = vec![json!({ "type": "input_text", "text": content })];
                for url in image_urls {
                    parts.push(json!({ "type": "input_image", "image_url": url }));
                }
                input_items.push(json!({ "role": "user", "content": parts }));
            }
            LlmMessage::Assistant {
                content,
                tool_calls,
            } => {
                if !content.is_empty() {
                    input_items.push(json!({
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": content }]
                    }));
                }
                for tc in tool_calls {
                    input_items.push(json!({
                        "type": "function_call",
                        "call_id": tc.call_id,
                        "name": tc.name,
                        "arguments": tc.arguments_json,
                    }));
                }
            }
            LlmMessage::Tool { call_id, content } => {
                input_items.push(json!({
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": content,
                }));
            }
        }
    }

    let mut payload = json!({
        "model": request.model_slug,
        "input": input_items,
        "stream": true,
    });

    if !instructions.is_empty() {
        payload["instructions"] = json!(instructions);
    }
    if let Some(max_tokens) = request.max_output_tokens {
        payload["max_output_tokens"] = json!(max_tokens);
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        payload["tools"] = Value::Array(tools);
    }

    payload
}

/// Tolerantly parses one SSE JSON chunk from Chat Completions (including DeepSeek `reasoning_content`).
#[must_use]
pub fn parse_chat_chunk(chunk: &Value) -> Vec<LlmStreamChunk> {
    let mut out = Vec::new();

    if let Some(usage) = chunk.get("usage").filter(|u| u.is_object()) {
        let prompt = usage
            .get("prompt_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let completion = usage
            .get("completion_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let cached = usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if prompt > 0 || completion > 0 {
            out.push(LlmStreamChunk::Usage(TokenUsage {
                prompt_tokens: prompt,
                completion_tokens: completion,
                cached_tokens: cached,
            }));
        }
    }

    let Some(choices) = chunk.get("choices").and_then(Value::as_array) else {
        return out;
    };
    let Some(first) = choices.first() else {
        return out;
    };
    let Some(delta) = first.get("delta") else {
        return out;
    };

    // DeepSeek / SiliconFlow / OpenRouter reasoning delta fields
    if let Some(reasoning) = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"))
        .and_then(Value::as_str)
        && !reasoning.is_empty()
    {
        out.push(LlmStreamChunk::ThinkingDelta(reasoning.to_owned()));
    }

    if let Some(content) = delta.get("content").and_then(Value::as_str)
        && !content.is_empty()
    {
        out.push(LlmStreamChunk::TextDelta(content.to_owned()));
    }

    if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
        for (pos, tc) in tool_calls.iter().enumerate() {
            let index = tc
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(pos);
            let call_id = tc.get("id").and_then(Value::as_str).map(str::to_owned);
            let func = tc.get("function");
            let name = func
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let arguments_delta = func
                .and_then(|f| f.get("arguments"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();

            out.push(LlmStreamChunk::ToolCallDelta {
                index,
                call_id,
                name,
                arguments_delta,
            });
        }
    }

    out
}

/// Parses one SSE JSON event from the OpenAI Responses API.
#[must_use]
pub fn parse_responses_chunk(
    chunk: &Value,
    tool_indices: &mut BTreeMap<String, usize>,
    next_idx: &mut usize,
) -> Vec<LlmStreamChunk> {
    let mut out = Vec::new();
    let kind = chunk.get("type").and_then(Value::as_str).unwrap_or("");

    match kind {
        "response.reasoning_summary_text.delta" | "response.reasoning.delta" => {
            if let Some(delta) = chunk.get("delta").and_then(Value::as_str)
                && !delta.is_empty()
            {
                out.push(LlmStreamChunk::ThinkingDelta(delta.to_owned()));
            }
        }
        "response.output_text.delta" => {
            if let Some(delta) = chunk.get("delta").and_then(Value::as_str)
                && !delta.is_empty()
            {
                out.push(LlmStreamChunk::TextDelta(delta.to_owned()));
            }
        }
        "response.output_item.added" => {
            if let Some(item) = chunk.get("item")
                && item.get("type").and_then(Value::as_str) == Some("function_call")
            {
                let item_id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let call_id = item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("id").and_then(Value::as_str))
                    .map(str::to_owned);
                let name = item.get("name").and_then(Value::as_str).map(str::to_owned);
                let idx = *next_idx;
                *next_idx += 1;
                if !item_id.is_empty() {
                    tool_indices.insert(item_id, idx);
                }
                out.push(LlmStreamChunk::ToolCallDelta {
                    index: idx,
                    call_id,
                    name,
                    arguments_delta: String::new(),
                });
            }
        }
        "response.function_call_arguments.delta" => {
            let item_id = chunk.get("item_id").and_then(Value::as_str).unwrap_or("");
            let idx = tool_indices
                .get(item_id)
                .copied()
                .unwrap_or_else(|| next_idx.saturating_sub(1));
            if let Some(delta) = chunk.get("delta").and_then(Value::as_str) {
                out.push(LlmStreamChunk::ToolCallDelta {
                    index: idx,
                    call_id: None,
                    name: None,
                    arguments_delta: delta.to_owned(),
                });
            }
        }
        "response.completed" => {
            if let Some(usage) = chunk.get("response").and_then(|r| r.get("usage")) {
                let prompt = usage
                    .get("input_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let completion = usage
                    .get("output_tokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let cached = usage
                    .get("input_tokens_details")
                    .and_then(|d| d.get("cached_tokens"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                out.push(LlmStreamChunk::Usage(TokenUsage {
                    prompt_tokens: prompt,
                    completion_tokens: completion,
                    cached_tokens: cached,
                }));
            }
        }
        _ => {}
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_chat_chunk_handles_deepseek_reasoning_and_empty_choices() {
        let deepseek = json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "reasoning_content": "Let me inspect the shader.",
                    "content": "Here is the fix."
                }
            }]
        });
        let chunks = parse_chat_chunk(&deepseek);
        assert_eq!(chunks.len(), 2);
        assert_eq!(
            chunks[0],
            LlmStreamChunk::ThinkingDelta("Let me inspect the shader.".to_owned())
        );
        assert_eq!(
            chunks[1],
            LlmStreamChunk::TextDelta("Here is the fix.".to_owned())
        );

        let usage_only = json!({
            "choices": [],
            "usage": { "prompt_tokens": 120, "completion_tokens": 45 }
        });
        let uchunks = parse_chat_chunk(&usage_only);
        assert_eq!(
            uchunks,
            vec![LlmStreamChunk::Usage(TokenUsage {
                prompt_tokens: 120,
                completion_tokens: 45,
                cached_tokens: 0,
            })]
        );
    }

    #[test]
    fn parse_responses_chunk_handles_reasoning_and_tool_calls() {
        let mut map = BTreeMap::new();
        let mut next = 0usize;

        let r1 = parse_responses_chunk(
            &json!({ "type": "response.reasoning_summary_text.delta", "delta": "Step 1" }),
            &mut map,
            &mut next,
        );
        assert_eq!(r1, vec![LlmStreamChunk::ThinkingDelta("Step 1".to_owned())]);

        let r2 = parse_responses_chunk(
            &json!({
                "type": "response.output_item.added",
                "item": { "id": "fc_1", "type": "function_call", "call_id": "call_abc", "name": "read_file" }
            }),
            &mut map,
            &mut next,
        );
        assert_eq!(
            r2,
            vec![LlmStreamChunk::ToolCallDelta {
                index: 0,
                call_id: Some("call_abc".to_owned()),
                name: Some("read_file".to_owned()),
                arguments_delta: String::new(),
            }]
        );

        let r3 = parse_responses_chunk(
            &json!({ "type": "response.function_call_arguments.delta", "item_id": "fc_1", "delta": "{\"path\":\"a.cs\"}" }),
            &mut map,
            &mut next,
        );
        assert_eq!(
            r3,
            vec![LlmStreamChunk::ToolCallDelta {
                index: 0,
                call_id: None,
                name: None,
                arguments_delta: "{\"path\":\"a.cs\"}".to_owned(),
            }]
        );
    }
}
