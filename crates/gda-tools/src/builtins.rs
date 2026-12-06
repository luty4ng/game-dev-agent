//! Eight built-in workspace tools for GameDev Agent with game-engine safety and streaming shell.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use gda_core::{GdaError, Result, RiskLevel, StreamChannel, ToolSource};
use globset::Glob;
use ignore::WalkBuilder;
use regex::RegexBuilder;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::job::JobObjectGuard;
use crate::workspace::{
    is_binary_extension, is_hard_blocked_command, is_ignored_dir_name, make_unified_diff,
    resolve_workspace_path,
};

const MAX_READ_BYTES: usize = 64 * 1024;
const MAX_READ_LINES: usize = 500;
const MAX_SEARCH_RESULTS: usize = 120;
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 120;

/// Schema description for a built-in tool.
#[derive(Debug, Clone)]
pub struct BuiltinToolSchema {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

/// Risk and classification metadata for a built-in tool invocation.
#[derive(Debug, Clone)]
pub struct BuiltinCallInspection {
    pub source: ToolSource,
    pub risk_level: RiskLevel,
    pub is_read_only: bool,
    pub is_workspace_edit: bool,
    pub is_hard_blocked: bool,
    pub summary: String,
    pub diff_preview: Option<String>,
}

/// Output chunk streamed by `run_command`.
#[derive(Debug, Clone)]
pub struct CommandStreamChunk {
    pub stream: StreamChannel,
    pub delta: String,
}

/// Outcome of executing a built-in tool.
#[derive(Debug, Clone)]
pub struct BuiltinExecOutcome {
    pub succeeded: bool,
    pub output: String,
    pub diff_patch: Option<String>,
}

/// Optional resolver callback invoked by `read_skill` to fetch a full `SKILL.md` document.
pub type SkillReaderFn = Arc<dyn Fn(&str, Option<&Path>) -> Result<String> + Send + Sync>;

/// Returns schemas for all 8 built-in GameDev Agent tools.
#[must_use]
pub fn builtin_tool_schemas() -> Vec<BuiltinToolSchema> {
    vec![
        BuiltinToolSchema {
            name: "read_file",
            description: "Read lines from a text file inside the project workspace. Automatically blocks huge binary game assets (.fbx, .uasset, .png, .dll, etc.) and returns metadata instead.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path relative to workspace root (or absolute inside workspace)." },
                    "start_line": { "type": "integer", "description": "1-based start line (default 1)." },
                    "end_line": { "type": "integer", "description": "1-based inclusive end line (optional)." }
                },
                "required": ["path"]
            }),
        },
        BuiltinToolSchema {
            name: "list_dir",
            description: "List files and folders inside a workspace directory, automatically skipping heavy game engine cache folders (Library/, Intermediate/, Binaries/, .godot/, etc.).",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory path relative to workspace root (default '.')." }
                }
            }),
        },
        BuiltinToolSchema {
            name: "glob_files",
            description: "Find files matching a glob pattern (e.g. '**/*.cs', 'Source/**/*.cpp') while ignoring game engine build caches.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob pattern such as '**/*.cs' or '*.shader'." },
                    "path": { "type": "string", "description": "Optional subdirectory to search within." }
                },
                "required": ["pattern"]
            }),
        },
        BuiltinToolSchema {
            name: "grep_search",
            description: "Search for a regex or literal string across workspace text files, skipping binary assets and engine cache folders.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search pattern." },
                    "path": { "type": "string", "description": "Optional subdirectory." },
                    "is_regex": { "type": "boolean", "description": "Treat query as regex (default false)." },
                    "case_sensitive": { "type": "boolean", "description": "Case-sensitive search (default false)." }
                },
                "required": ["query"]
            }),
        },
        BuiltinToolSchema {
            name: "write_file",
            description: "Create a new file or overwrite an existing text file inside the workspace. Returns a unified diff.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path inside workspace." },
                    "content": { "type": "string", "description": "Full text content to write." }
                },
                "required": ["path", "content"]
            }),
        },
        BuiltinToolSchema {
            name: "edit_file",
            description: "Apply exact string replacement(s) to an existing file inside the workspace atomically. If any target fails to match, nothing is modified.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path inside workspace." },
                    "target": { "type": "string", "description": "Exact existing snippet to replace (for single edit)." },
                    "replacement": { "type": "string", "description": "Replacement snippet (for single edit)." },
                    "edits": {
                        "type": "array",
                        "description": "Optional list of { target, replacement } pairs applied atomically.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "target": { "type": "string" },
                                "replacement": { "type": "string" }
                            },
                            "required": ["target", "replacement"]
                        }
                    }
                },
                "required": ["path"]
            }),
        },
        BuiltinToolSchema {
            name: "run_command",
            description: "Run a shell command in the workspace via Windows PowerShell (UTF-8 enforced) bound to a Windows Job Object so cancelling cleanly terminates the entire process tree.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Command line to execute." },
                    "cwd": { "type": "string", "description": "Optional working directory relative to workspace root." },
                    "timeout_secs": { "type": "integer", "description": "Timeout in seconds (default 120)." }
                },
                "required": ["command"]
            }),
        },
        BuiltinToolSchema {
            name: "git_status_diff",
            description: "Inspect Git working tree status and unified diff in the project workspace.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional file/folder path to scope the diff." },
                    "staged": { "type": "boolean", "description": "Show staged diff (--cached) instead of unstaged." }
                }
            }),
        },
        BuiltinToolSchema {
            name: "read_skill",
            description: "Load the complete instructions of an enabled SKILL.md by name when a task matches that skill.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Skill name from the Available Skills index." }
                },
                "required": ["name"]
            }),
        },
    ]
}

