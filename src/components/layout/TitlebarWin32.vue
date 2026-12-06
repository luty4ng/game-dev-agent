<script setup lang="ts">
import { onMounted, ref } from "vue";
import {
  Copy,
  Gamepad2,
  Minus,
  PanelLeft,
  PanelRight,
  Settings,
  Square,
  X,
} from "lucide-vue-next";
import {
  windowClose,
  windowIsMaximized,
  windowMinimize,
  windowToggleMaximize,
} from "@/api/bootstrap";

defineProps<{
  title?: string;
  sidebarOpen?: boolean;
  workPanelOpen?: boolean;
  showPaneControls?: boolean;
}>();

const emit = defineEmits<{
  toggleSidebar: [];
  toggleWorkPanel: [];
  openSettings: [];
}>();

const isMaximized = ref(false);

onMounted(async () => {
  isMaximized.value = await windowIsMaximized();
});

async function handleToggleMax() {
  isMaximized.value = await windowToggleMaximize();
}
</script>

<template>
  <header
    class="flex items-center justify-between shrink-0 select-none border-b"
    style="
      height: var(--ds-toolbar-height);
      background: var(--ds-bg-sidebar);
      border-color: var(--ds-border-default);
    "
  >
    <!-- Left controls -->
    <div class="flex items-center gap-1.5 pl-2.5 shrink-0">
      <button
        v-if="showPaneControls !== false"
        type="button"
        class="gda-btn gda-btn-subtle gda-btn-icon"
        :class="{ 'is-active': sidebarOpen }"
        title="切换侧边栏 (Ctrl+B)"
        aria-label="切换侧边栏"
        @click="emit('toggleSidebar')"
      >
        <PanelLeft class="w-4 h-4" />
      </button>
      <div class="flex items-center gap-2 pl-1 pr-2 whitespace-nowrap">
        <Gamepad2 class="w-4 h-4 shrink-0" style="color: var(--ds-success)" />
        <span
          class="font-semibold tracking-tight whitespace-nowrap"
          style="font-size: var(--text-sm); color: var(--ds-text-primary)"
        >
          GameDev Agent
        </span>
      </div>
    </div>

    <!-- Draggable middle region -->
    <div
      data-tauri-drag-region
      class="flex-1 h-full flex items-center justify-center min-w-0 px-4"
      @dblclick="handleToggleMax"
    >
      <span
        v-if="title"
        data-tauri-drag-region
        class="truncate"
        style="font-size: var(--text-xs); color: var(--ds-text-muted)"
      >
        {{ title }}
      </span>
    </div>

    <!-- Right controls + Win32 caption buttons -->
    <div class="flex items-center h-full shrink-0">
      <div class="flex items-center gap-1 pr-2">
        <button
          v-if="showPaneControls !== false"
          type="button"
          class="gda-btn gda-btn-subtle gda-btn-icon"
          :class="{ 'is-active': workPanelOpen }"
          title="切换工作面板 (Ctrl+J)"
          aria-label="切换工作面板"
          @click="emit('toggleWorkPanel')"
        >
          <PanelRight class="w-4 h-4" />
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-subtle gda-btn-icon"
          title="设置 (Ctrl+,)"
          aria-label="打开设置"
          @click="emit('openSettings')"
        >
          <Settings class="w-4 h-4" />
        </button>
      </div>

      <!-- Native Win32 138px caption area -->
      <div
        class="flex items-center h-full"
        style="width: var(--ds-window-controls-width)"
      >
        <button
          type="button"
          class="win-caption-btn"
          aria-label="最小化"
          @click="windowMinimize"
        >
          <Minus class="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          class="win-caption-btn"
          :aria-label="isMaximized ? '还原' : '最大化'"
          @click="handleToggleMax"
        >
          <Copy v-if="isMaximized" class="w-3 h-3" />
          <Square v-else class="w-3 h-3" />
        </button>
        <button
          type="button"
          class="win-caption-btn win-close-btn"
          aria-label="关闭"
          @click="windowClose"
        >
          <X class="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  </header>
</template>

<style scoped>
.win-caption-btn {
  flex: 1;
  height: 100%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  color: var(--ds-text-secondary);
  transition:
    background-color 120ms var(--ease-out-expo),
    color 120ms var(--ease-out-expo);
}

.win-caption-btn:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.win-close-btn:hover {
  background: #e81123;
  color: #ffffff;
}
</style>
