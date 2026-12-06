//! BYOK LLM provider abstraction powered by `async-openai`.

pub mod openai;
pub mod provider;
pub mod tokens;

pub use openai::OpenAiCompatProvider;
pub use provider::{
    ConnectionTestResult, LlmChunkStream, LlmMessage, LlmProvider, LlmRequest, LlmStreamChunk,
    LlmToolCall, LlmToolDef, RemoteModelInfo,
};
pub use tokens::estimate_tokens;
