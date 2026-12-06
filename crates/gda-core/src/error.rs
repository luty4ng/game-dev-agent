//! Domain error definitions for GameDev Agent.

use thiserror::Error;

/// Shared result alias for domain operations.
pub type Result<T> = std::result::Result<T, GdaError>;

/// Structured domain error across GameDev Agent crates.
#[derive(Debug, Error)]
pub enum GdaError {
    /// Requested entity could not be found.
    #[error("not found: {0}")]
    NotFound(String),

    /// Input failed validation or violated an invariant.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// Operation was blocked by permission or workspace boundary checks.
    #[error("permission denied: {0}")]
    PermissionDenied(String),

    /// Resource is currently locked or in a conflicting state.
    #[error("conflict: {0}")]
    Conflict(String),

    /// Storage or persistence failure.
    #[error("storage error: {0}")]
    Storage(String),

    /// Secret credential store failure.
    #[error("credential store error: {0}")]
    SecretStore(String),

    /// Upstream LLM provider failure.
    #[error("llm error: {0}")]
    Llm(String),

    /// Tool execution failure.
    #[error("tool error: {0}")]
    Tool(String),

    /// MCP client or transport failure.
    #[error("mcp error: {0}")]
    Mcp(String),

    /// Operation was cancelled by user or timeout.
    #[error("cancelled: {0}")]
    Cancelled(String),

    /// Unexpected internal error.
    #[error("internal error: {0}")]
    Internal(String),
}
