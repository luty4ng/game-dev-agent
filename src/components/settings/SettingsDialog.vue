<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from "vue";
import {
  Cpu,
  Database,
  Keyboard,
  Palette,
  Plug,
  ShieldCheck,
  Sparkles,
  X,
} from "lucide-vue-next";
import { useAppStore, type SettingsTabId } from "@/stores/app";
import AppearanceTab from "./AppearanceTab.vue";
import ProvidersTab from "./ProvidersTab.vue";
import SkillsTab from "./SkillsTab.vue";
import McpTab from "./McpTab.vue";
import PermissionsTab from "./PermissionsTab.vue";
import ShortcutsTab from "./ShortcutsTab.vue";
import SystemTab from "./SystemTab.vue";

const appStore = useAppStore();

const navItems: Array<{ id: SettingsTabId; label: string; icon: unknown }> = [
  { id: "appearance", label: "外观与显示", icon: Palette },
  { id: "providers", label: "模型与服务", icon: Cpu },
  { id: "skills", label: "技能库", icon: Sparkles },
  { id: "mcp", label: "扩展与游戏引擎", icon: Plug },
  { id: "permissions", label: "助手与权限", icon: ShieldCheck },
  { id: "shortcuts", label: "快捷键", icon: Keyboard },
  { id: "system", label: "系统与存储", icon: Database },
];

const activeNavLabel = computed(
  () =>
    navItems.find((i) => i.id === appStore.settingsTab)?.label ?? "设置中心"
);

function handleKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && appStore.settingsOpen) {
    appStore.settingsOpen = false;
  }
}

onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <Teleport to="body">
    <Transition name="gda-modal">
      <div
        v-if="appStore.settingsOpen"
        class="fixed inset-0 z-50 flex items-center justify-center p-5 sm:p-8"
        style="background: rgba(0, 0, 0, 0.56); backdrop-filter: blur(5px)"
        @mousedown.self="appStore.settingsOpen = false"
      >
        <div
          role="dialog"
          aria-modal="true"
          aria-label="设置中心"
          class="gda-modal-card w-full max-w-[1040px] h-[86vh] max-h-[800px] rounded-2xl border overflow-hidden flex"
          style="
            background: var(--ds-bg-primary);
            border-color: var(--ds-border-strong);
            box-shadow: var(--ds-shadow-elevated);
          "
        >
          <!-- Left settings rail -->
          <aside
            class="w-[216px] shrink-0 border-r flex flex-col py-4 px-3"
            style="
              background: var(--ds-settings-rail-bg);
              border-color: var(--ds-border-default);
            "
          >
            <div
              class="px-2.5 pb-3 text-[11px] font-semibold tracking-wider uppercase"
              style="color: var(--ds-text-muted)"
            >
              设置
            </div>
            <nav class="space-y-1 flex-1">
              <button
                v-for="item in navItems"
                :key="item.id"
                type="button"
                class="settings-nav-btn"
                :class="{ 'is-active': appStore.settingsTab === item.id }"
                @click="appStore.settingsTab = item.id"
              >
                <component :is="item.icon" class="w-4 h-4 shrink-0" />
                <span class="truncate">{{ item.label }}</span>
              </button>
            </nav>
            <div
              class="pt-3 mt-3 border-t px-2.5 text-[11px] font-mono tabular-nums"
              style="
                border-color: var(--ds-border-default);
                color: var(--ds-text-muted);
              "
            >
              版本 v{{ appStore.bootstrap?.appVersion ?? "0.1.0" }}
            </div>
          </aside>

          <!-- Right content area -->
          <div class="flex-1 flex flex-col min-w-0">
            <header
              class="h-12 shrink-0 border-b px-6 flex items-center justify-between gap-4"
              style="border-color: var(--ds-border-default)"
            >
              <span
                class="text-sm font-semibold truncate"
                style="color: var(--ds-text-primary)"
              >
                {{ activeNavLabel }}
              </span>
              <button
                type="button"
                class="gda-btn gda-btn-subtle gda-btn-icon"
                aria-label="关闭设置"
                title="关闭 (Esc)"
                @click="appStore.settingsOpen = false"
              >
                <X class="w-4 h-4" />
              </button>
            </header>

            <div class="flex-1 overflow-y-auto px-6 pt-6 pb-10 sm:px-7">
              <Transition name="gda-tab" mode="out-in">
                <AppearanceTab
                  v-if="appStore.settingsTab === 'appearance'"
                  key="appearance"
                />
                <ProvidersTab
                  v-else-if="appStore.settingsTab === 'providers'"
                  key="providers"
                />
                <SkillsTab
                  v-else-if="appStore.settingsTab === 'skills'"
                  key="skills"
                />
                <McpTab
                  v-else-if="appStore.settingsTab === 'mcp'"
                  key="mcp"
                />
                <PermissionsTab
                  v-else-if="appStore.settingsTab === 'permissions'"
                  key="permissions"
                />
                <ShortcutsTab
                  v-else-if="appStore.settingsTab === 'shortcuts'"
                  key="shortcuts"
                />
                <SystemTab v-else key="system" />
              </Transition>
            </div>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.settings-nav-btn {
  width: 100%;
  height: 34px;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 10px;
  border-radius: var(--radius-xs);
  border: none;
  background: transparent;
  color: var(--ds-text-secondary);
  font-size: var(--text-xs);
  font-weight: 500;
  text-align: left;
  white-space: nowrap;
  transition:
    background-color 140ms var(--ease-out-expo),
    color 140ms var(--ease-out-expo);
}

.settings-nav-btn:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.settings-nav-btn.is-active {
  background: var(--ds-bg-active);
  color: var(--ds-text-primary);
  font-weight: 600;
}
</style>