/// Checks if `name` is one of the built-in tools.
#[must_use]
pub fn is_builtin_tool(name: &str) -> bool {
    matches!(
        name,
        "read_file"
            | "list_dir"
            | "glob_files"
            | "grep_search"
            | "write_file"
            | "edit_file"
            | "run_command"
            | "git_status_diff"
            | "read_skill"
    )
}

/// Classifies risk, workspace edit status, and precomputes diff preview for approval cards.
#[must_use]
pub fn inspect_builtin_call(
    tool_name: &str,
    args: &Value,
    workspace_root: Option<&Path>,
) -> BuiltinCallInspection {
    match tool_name {
        "read_file" | "list_dir" | "glob_files" | "grep_search" | "git_status_diff"
        | "read_skill" => BuiltinCallInspection {
            source: ToolSource::Builtin,
            risk_level: RiskLevel::Low,
            is_read_only: true,
            is_workspace_edit: false,
            is_hard_blocked: false,
            summary: format!(
                "{tool_name}({})",
                args.get("path")
                    .or_else(|| args.get("query"))
                    .or_else(|| args.get("pattern"))
                    .or_else(|| args.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or(".")
            ),
            diff_preview: None,
        },
        "write_file" => {
            let rel = args.get("path").and_then(Value::as_str).unwrap_or("");
            let content = args.get("content").and_then(Value::as_str).unwrap_or("");
            let diff_preview = workspace_root.and_then(|root| {
                let resolved = resolve_workspace_path(root, rel).ok()?;
                let old = std::fs::read_to_string(&resolved).unwrap_or_default();
                Some(make_unified_diff(rel, &old, content))
            });
            BuiltinCallInspection {
                source: ToolSource::Builtin,
                risk_level: RiskLevel::Medium,
                is_read_only: false,
                is_workspace_edit: true,
                is_hard_blocked: false,
                summary: format!("写入文件 `{rel}` ({} bytes)", content.len()),
                diff_preview,
            }
        }
        "edit_file" => {
            let rel = args.get("path").and_then(Value::as_str).unwrap_or("");
            let diff_preview = workspace_root.and_then(|root| {
                let resolved = resolve_workspace_path(root, rel).ok()?;
                let old = std::fs::read_to_string(&resolved).ok()?;
                let new_text = compute_edited_content(&old, args).ok()?;
                Some(make_unified_diff(rel, &old, &new_text))
            });
            BuiltinCallInspection {
                source: ToolSource::Builtin,
                risk_level: RiskLevel::Medium,
                is_read_only: false,
                is_workspace_edit: true,
                is_hard_blocked: false,
                summary: format!("编辑文件 `{rel}`"),
                diff_preview,
            }
        }
        "run_command" => {
            let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
            let hard_blocked = is_hard_blocked_command(cmd);
            BuiltinCallInspection {
                source: ToolSource::Builtin,
                risk_level: RiskLevel::High,
                is_read_only: false,
                is_workspace_edit: false,
                is_hard_blocked: hard_blocked,
                summary: format!("执行命令: `{cmd}`"),
                diff_preview: None,
            }
        }
        _ => BuiltinCallInspection {
            source: ToolSource::Builtin,
            risk_level: RiskLevel::Medium,
            is_read_only: false,
            is_workspace_edit: false,
            is_hard_blocked: false,
            summary: format!("调用未知内置工具 `{tool_name}`"),
            diff_preview: None,
        },
    }
}

/// Request bundle for executing a built-in workspace tool.
pub struct BuiltinExecRequest<'a> {
    pub tool_name: &'a str,
    pub args: &'a Value,
    pub workspace_root: Option<&'a Path>,
    pub preferred_shell: &'a str,
    pub ignore_patterns: &'a [String],
    pub skill_reader: Option<&'a SkillReaderFn>,
    pub output_tx: mpsc::Sender<CommandStreamChunk>,
    pub cancel: CancellationToken,
}

