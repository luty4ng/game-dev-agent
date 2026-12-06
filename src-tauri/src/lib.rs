//! Tauri 2 desktop host for GameDev Agent.

mod commands;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use gda_server::{ServerConfig, ServerHandle, start_server};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};
use tracing::{error, info};

/// Host-side state shared across Tauri IPC commands.
pub struct HostState {
    pub base_url: String,
    pub token: String,
    pub data_dir: PathBuf,
    pub close_to_tray: AtomicBool,
    _server_handle: Mutex<Option<ServerHandle>>,
}

/// Resolves `%APPDATA%/GameDevAgent` (or OS equivalent) for persistent storage.
fn resolve_data_dir() -> PathBuf {
    if let Some(proj) = directories::BaseDirs::new() {
        let dir = proj.data_dir().join("GameDevAgent");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let fallback = PathBuf::from(".gda-data");
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

/// Initializes logging, starts the embedded `poem` backend, configures the tray, and runs Tauri.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "game_dev_agent=info,gda_server=info,gda_agent=info".into()),
        )
        .try_init();

    let data_dir = resolve_data_dir();
    info!(data_dir = %data_dir.display(), "starting GameDev Agent desktop host");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(move |app| {
            let server_handle = tauri::async_runtime::block_on(async {
                start_server(ServerConfig {
                    port: 0,
                    token: None,
                    data_dir: data_dir.clone(),
                })
                .await
            })?;

            let host_state = HostState {
                base_url: server_handle.base_url.clone(),
                token: server_handle.token.clone(),
                data_dir: server_handle.data_dir.clone(),
                close_to_tray: AtomicBool::new(false),
                _server_handle: Mutex::new(Some(server_handle)),
            };
            app.manage(host_state);

            // Configure Windows system tray menu
            let show_item = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
            let quit_item =
                MenuItem::with_id(app, "quit", "退出 GameDev Agent", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("GameDev Agent")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.unminimize();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => {
                        if let Some(state) = app.try_state::<HostState>()
                            && let Ok(mut guard) = state._server_handle.lock()
                            && let Some(handle) = guard.take()
                        {
                            handle.shutdown();
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                        && let Some(window) = tray.app_handle().get_webview_window("main")
                    {
                        let _ = window.show();
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && let Some(state) = window.app_handle().try_state::<HostState>()
                && state.close_to_tray.load(Ordering::Relaxed)
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_backend_bootstrap,
            commands::pick_directory,
            commands::pick_files,
            commands::open_in_explorer,
            commands::open_external_url,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_is_maximized,
            commands::set_close_to_tray,
            commands::window_close,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| {
            error!(error = %err, "fatal error while running Tauri application");
        });
}
