import { invoke } from "@tauri-apps/api/core";
import type { BackendBootstrap } from "@/types/api";

let cachedBootstrap: BackendBootstrap | null = null;

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function getBackendBootstrap(): Promise<BackendBootstrap> {
  if (cachedBootstrap) {
    return cachedBootstrap;
  }

  if (isTauriRuntime()) {
    cachedBootstrap = await invoke<BackendBootstrap>("get_backend_bootstrap");
    return cachedBootstrap;
  }

  // Fallback for standalone browser development against a manual `gda-server`
  const baseUrl = import.meta.env.VITE_GDA_BASE_URL ?? "http://127.0.0.1:47900";
  const token = import.meta.env.VITE_GDA_TOKEN ?? "dev-token";
  cachedBootstrap = {
    baseUrl,
    token,
    appVersion: "0.1.0-dev",
    dataDir: ".gda-data",
  };
  return cachedBootstrap;
}

export async function pickDirectoryNative(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("pick_directory");
}

export async function pickFilesNative(
  filters?: Array<{ name: string; extensions: string[] }>
): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  return invoke<string[]>("pick_files", { filters: filters ?? null });
}

export async function openInExplorerNative(path: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("open_in_explorer", { path });
}

export async function openExternalUrlNative(url: string): Promise<void> {
  if (isTauriRuntime()) {
    await invoke("open_external_url", { url });
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export async function windowMinimize(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke("window_minimize");
  }
}

export async function windowToggleMaximize(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("window_toggle_maximize");
}

export async function windowIsMaximized(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("window_is_maximized");
}

export async function windowClose(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke("window_close");
  }
}

export async function setCloseToTrayNative(enabled: boolean): Promise<void> {
  if (isTauriRuntime()) {
    await invoke("set_close_to_tray", { enabled });
  }
}