/// Executes a built-in tool with workspace boundary validation and streaming output.
pub async fn execute_builtin_tool(req: BuiltinExecRequest<'_>) -> BuiltinExecOutcome {
    let BuiltinExecRequest {
        tool_name,
        args,
        workspace_root,
        preferred_shell,
        ignore_patterns,
        skill_reader,
        output_tx,
        cancel,
    } = req;
    let result = match tool_name {
        "read_skill" => {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("");
            match skill_reader {
                Some(reader) => reader(name, workspace_root).map(|s| (s, None)),
                None => Err(GdaError::Tool("skill manager not initialized".to_owned())),
            }
        }
        _ => {
            let Some(root) = workspace_root else {
                return BuiltinExecOutcome {
                    succeeded: false,
                    output: "当前会话未绑定游戏工程目录。请在左侧栏添加并选择一个工程目录后再使用工作区工具。".to_owned(),
                    diff_patch: None,
                };
            };

            match tool_name {
                "read_file" => exec_read_file(root, args).map(|s| (s, None)),
                "list_dir" => exec_list_dir(root, args, ignore_patterns).map(|s| (s, None)),
                "glob_files" => exec_glob_files(root, args, ignore_patterns).map(|s| (s, None)),
                "grep_search" => exec_grep_search(root, args, ignore_patterns).map(|s| (s, None)),
                "write_file" => exec_write_file(root, args),
                "edit_file" => exec_edit_file(root, args),
                "run_command" => exec_run_command(root, args, preferred_shell, output_tx, cancel)
                    .await
                    .map(|s| (s, None)),
                "git_status_diff" => exec_git_status_diff(root, args).await.map(|s| (s, None)),
                _ => Err(GdaError::Tool(format!("unknown builtin tool: {tool_name}"))),
            }
        }
    };

    match result {
        Ok((output, diff_patch)) => BuiltinExecOutcome {
            succeeded: true,
            output,
            diff_patch,
        },
        Err(err) => BuiltinExecOutcome {
            succeeded: false,
            output: format!("Error: {err}"),
            diff_patch: None,
        },
    }
}

