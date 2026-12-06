//! Pure-Rust Agent Loop state machine, tool orchestration, context compaction, and branching.

pub mod context;
pub mod dispatcher;
pub mod runner;

pub use context::{assemble_llm_messages, build_system_prompt, compact_session_messages};
pub use dispatcher::{
    ApprovalHub, EmptyToolDispatcher, ToolCallMeta, ToolDispatcher, ToolExecContext,
    ToolOutputChunk, ToolRunResult,
};
pub use runner::{AgentRunner, StartRunInput, StartedRun};
