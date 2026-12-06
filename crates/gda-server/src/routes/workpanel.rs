//! WorkPanel routes: lazy file tree, file preview, Git Diff review, and ConPTY WebSocket terminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use futures::{SinkExt, StreamExt};
use gda_core::GdaError;
use gda_tools::{is_binary_extension, is_ignored_dir_name, resolve_workspace_path};
use ignore::WalkBuilder;
use poem::web::websocket::{Message as WsMessage, WebSocket};
use poem::web::{Data, Json, Path, Query};
use poem::{IntoResponse, Response, handler};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::state::{AppState, error_response};

const MAX_PREVIEW_BYTES: u64 = 512 * 1024;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathQuery {
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalQuery {
    pub project_id: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContentResponse {
    pub path: String,
    pub absolute_path: String,
    pub language: String,
    pub is_binary: bool,
    pub too_large: bool,
    pub size: u64,
    pub content: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffFile {
    pub path: String,
    pub status: String,
    pub patch: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffResponse {
    pub is_git_repo: bool,
    pub branch: String,
    pub files: Vec<GitDiffFile>,
    pub full_diff: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum TerminalClientFrame {
    Input { data: String },
    Resize { cols: u16, rows: u16 },
}

fn infer_language(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("cs") => "csharp",
        Some("cpp" | "cc" | "cxx" | "h" | "hpp" | "inl" | "hlsl" | "glsl" | "shader" | "cginc") => {
            "cpp"
        }
        Some("rs") => "rust",
        Some("ts" | "tsx" | "mts") => "typescript",
        Some("js" | "jsx" | "mjs" | "cjs") => "javascript",
        Some("py") => "python",
        Some("json" | "uproject" | "asmdef") => "json",
        Some("md" | "markdown") => "markdown",
        Some("css" | "scss") => "css",
        Some("html" | "xml" | "xaml" | "csproj" | "sln" | "vue") => "html",
        _ => "text",
    }
}

#[handler]
pub async fn list_project_files(
    Data(state): Data<&AppState>,
    Path(project_id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Response {
    let project = match state.db.get_project(&project_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("project {project_id}"))),
        Err(err) => return error_response(err),
    };

    let root = PathBuf::from(&project.root_path);
    let rel = query.path.as_deref().unwrap_or(".");
    let target = match resolve_workspace_path(&root, rel) {
        Ok(p) => p,
        Err(err) => return error_response(err),
    };
    let canon_root = dunce::canonicalize(&root).unwrap_or(root);

    let read_dir = match std::fs::read_dir(&target) {
        Ok(rd) => rd,
        Err(err) => {
            return error_response(GdaError::Tool(format!("reading directory: {err}")));
        }
    };

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let meta = item.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        if is_dir && is_ignored_dir_name(&name, &project.ignore_patterns) {
            continue;
        }
        let item_path = item.path();
        let rel_path = item_path
            .strip_prefix(&canon_root)
            .unwrap_or(&item_path)
            .to_string_lossy()
            .replace('\\', "/");
        entries.push(FileEntry {
            name,
            path: rel_path,
            is_dir,
            size: meta.as_ref().map_or(0, std::fs::Metadata::len),
        });
    }

    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    Json(entries).into_response()
}

#[handler]
pub async fn list_project_files_flat(
    Data(state): Data<&AppState>,
    Path(project_id): Path<String>,
) -> Response {
    let project = match state.db.get_project(&project_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("project {project_id}"))),
        Err(err) => return error_response(err),
    };

    let root = PathBuf::from(&project.root_path);
    let canon_root = dunce::canonicalize(&root).unwrap_or(root);
    let extra = project.ignore_patterns.clone();

    let files = tokio::task::spawn_blocking(move || {
        let walker = WalkBuilder::new(&canon_root)
            .hidden(false)
            .git_ignore(true)
            .max_depth(Some(8))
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

        let mut list = Vec::new();
        for entry in walker.flatten() {
            if entry.file_type().is_some_and(|ft| ft.is_file()) {
                let rel = entry
                    .path()
                    .strip_prefix(&canon_root)
                    .unwrap_or(entry.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                list.push(rel);
                if list.len() >= 400 {
                    break;
                }
            }
        }
        list.sort();
        list
    })
    .await
    .unwrap_or_default();

    Json(files).into_response()
}

#[handler]
pub async fn get_project_file_content(
    Data(state): Data<&AppState>,
    Path(project_id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Response {
    let project = match state.db.get_project(&project_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("project {project_id}"))),
        Err(err) => return error_response(err),
    };
    let Some(rel) = query.path.as_deref().filter(|s| !s.trim().is_empty()) else {
        return error_response(GdaError::InvalidInput("missing 'path' query".to_owned()));
    };

    let root = PathBuf::from(&project.root_path);
    let resolved = match resolve_workspace_path(&root, rel) {
        Ok(p) => p,
        Err(err) => return error_response(err),
    };

    let meta = match std::fs::metadata(&resolved) {
        Ok(m) if m.is_file() => m,
        Ok(_) => return error_response(GdaError::InvalidInput("path is not a file".to_owned())),
        Err(err) => return error_response(GdaError::NotFound(err.to_string())),
    };

    let abs_str = resolved.to_string_lossy().into_owned();
    let language = infer_language(&resolved).to_owned();
    let size = meta.len();

    if is_binary_extension(&resolved) {
        return Json(FileContentResponse {
            path: rel.to_owned(),
            absolute_path: abs_str,
            language,
            is_binary: true,
            too_large: false,
            size,
            content: String::new(),
        })
        .into_response();
    }

    if size > MAX_PREVIEW_BYTES {
        return Json(FileContentResponse {
            path: rel.to_owned(),
            absolute_path: abs_str,
            language,
            is_binary: false,
            too_large: true,
            size,
            content: String::new(),
        })
        .into_response();
    }

    let bytes = match std::fs::read(&resolved) {
        Ok(b) => b,
        Err(err) => return error_response(GdaError::Tool(err.to_string())),
    };
    let is_bin = bytes.iter().take(1024).any(|&b| b == 0);
    let content = if is_bin {
        String::new()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };

    Json(FileContentResponse {
        path: rel.to_owned(),
        absolute_path: abs_str,
        language,
        is_binary: is_bin,
        too_large: false,
        size,
        content,
    })
    .into_response()
}

#[handler]
pub async fn get_project_git_diff(
    Data(state): Data<&AppState>,
    Path(project_id): Path<String>,
) -> Response {
    let project = match state.db.get_project(&project_id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(GdaError::NotFound(format!("project {project_id}"))),
        Err(err) => return error_response(err),
    };

    let root = PathBuf::from(&project.root_path);
    let inside = Command::new("git")
        .current_dir(&root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .await;

    let is_repo = inside
        .as_ref()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true");

    if !is_repo {
        return Json(GitDiffResponse {
            is_git_repo: false,
            branch: String::new(),
            files: Vec::new(),
            full_diff: String::new(),
        })
        .into_response();
    }

    let branch = Command::new("git")
        .current_dir(&root)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .await
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();

    let status_out = Command::new("git")
        .current_dir(&root)
        .args(["status", "--porcelain"])
        .output()
        .await
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let diff_out = Command::new("git")
        .current_dir(&root)
        .args(["diff"])
        .output()
        .await
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let mut files = Vec::new();
    for line in status_out.lines() {
        if line.len() < 4 {
            continue;
        }
        let st = line[..2].trim().to_owned();
        let file_path = line[3..].trim().trim_matches('"').to_owned();
        let file_diff = Command::new("git")
            .current_dir(&root)
            .args(["diff", "--", &file_path])
            .output()
            .await
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        files.push(GitDiffFile {
            path: file_path,
            status: st,
            patch: file_diff,
        });
        if files.len() >= 80 {
            break;
        }
    }

    Json(GitDiffResponse {
        is_git_repo: true,
        branch,
        files,
        full_diff: diff_out.chars().take(120_000).collect(),
    })
    .into_response()
}

fn pick_interactive_shell(preferred: &str) -> String {
    match preferred {
        "cmd" => "cmd.exe".to_owned(),
        "powershell" => "powershell.exe".to_owned(),
        _ => {
            let has_pwsh = std::process::Command::new("pwsh")
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok();
            if has_pwsh {
                "pwsh.exe".to_owned()
            } else {
                "powershell.exe".to_owned()
            }
        }
    }
}

#[handler]
pub async fn terminal_ws(
    ws: WebSocket,
    Data(state): Data<&AppState>,
    Query(query): Query<TerminalQuery>,
) -> impl IntoResponse {
    let settings = state.db.load_settings().await.unwrap_or_default();
    let cwd = if let Some(pid) = query.project_id.as_deref()
        && let Ok(Some(proj)) = state.db.get_project(pid).await
    {
        PathBuf::from(proj.root_path)
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    };

    let cols = query.cols.unwrap_or(100).clamp(20, 400);
    let rows = query.rows.unwrap_or(28).clamp(5, 150);
    let shell_bin = pick_interactive_shell(&settings.preferred_shell);

    ws.on_upgrade(move |socket| async move {
        let (mut ws_tx, mut ws_rx) = socket.split();

        let pty_system = native_pty_system();
        let pair = match pty_system.openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        }) {
            Ok(p) => p,
            Err(err) => {
                let _ = ws_tx
                    .send(WsMessage::Text(format!("\r\n[PTY error: {err}]\r\n")))
                    .await;
                return;
            }
        };

        let mut cmd = CommandBuilder::new(&shell_bin);
        if shell_bin.to_ascii_lowercase().contains("pwsh")
            || shell_bin.to_ascii_lowercase().contains("powershell")
        {
            cmd.arg("-NoLogo");
        }
        cmd.cwd(&cwd);
        cmd.env("PYTHONUTF8", "1");
        cmd.env("TERM", "xterm-256color");

        let mut child = match pair.slave.spawn_command(cmd) {
            Ok(c) => c,
            Err(err) => {
                let _ = ws_tx
                    .send(WsMessage::Text(format!("\r\n[Spawn error: {err}]\r\n")))
                    .await;
                return;
            }
        };
        drop(pair.slave);

        let Ok(mut reader) = pair.master.try_clone_reader() else {
            return;
        };
        let Ok(writer) = pair.master.take_writer() else {
            return;
        };
        let writer = Arc::new(Mutex::new(writer));
        let master = Arc::new(Mutex::new(pair.master));

        let (out_tx, mut out_rx) = mpsc::channel::<String>(128);

        // Blocking reader thread pumping ConPTY stdout to async channel
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                        if out_tx.blocking_send(text).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let send_task = tokio::spawn(async move {
            while let Some(chunk) = out_rx.recv().await {
                if ws_tx.send(WsMessage::Text(chunk)).await.is_err() {
                    break;
                }
            }
        });

        while let Some(Ok(msg)) = ws_rx.next().await {
            match msg {
                WsMessage::Text(txt) => {
                    if let Ok(frame) = serde_json::from_str::<TerminalClientFrame>(&txt) {
                        match frame {
                            TerminalClientFrame::Input { data } => {
                                if let Ok(mut w) = writer.lock() {
                                    let _ = w.write_all(data.as_bytes());
                                    let _ = w.flush();
                                }
                            }
                            TerminalClientFrame::Resize { cols, rows } => {
                                if let Ok(m) = master.lock() {
                                    let _ = m.resize(PtySize {
                                        rows: rows.clamp(5, 200),
                                        cols: cols.clamp(20, 400),
                                        pixel_width: 0,
                                        pixel_height: 0,
                                    });
                                }
                            }
                        }
                    } else if let Ok(mut w) = writer.lock() {
                        let _ = w.write_all(txt.as_bytes());
                        let _ = w.flush();
                    }
                }
                WsMessage::Close(_) => break,
                _ => {}
            }
        }

        let _ = child.kill();
        send_task.abort();
    })
}