fn exec_read_file(root: &Path, args: &Value) -> Result<String> {
    let rel = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'path'".to_owned()))?;
    let resolved = resolve_workspace_path(root, rel)?;
    let meta = std::fs::metadata(&resolved)
        .map_err(|e| GdaError::Tool(format!("reading metadata for '{rel}': {e}")))?;

    if !meta.is_file() {
        return Err(GdaError::InvalidInput(format!("'{rel}' is not a file")));
    }

    if is_binary_extension(&resolved) {
        return Ok(format!(
            "[Binary game asset skipped: {} | size: {} bytes]",
            rel,
            meta.len()
        ));
    }

    let bytes =
        std::fs::read(&resolved).map_err(|e| GdaError::Tool(format!("reading '{rel}': {e}")))?;
    if bytes.iter().take(1024).any(|&b| b == 0) {
        return Ok(format!(
            "[Binary file detected (NUL bytes): {} | size: {} bytes]",
            rel,
            bytes.len()
        ));
    }

    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let start = args
        .get("start_line")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(1)
        .max(1);
    let end = args
        .get("end_line")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(start + MAX_READ_LINES - 1)
        .min(total);

    if start > total && total > 0 {
        return Ok(format!(
            "File '{rel}' has {total} lines (requested start_line={start})."
        ));
    }

    let mut out = format!("File: {rel} (lines {start}..{end} of {total})\n");
    for (idx, line) in lines
        .iter()
        .enumerate()
        .skip(start.saturating_sub(1))
        .take(end.saturating_sub(start.saturating_sub(1)))
    {
        let entry = format!("{:>4} | {line}\n", idx + 1);
        if out.len() + entry.len() > MAX_READ_BYTES {
            out.push_str("\n...[truncated at 64KB limit]...\n");
            break;
        }
        out.push_str(&entry);
    }
    Ok(out)
}

fn exec_list_dir(root: &Path, args: &Value, extra_ignores: &[String]) -> Result<String> {
    let rel = args.get("path").and_then(Value::as_str).unwrap_or(".");
    let resolved = resolve_workspace_path(root, rel)?;
    let read_dir = std::fs::read_dir(&resolved)
        .map_err(|e| GdaError::Tool(format!("listing '{rel}': {e}")))?;

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let meta = item.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        if is_dir && is_ignored_dir_name(&name, extra_ignores) {
            continue;
        }
        let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
        entries.push((is_dir, name, size));
    }

    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = format!("Directory: {rel} ({} items)\n", entries.len());
    for (is_dir, name, size) in entries.into_iter().take(250) {
        if is_dir {
            out.push_str(&format!("[DIR]  {name}/\n"));
        } else {
            out.push_str(&format!("[FILE] {name} ({size} B)\n"));
        }
    }
    Ok(out)
}

fn exec_glob_files(root: &Path, args: &Value, extra_ignores: &[String]) -> Result<String> {
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'pattern'".to_owned()))?;
    let sub = args.get("path").and_then(Value::as_str).unwrap_or(".");
    let search_root = resolve_workspace_path(root, sub)?;
    let canon_root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());

    let matcher = Glob::new(pattern)
        .map_err(|e| GdaError::InvalidInput(format!("invalid glob '{pattern}': {e}")))?
        .compile_matcher();

    let extra = extra_ignores.to_vec();
    let walker = WalkBuilder::new(&search_root)
        .hidden(false)
        .git_ignore(true)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_some_and(|ft| ft.is_dir()) {
                let name = entry.file_name().to_string_lossy();
                return !is_ignored_dir_name(&name, &extra);
            }
            true
        })
        .build();

    let mut matches = Vec::new();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&canon_root)
            .unwrap_or(entry.path());
        let rel_unix = rel.to_string_lossy().replace('\\', "/");
        if matcher.is_match(&rel_unix)
            || entry
                .path()
                .file_name()
                .is_some_and(|n| matcher.is_match(n))
        {
            matches.push(rel_unix);
            if matches.len() >= MAX_SEARCH_RESULTS {
                break;
            }
        }
    }

    if matches.is_empty() {
        return Ok(format!("No files matched '{pattern}'."));
    }
    Ok(format!(
        "Matched {} file(s):\n{}",
        matches.len(),
        matches.join("\n")
    ))
}

