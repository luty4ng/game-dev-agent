<script setup lang="ts">
import { ref } from "vue";
import { useAppStore } from "@/stores/app";

const appStore = useAppStore();
const dragging = ref(false);

function startResizeLeft(e: PointerEvent) {
  dragging.value = true;
  const startX = e.clientX;
  const startW = appStore.sidebarWidth;
  const onMove = (ev: PointerEvent) => {
    appStore.sidebarWidth = Math.min(
      400,
      Math.max(220, startW + ev.clientX - startX)
    );
  };
  const onUp = () => {
    dragging.value = false;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

function startResizeRight(e: PointerEvent) {
  dragging.value = true;
  const startX = e.clientX;
  const startW = appStore.workPanelWidth;
  const onMove = (ev: PointerEvent) => {
    appStore.workPanelWidth = Math.min(
      720,
      Math.max(320, startW - (ev.clientX - startX))
    );
  };
  const onUp = () => {
    dragging.value = false;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}
</script>

<template>
  <div class="flex-1 flex min-h-0 overflow-hidden">
    <!-- Left Sidebar (smooth animated pane) -->
    <div
      class="pane-slot h-full shrink-0 overflow-hidden"
      :class="{ 'is-dragging': dragging, 'is-closed': !appStore.sidebarOpen }"
      :style="{
        width: appStore.sidebarOpen ? `${appStore.sidebarWidth}px` : '0px',
      }"
    >
      <div
        class="h-full"
        :style="{ width: `${appStore.sidebarWidth}px` }"
      >
        <slot name="sidebar" />
      </div>
    </div>

    <div
      v-if="appStore.sidebarOpen"
      class="resize-handle"
      title="拖拽调整侧边栏宽度"
      @pointerdown="startResizeLeft"
    />

    <!-- Center ChatSurface -->
    <div class="flex-1 min-w-0 h-full flex flex-col">
      <slot name="main" />
    </div>

    <!-- Right WorkPanel (smooth animated pane) -->
    <div
      v-if="appStore.workPanelOpen"
      class="resize-handle"
      title="拖拽调整 WorkPanel 宽度"
      @pointerdown="startResizeRight"
    />

    <div
      class="pane-slot h-full shrink-0 overflow-hidden"
      :class="{ 'is-dragging': dragging, 'is-closed': !appStore.workPanelOpen }"
      :style="{
        width: appStore.workPanelOpen ? `${appStore.workPanelWidth}px` : '0px',
      }"
    >
      <div
        class="h-full"
        :style="{ width: `${appStore.workPanelWidth}px` }"
      >
        <slot name="workpanel" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.pane-slot {
  transition:
    width 220ms var(--ease-out-expo),
    opacity 180ms var(--ease-out-expo);
  opacity: 1;
}

.pane-slot.is-closed {
  opacity: 0;
  pointer-events: none;
}

.pane-slot.is-dragging {
  transition: none !important;
}

.resize-handle {
  width: 4px;
  margin: 0 -1px;
  z-index: 10;
  cursor: col-resize;
  background: transparent;
  transition: background-color 140ms var(--ease-out-expo);
  flex-shrink: 0;
}

.resize-handle:hover {
  background: color-mix(in oklab, var(--ds-purple) 65%, transparent);
}
</style>
