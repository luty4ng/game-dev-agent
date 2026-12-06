//! Built-in workspace tools, game-engine ignore rules, Windows Job Object shell, and approvals.

pub mod builtins;
pub mod job;
pub mod workspace;

pub use builtins::{
    BuiltinCallInspection, BuiltinExecOutcome, BuiltinExecRequest, BuiltinToolSchema,
    CommandStreamChunk, SkillReaderFn, builtin_tool_schemas, execute_builtin_tool,
    inspect_builtin_call, is_builtin_tool,
};
pub use job::JobObjectGuard;
pub use workspace::{
    DEFAULT_IGNORED_DIRS, is_binary_extension, is_hard_blocked_command, is_ignored_dir_name,
    make_unified_diff, resolve_workspace_path,
};