fn exec_grep_search(root: &Path, args: &Value, extra_ignores: &[String]) -> Result<String> {
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'query'".to_owned()))?;
    let sub = args.get("path").and_then(Value::as_str).unwrap_or(".");
    let is_regex = args
        .get("is_regex")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let case_sensitive = args
        .get("case_sensitive")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let search_root = resolve_workspace_path(root, sub)?;
    let canon_root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let pat = if is_regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let re = RegexBuilder::new(&pat)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|e| GdaError::InvalidInput(format!("invalid search regex: {e}")))?;

    let extra = extra_ignores.to_vec();
    let walker = WalkBuilder::new(&search_root)
        .hidden(false)
        .git_ignore(true)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_some_and(|ft| ft.is_dir()) {
                let name = entry.file_name().to_string_lossy();
                return !is_ignored_dir_name(&name, &extra);
            }
            true
        })
        .build();

    let mut hits = Vec::new();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let path = entry.path();
        if is_binary_extension(path) {
            continue;
        }
        if entry.metadata().is_ok_and(|m| m.len() > 2 * 1024 * 1024) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&canon_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");

        for (idx, line) in content.lines().enumerate() {
            if re.is_match(line) {
                let trimmed: String = line.trim().chars().take(200).collect();
                hits.push(format!("{rel}:{}: {trimmed}", idx + 1));
                if hits.len() >= MAX_SEARCH_RESULTS {
                    break;
                }
            }
        }
        if hits.len() >= MAX_SEARCH_RESULTS {
            break;
        }
    }

    if hits.is_empty() {
        return Ok(format!("No matches found for '{query}'."));
    }
    Ok(format!(
        "Found {} match(es):\n{}",
        hits.len(),
        hits.join("\n")
    ))
}

fn exec_write_file(root: &Path, args: &Value) -> Result<(String, Option<String>)> {
    let rel = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'path'".to_owned()))?;
    let content = args
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'content'".to_owned()))?;

    let resolved = resolve_workspace_path(root, rel)?;
    let old_text = std::fs::read_to_string(&resolved).unwrap_or_default();
    if let Some(parent) = resolved.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| GdaError::Tool(format!("creating parent dirs: {e}")))?;
    }
    std::fs::write(&resolved, content)
        .map_err(|e| GdaError::Tool(format!("writing '{rel}': {e}")))?;

    let diff = make_unified_diff(rel, &old_text, content);
    Ok((
        format!("Wrote {} bytes to '{rel}'.", content.len()),
        Some(diff),
    ))
}

fn compute_edited_content(original: &str, args: &Value) -> Result<String> {
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if let Some(arr) = args.get("edits").and_then(Value::as_array) {
        for item in arr {
            let target = item
                .get("target")
                .and_then(Value::as_str)
                .ok_or_else(|| GdaError::InvalidInput("edit item missing 'target'".to_owned()))?;
            let replacement = item
                .get("replacement")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    GdaError::InvalidInput("edit item missing 'replacement'".to_owned())
                })?;
            pairs.push((target, replacement));
        }
    } else {
        let target = args
            .get("target")
            .and_then(Value::as_str)
            .ok_or_else(|| GdaError::InvalidInput("missing 'target' or 'edits'".to_owned()))?;
        let replacement = args
            .get("replacement")
            .and_then(Value::as_str)
            .ok_or_else(|| GdaError::InvalidInput("missing 'replacement'".to_owned()))?;
        pairs.push((target, replacement));
    }

    if pairs.is_empty() {
        return Err(GdaError::InvalidInput("edits list is empty".to_owned()));
    }

    // Validate every target matches before writing anything (atomic guarantee)
    for (idx, (target, _)) in pairs.iter().enumerate() {
        if target.is_empty() || !original.contains(target) {
            return Err(GdaError::Tool(format!(
                "edit #{idx} target snippet not found in file; no changes applied"
            )));
        }
    }

    let mut updated = original.to_owned();
    for (target, replacement) in pairs {
        updated = updated.replace(target, replacement);
    }
    Ok(updated)
}

fn exec_edit_file(root: &Path, args: &Value) -> Result<(String, Option<String>)> {
    let rel = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'path'".to_owned()))?;
    let resolved = resolve_workspace_path(root, rel)?;
    let original = std::fs::read_to_string(&resolved)
        .map_err(|e| GdaError::Tool(format!("reading '{rel}': {e}")))?;

    let updated = compute_edited_content(&original, args)?;
    std::fs::write(&resolved, &updated)
        .map_err(|e| GdaError::Tool(format!("writing edited '{rel}': {e}")))?;

    let diff = make_unified_diff(rel, &original, &updated);
    Ok((format!("Edited '{rel}' successfully."), Some(diff)))
}

