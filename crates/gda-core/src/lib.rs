//! Core domain models, stream events, error types, and shared utilities for GameDev Agent.

pub mod error;
pub mod events;
pub mod models;
pub mod v2_models;

pub use error::{GdaError, Result};
pub use events::{AgentStreamEvent, ApprovalDecision, FinishReason, RiskLevel, StreamChannel};
pub use models::{
    ApiMode, AppSettings, AttachmentRef, ContentBlock, EngineHint, McpScope, McpServerConfig,
    McpTransport, Message, MessageRole, ModelEntry, PermissionMode, Project, ProviderConfig,
    ProviderKind, RuntimeHealth, Session, SessionStatus, SkillInfo, SkillScope, TokenUsage,
    ToolExecStatus, ToolExecution, ToolSource,
};
pub use v2_models::{
    BotConfig, BotItem, BotItemStatus, BotRun, BotTrigger, BotTriggerKind, NodePosition,
    WorkflowDef, WorkflowEdge, WorkflowGraph, WorkflowNode, WorkflowNodeKind, WorkflowNodeRunState,
    WorkflowRun, WorkflowStreamEvent,
};

/// Generates a time-ordered UUIDv7 string identifier.
#[must_use]
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Returns the current UTC timestamp in milliseconds since Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Masks a secret token for safe display in UI and logs.
#[must_use]
pub fn mask_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "****".to_owned();
    }
    let prefix: String = chars[..3].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}****{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_secret_hides_middle() {
        assert_eq!(mask_secret(""), "");
        assert_eq!(mask_secret("short"), "****");
        assert_eq!(mask_secret("sk-1234567890abcdef"), "sk-****cdef");
    }

    #[test]
    fn new_id_is_monotonic_uuidv7() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
    }
}
