import { defineStore } from "pinia";
import { ref } from "vue";
import { api } from "@/api/http";
import { getBackendBootstrap } from "@/api/bootstrap";
import type { WorkspaceModuleId } from "@/modules/registry";
import type { BackendBootstrap, HealthResponse } from "@/types/api";

export type SettingsTabId =
  | "appearance"
  | "providers"
  | "skills"
  | "mcp"
  | "permissions"
  | "shortcuts"
  | "system";

export const useAppStore = defineStore("app", () => {
  const bootstrap = ref<BackendBootstrap | null>(null);
  const health = ref<HealthResponse | null>(null);
  const ready = ref(false);
  const bootError = ref<string | null>(null);

  const activeModule = ref<WorkspaceModuleId>("chat");
  const sidebarOpen = ref(true);
  const sidebarWidth = ref(260);
  const workPanelOpen = ref(false);
  const workPanelWidth = ref(420);

  const settingsOpen = ref(false);
  const settingsTab = ref<SettingsTabId>("appearance");

  const toastMessage = ref<{ text: string; kind: "info" | "success" | "error" } | null>(null);
  let toastTimer: number | null = null;

  function showToast(text: string, kind: "info" | "success" | "error" = "info") {
    toastMessage.value = { text, kind };
    if (toastTimer !== null) {
      window.clearTimeout(toastTimer);
    }
    toastTimer = window.setTimeout(() => {
      toastMessage.value = null;
    }, 3200);
  }

  function setActiveModule(id: WorkspaceModuleId) {
    activeModule.value = id;
  }

  function openSettings(tab: SettingsTabId = "appearance") {
    settingsTab.value = tab;
    settingsOpen.value = true;
  }

  async function init() {
    bootError.value = null;
    try {
      bootstrap.value = await getBackendBootstrap();
      await refreshHealth();
      ready.value = true;
    } catch (err) {
      bootError.value = err instanceof Error ? err.message : String(err);
    }
  }

  async function refreshHealth() {
    health.value = await api.get<HealthResponse>("/health");
  }

  return {
    bootstrap,
    health,
    ready,
    bootError,
    activeModule,
    sidebarOpen,
    sidebarWidth,
    workPanelOpen,
    workPanelWidth,
    settingsOpen,
    settingsTab,
    toastMessage,
    showToast,
    setActiveModule,
    openSettings,
    init,
    refreshHealth,
  };
});
