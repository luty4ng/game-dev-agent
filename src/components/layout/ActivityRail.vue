<script setup lang="ts">
import { Plug, Settings, Sparkles } from "lucide-vue-next";
import {
  WORKSPACE_MODULES,
  type WorkspaceModuleId,
} from "@/modules/registry";
import type { SettingsTabId } from "@/stores/app";

defineProps<{
  activeModule: WorkspaceModuleId;
  mcpActiveCount?: number;
  botNeedsYouCount?: number;
}>();

const emit = defineEmits<{
  selectModule: [id: WorkspaceModuleId];
  openSettings: [tab: SettingsTabId];
}>();
</script>

<template>
  <nav
    aria-label="主功能模块"
    class="activity-rail shrink-0 h-full border-r flex flex-col items-center py-2.5 select-none"
    style="
      background: var(--ds-bg-sidebar);
      border-color: var(--ds-border-default);
    "
  >
    <!-- Primary workspace modules -->
    <div class="flex flex-col items-center gap-1.5">
      <button
        v-for="mod in WORKSPACE_MODULES"
        :key="mod.id"
        type="button"
        class="rail-btn relative"
        :class="{ 'is-active': activeModule === mod.id }"
        :title="`${mod.label} (${mod.shortcut})`"
        :aria-label="mod.label"
        :aria-current="activeModule === mod.id ? 'page' : undefined"
        @click="emit('selectModule', mod.id)"
      >
        <component :is="mod.icon" class="w-[18px] h-[18px]" />
        <span
          v-if="mod.id === 'bots' && (botNeedsYouCount ?? 0) > 0"
          class="rail-badge tabular-nums"
        >
          {{ (botNeedsYouCount ?? 0) > 9 ? "9+" : botNeedsYouCount }}
        </span>
      </button>
    </div>

    <!-- Hairline divider -->
    <div
      class="my-3 h-px w-5 shrink-0"
      style="background: var(--ds-border-strong)"
    />

    <!-- Quick capability shortcuts -->
    <div class="flex flex-col items-center gap-1.5">
      <button
        type="button"
        class="rail-btn"
        title="技能库"
        aria-label="打开技能库"
        @click="emit('openSettings', 'skills')"
      >
        <Sparkles class="w-[17px] h-[17px]" />
      </button>
      <button
        type="button"
        class="rail-btn relative"
        title="扩展与游戏引擎"
        aria-label="打开扩展与游戏引擎"
        @click="emit('openSettings', 'mcp')"
      >
        <Plug class="w-[17px] h-[17px]" />
        <span
          v-if="(mcpActiveCount ?? 0) > 0"
          class="rail-dot"
          aria-hidden="true"
        />
      </button>
    </div>

    <div class="flex-1" />

    <!-- Bottom settings trigger -->
    <button
      type="button"
      class="rail-btn"
      title="设置中心 (Ctrl+,)"
      aria-label="打开设置中心"
      @click="emit('openSettings', 'appearance')"
    >
      <Settings class="w-[17px] h-[17px]" />
    </button>
  </nav>
</template>

<style scoped>
.activity-rail {
  width: 50px;
}

.rail-btn {
  width: 36px;
  height: 36px;
  border-radius: 9999px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--ds-text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  transition:
    background-color 150ms var(--ease-out-expo),
    color 150ms var(--ease-out-expo),
    border-color 150ms var(--ease-out-expo),
    transform 120ms var(--ease-out-expo);
}

.rail-btn:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.rail-btn:active {
  transform: scale(0.94);
}

.rail-btn.is-active {
  background: var(--ds-bg-active);
  border-color: var(--ds-border-strong);
  color: var(--ds-text-primary);
}

.rail-dot {
  position: absolute;
  top: 7px;
  right: 7px;
  width: 6px;
  height: 6px;
  border-radius: 9999px;
  background: var(--ds-success);
}

.rail-badge {
  position: absolute;
  top: 2px;
  right: 2px;
  min-width: 15px;
  height: 15px;
  padding: 0 4px;
  border-radius: 9999px;
  background: var(--ds-error);
  color: #ffffff;
  font-size: 10px;
  font-weight: 700;
  line-height: 15px;
  text-align: center;
}
</style>
