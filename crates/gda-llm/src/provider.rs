//! Provider-agnostic LLM request, streaming delta, and trait definitions.

use std::pin::Pin;

use async_trait::async_trait;
use futures::Stream;
use gda_core::{ApiMode, Result, TokenUsage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// Tool function schema passed to the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// A tool call emitted by the assistant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmToolCall {
    pub call_id: String,
    pub name: String,
    pub arguments_json: String,
}

/// One message in the normalized conversation payload sent to an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum LlmMessage {
    System {
        content: String,
    },
    User {
        content: String,
        #[serde(default)]
        image_urls: Vec<String>,
    },
    Assistant {
        content: String,
        #[serde(default)]
        tool_calls: Vec<LlmToolCall>,
    },
    Tool {
        call_id: String,
        content: String,
    },
}

/// Complete request parameters for a single LLM streaming turn.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub model_slug: String,
    pub api_mode: ApiMode,
    pub messages: Vec<LlmMessage>,
    pub tools: Vec<LlmToolDef>,
    pub max_output_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub max_retries: u32,
}

/// Incremental chunk emitted by an [`LlmProvider`] stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmStreamChunk {
    /// Reasoning / thinking delta (e.g. DeepSeek `reasoning_content` or Responses summary).
    ThinkingDelta(String),
    /// Standard assistant text delta.
    TextDelta(String),
    /// Partial or complete tool call fragment keyed by index.
    ToolCallDelta {
        index: usize,
        call_id: Option<String>,
        name: Option<String>,
        arguments_delta: String,
    },
    /// Token usage metrics reported by the provider.
    Usage(TokenUsage),
    /// Provider signaled end of turn.
    Done,
}

/// Boxed stream of LLM deltas.
pub type LlmChunkStream = Pin<Box<dyn Stream<Item = Result<LlmStreamChunk>> + Send + 'static>>;

/// Model metadata discovered from a provider's `/models` endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModelInfo {
    pub slug: String,
    pub display_name: String,
    pub supports_vision: bool,
    pub supports_reasoning: bool,
    pub context_window: i64,
}

/// Result of testing connectivity to a BYOK provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model_count: usize,
    pub message: String,
}

/// Unified provider trait (OpenAI-compatible & Responses in v1; Anthropic/Gemini reserved).
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Streams a completion turn until finished or cancelled.
    async fn stream_turn(
        &self,
        request: LlmRequest,
        cancel: CancellationToken,
    ) -> Result<LlmChunkStream>;

    /// Lists available models from the remote endpoint.
    async fn list_models(&self) -> Result<Vec<RemoteModelInfo>>;

    /// Tests endpoint reachability and authentication.
    async fn test_connection(&self) -> ConnectionTestResult;
}