fn resolve_windows_shell(preferred: &str) -> (&'static str, bool) {
    match preferred {
        "cmd" => ("cmd.exe", false),
        "powershell" => ("powershell.exe", true),
        _ => {
            // Prefer pwsh if present on PATH, else fallback to Windows PowerShell
            let has_pwsh = std::process::Command::new("pwsh")
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok();
            if has_pwsh {
                ("pwsh", true)
            } else {
                ("powershell.exe", true)
            }
        }
    }
}

async fn exec_run_command(
    root: &Path,
    args: &Value,
    preferred_shell: &str,
    output_tx: mpsc::Sender<CommandStreamChunk>,
    cancel: CancellationToken,
) -> Result<String> {
    let raw_cmd = args
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| GdaError::InvalidInput("missing 'command'".to_owned()))?;
    if is_hard_blocked_command(raw_cmd) {
        return Err(GdaError::PermissionDenied(format!(
            "blocked destructive command: {raw_cmd}"
        )));
    }

    let cwd = match args.get("cwd").and_then(Value::as_str) {
        Some(sub) if !sub.trim().is_empty() => resolve_workspace_path(root, sub)?,
        _ => dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
    };
    let timeout_secs = args
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_CMD_TIMEOUT_SECS)
        .clamp(1, 600);

    let (shell_bin, is_ps) = resolve_windows_shell(preferred_shell);
    let mut cmd = Command::new(shell_bin);
    cmd.current_dir(&cwd)
        .env("PYTHONUTF8", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if is_ps {
        let wrapped = format!(
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); $OutputEncoding = [System.Text.UTF8Encoding]::new($false); {raw_cmd}"
        );
        cmd.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &wrapped,
        ]);
    } else {
        cmd.args(["/C", &format!("chcp 65001 >nul && {raw_cmd}")]);
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let job_guard = JobObjectGuard::new().ok();
    let mut child = cmd
        .spawn()
        .map_err(|e| GdaError::Tool(format!("spawning {shell_bin}: {e}")))?;

    if let (Some(guard), Some(pid)) = (&job_guard, child.id()) {
        let _ = guard.assign_pid(pid);
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (acc_tx, mut acc_rx) = mpsc::channel::<(StreamChannel, String)>(128);

    let t_out = stdout.map(|s| {
        let tx = acc_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if tx
                    .send((StreamChannel::Stdout, format!("{line}\n")))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        })
    });

    let t_err = stderr.map(|s| {
        let tx = acc_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(s).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if tx
                    .send((StreamChannel::Stderr, format!("{line}\n")))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        })
    });
    drop(acc_tx);

    let forward_handle = tokio::spawn(async move {
        let mut combined = String::new();
        while let Some((stream, delta)) = acc_rx.recv().await {
            if combined.len() < 48_000 {
                combined.push_str(&delta);
            }
            let _ = output_tx.send(CommandStreamChunk { stream, delta }).await;
        }
        combined
    });

    let wait_res = tokio::select! {
        () = cancel.cancelled() => {
            let _ = child.kill().await;
            drop(job_guard);
            return Err(GdaError::Cancelled("command cancelled by user (process tree terminated)".to_owned()));
        }
        () = tokio::time::sleep(Duration::from_secs(timeout_secs)) => {
            let _ = child.kill().await;
            drop(job_guard);
            return Err(GdaError::Tool(format!("command timed out after {timeout_secs}s (process tree terminated)")));
        }
        status = child.wait() => status,
    };

    if let Some(h) = t_out {
        let _ = h.await;
    }
    if let Some(h) = t_err {
        let _ = h.await;
    }
    let output = forward_handle.await.unwrap_or_default();
    drop(job_guard);

    let status = wait_res.map_err(|e| GdaError::Tool(format!("waiting for command: {e}")))?;
    let code = status.code().unwrap_or(-1);
    Ok(format!("Exit code: {code}\n{output}"))
}

