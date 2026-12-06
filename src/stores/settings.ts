import { defineStore } from "pinia";
import { ref } from "vue";
import { api } from "@/api/http";
import { setCloseToTrayNative } from "@/api/bootstrap";
import type { AppSettings, RuntimeHealth } from "@/types/api";

const DEFAULT_SETTINGS: AppSettings = {
  theme: "dark",
  fontScale: 1.0,
  density: "comfortable",
  autoCollapseThinking: true,
  autoCollapseSettledGroups: true,
  contextDisplayMode: "used",
  sendOnEnter: true,
  defaultPermissionMode: "ask",
  maxAgentSteps: 30,
  autoCompactThreshold: 0.85,
  preferredShell: "pwsh",
  providerMaxRetries: 3,
  redisUrl: "redis://127.0.0.1:6379/0",
  redisEnabled: true,
  closeToTray: false,
  defaultModelId: null,
};

export const useSettingsStore = defineStore("settings", () => {
  const settings = ref<AppSettings>({ ...DEFAULT_SETTINGS });
  const loaded = ref(false);
  const saving = ref(false);

  function applyDomAppearance(s: AppSettings) {
    const root = document.documentElement;
    let resolvedTheme: "dark" | "light" = "dark";
    if (s.theme === "light") {
      resolvedTheme = "light";
    } else if (s.theme === "system") {
      resolvedTheme = window.matchMedia("(prefers-color-scheme: dark)").matches
        ? "dark"
        : "light";
    }
    root.setAttribute("data-theme", resolvedTheme);
    root.setAttribute("data-density", s.density || "comfortable");
    root.style.setProperty("--font-scale", String(s.fontScale || 1.0));
  }

  async function load() {
    const res = await api.get<AppSettings>("/settings");
    settings.value = { ...DEFAULT_SETTINGS, ...res };
    applyDomAppearance(settings.value);
    await setCloseToTrayNative(settings.value.closeToTray);
    loaded.value = true;
  }

  async function patch(partial: Partial<AppSettings>) {
    saving.value = true;
    try {
      const updated = await api.patch<AppSettings>("/settings", partial);
      settings.value = { ...DEFAULT_SETTINGS, ...updated };
      applyDomAppearance(settings.value);
      if (partial.closeToTray !== undefined) {
        await setCloseToTrayNative(settings.value.closeToTray);
      }
    } finally {
      saving.value = false;
    }
  }

  async function testRedis(
    redisUrl: string,
    enabled: boolean,
    persist = true
  ): Promise<RuntimeHealth> {
    const res = await api.post<RuntimeHealth>("/system/redis/test", {
      redisUrl,
      enabled,
      persist,
    });
    if (persist) {
      settings.value.redisUrl = redisUrl;
      settings.value.redisEnabled = enabled;
    }
    return res;
  }

  return {
    settings,
    loaded,
    saving,
    load,
    patch,
    testRedis,
    applyDomAppearance,
  };
});
