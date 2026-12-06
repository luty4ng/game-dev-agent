<script setup lang="ts">
import { computed } from "vue";
import {
  FolderTree,
  GitCompareArrows,
  Terminal as TerminalIcon,
} from "lucide-vue-next";
import { useWorkPanelStore, type WorkPanelTab } from "@/stores/workPanel";
import { useProjectsStore } from "@/stores/projects";
import { useSessionsStore } from "@/stores/sessions";
import FileTree from "./FileTree.vue";
import FilePreviewEditor from "./FilePreviewEditor.vue";
import DiffReviewPane from "./DiffReviewPane.vue";
import TerminalPane from "./TerminalPane.vue";

const wp = useWorkPanelStore();
const projectsStore = useProjectsStore();
const sessionsStore = useSessionsStore();

const activeProjectId = computed(
  () =>
    sessionsStore.activeSession?.projectId ??
    projectsStore.activeProjectId ??
    null
);

const tabs: Array<{ id: WorkPanelTab; label: string; icon: unknown }> = [
  { id: "files", label: "文件", icon: FolderTree },
  { id: "review", label: "变更", icon: GitCompareArrows },
  { id: "terminal", label: "终端", icon: TerminalIcon },
];
</script>

<template>
  <aside
    class="h-full flex flex-col border-l"
    style="
      background: var(--ds-bg-sidebar);
      border-color: var(--ds-border-default);
    "
  >
    <!-- Tab header -->
    <div
      class="h-11 shrink-0 px-2.5 border-b flex items-center gap-1"
      style="border-color: var(--ds-border-default)"
    >
      <div class="gda-segmented">
        <button
          v-for="t in tabs"
          :key="t.id"
          type="button"
          class="gda-segmented-item"
          :class="{ 'is-active': wp.activeTab === t.id }"
          @click="wp.activeTab = t.id"
        >
          <component :is="t.icon" class="w-3.5 h-3.5 shrink-0" />
          <span>{{ t.label }}</span>
        </button>
      </div>
    </div>

    <!-- Animated tab content -->
    <Transition name="gda-tab" mode="out-in">
      <!-- Files tab -->
      <div
        v-if="wp.activeTab === 'files'"
        key="files"
        class="flex-1 flex flex-col min-h-0"
      >
        <template v-if="activeProjectId">
          <FileTree :project-id="activeProjectId" />
          <FilePreviewEditor :file="wp.selectedFile" />
        </template>
        <div
          v-else
          class="flex-1 flex items-center justify-center p-6 text-center text-xs leading-relaxed"
          style="color: var(--ds-text-muted)"
        >
          请先在左侧边栏添加并选择一个游戏工程目录，即可在此浏览文件树与代码预览。
        </div>
      </div>

      <!-- Review Diff tab -->
      <DiffReviewPane
        v-else-if="wp.activeTab === 'review'"
        key="review"
        :project-id="activeProjectId"
      />

      <!-- ConPTY Terminal tab -->
      <TerminalPane
        v-else
        key="terminal"
        :project-id="activeProjectId"
      />
    </Transition>
  </aside>
</template>
