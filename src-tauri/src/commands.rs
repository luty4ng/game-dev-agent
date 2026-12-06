//! Native desktop IPC commands exposed to the Vue 3 WebView.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::HostState;

/// Bootstrap information returned to the frontend on startup.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendBootstrap {
    pub base_url: String,
    pub token: String,
    pub app_version: String,
    pub data_dir: String,
}

/// Optional file dialog filter passed from the frontend.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileFilterInput {
    pub name: String,
    pub extensions: Vec<String>,
}

/// Returns the embedded `poem` server URL, one-time session token, and data directory.
#[tauri::command]
pub fn get_backend_bootstrap(state: State<'_, HostState>) -> BackendBootstrap {
    BackendBootstrap {
        base_url: state.base_url.clone(),
        token: state.token.clone(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        data_dir: state.data_dir.to_string_lossy().into_owned(),
    }
}

/// Opens a native OS folder picker and returns the selected absolute directory path.
#[tauri::command]
pub async fn pick_directory(app: AppHandle) -> Result<Option<String>, String> {
    let picked = tokio::task::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
        .await
        .map_err(|e| format!("dialog task failed: {e}"))?;

    Ok(picked.and_then(|p| {
        p.into_path()
            .ok()
            .map(|pb| pb.to_string_lossy().into_owned())
    }))
}

/// Opens a native OS multi-file picker with optional extension filters.
#[tauri::command]
pub async fn pick_files(
    app: AppHandle,
    filters: Option<Vec<FileFilterInput>>,
) -> Result<Vec<String>, String> {
    let picked = tokio::task::spawn_blocking(move || {
        let mut builder = app.dialog().file();
        if let Some(items) = filters {
            for filter in items {
                let ext_refs: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
                builder = builder.add_filter(&filter.name, &ext_refs);
            }
        }
        builder.blocking_pick_files()
    })
    .await
    .map_err(|e| format!("file dialog task failed: {e}"))?;

    let paths = picked
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|pb| pb.to_string_lossy().into_owned())
        .collect();

    Ok(paths)
}

/// Opens a local file or directory in Windows File Explorer.
#[tauri::command]
pub fn open_in_explorer(app: AppHandle, path: String) -> Result<(), String> {
    let pb = PathBuf::from(&path);
    if !pb.exists() {
        return Err(format!("path does not exist: {path}"));
    }
    app.opener()
        .reveal_item_in_dir(&pb)
        .or_else(|_| app.opener().open_path(&path, None::<&str>))
        .map_err(|e| format!("failed to open in explorer: {e}"))
}

/// Opens an external HTTP(S) URL in the default browser.
#[tauri::command]
pub fn open_external_url(app: AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("only http:// and https:// URLs are permitted".to_owned());
    }
    app.opener()
        .open_url(&url, None::<&str>)
        .map_err(|e| format!("failed to open url: {e}"))
}

/// Minimizes the main window.
#[tauri::command]
pub fn window_minimize(window: WebviewWindow) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())
}

/// Toggles maximize/restore state of the main window.
#[tauri::command]
pub fn window_toggle_maximize(window: WebviewWindow) -> Result<bool, String> {
    if window.is_maximized().map_err(|e| e.to_string())? {
        window.unmaximize().map_err(|e| e.to_string())?;
        Ok(false)
    } else {
        window.maximize().map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// Returns whether the main window is currently maximized.
#[tauri::command]
pub fn window_is_maximized(window: WebviewWindow) -> Result<bool, String> {
    window.is_maximized().map_err(|e| e.to_string())
}

/// Updates the close-to-tray preference used by the native close button.
#[tauri::command]
pub fn set_close_to_tray(state: State<'_, HostState>, enabled: bool) {
    state.close_to_tray.store(enabled, Ordering::Relaxed);
}

/// Closes the main window, or hides to the system tray if `close_to_tray` is enabled.
#[tauri::command]
pub fn window_close(window: WebviewWindow, state: State<'_, HostState>) -> Result<(), String> {
    if state.close_to_tray.load(Ordering::Relaxed) {
        window.hide().map_err(|e| e.to_string())
    } else {
        window.close().map_err(|e| e.to_string())
    }
}