async fn exec_git_status_diff(root: &Path, args: &Value) -> Result<String> {
    let canon = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let staged = args.get("staged").and_then(Value::as_bool).unwrap_or(false);
    let path_arg = args.get("path").and_then(Value::as_str);

    let status_out = Command::new("git")
        .current_dir(&canon)
        .args(["status", "--short", "--branch"])
        .output()
        .await
        .map_err(|e| GdaError::Tool(format!("running git status: {e}")))?;

    let mut diff_cmd = Command::new("git");
    diff_cmd.current_dir(&canon).arg("diff");
    if staged {
        diff_cmd.arg("--cached");
    }
    if let Some(p) = path_arg.filter(|s| !s.trim().is_empty()) {
        diff_cmd.arg("--").arg(p);
    }
    let diff_out = diff_cmd
        .output()
        .await
        .map_err(|e| GdaError::Tool(format!("running git diff: {e}")))?;

    let status_str = String::from_utf8_lossy(&status_out.stdout);
    let diff_str = String::from_utf8_lossy(&diff_out.stdout);
    let diff_preview: String = diff_str.chars().take(24_000).collect();

    Ok(format!(
        "## git status\n{}\n## git diff\n{}",
        status_str.trim(),
        if diff_preview.trim().is_empty() {
            "(no diff)"
        } else {
            diff_preview.trim()
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn edit_file_is_atomic_and_generates_diff() {
        let tmp = std::env::temp_dir().join(format!("gda-edit-test-{}", gda_core::new_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("Player.cs");
        std::fs::write(&file, "public float Speed = 5.0f;\npublic int Hp = 100;\n").unwrap();

        let (tx, _rx) = mpsc::channel(8);
        // Failing batch edit must leave file completely untouched
        let fail = execute_builtin_tool(BuiltinExecRequest {
            tool_name: "edit_file",
            args: &json!({
                "path": "Player.cs",
                "edits": [
                    { "target": "Speed = 5.0f;", "replacement": "Speed = 8.0f;" },
                    { "target": "DOES_NOT_EXIST", "replacement": "X" }
                ]
            }),
            workspace_root: Some(&tmp),
            preferred_shell: "pwsh",
            ignore_patterns: &[],
            skill_reader: None,
            output_tx: tx.clone(),
            cancel: CancellationToken::new(),
        })
        .await;
        assert!(!fail.succeeded);
        assert!(std::fs::read_to_string(&file).unwrap().contains("5.0f"));

        // Valid edit succeeds and returns unified diff
        let ok = execute_builtin_tool(BuiltinExecRequest {
            tool_name: "edit_file",
            args: &json!({
                "path": "Player.cs",
                "target": "Speed = 5.0f;",
                "replacement": "Speed = 9.5f;"
            }),
            workspace_root: Some(&tmp),
            preferred_shell: "pwsh",
            ignore_patterns: &[],
            skill_reader: None,
            output_tx: tx,
            cancel: CancellationToken::new(),
        })
        .await;
        assert!(ok.succeeded);
        assert!(
            ok.diff_patch
                .unwrap_or_default()
                .contains("+public float Speed = 9.5f;")
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn run_command_executes_utf8_powershell_cleanly() {
        let tmp = std::env::temp_dir().join(format!("gda-cmd-test-{}", gda_core::new_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let (tx, _rx) = mpsc::channel(16);
        let res = execute_builtin_tool(BuiltinExecRequest {
            tool_name: "run_command",
            args: &json!({ "command": "Write-Output 'GameDev-OK-中文'" }),
            workspace_root: Some(&tmp),
            preferred_shell: "pwsh",
            ignore_patterns: &[],
            skill_reader: None,
            output_tx: tx,
            cancel: CancellationToken::new(),
        })
        .await;
        assert!(res.succeeded, "output: {}", res.output);
        assert!(
            res.output.contains("GameDev-OK-中文"),
            "output: {}",
            res.output
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
