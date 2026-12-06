<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  ChevronDown,
  ChevronRight,
  FileCode2,
  Folder,
  RefreshCw,
} from "lucide-vue-next";
import { useWorkPanelStore, type FileEntry } from "@/stores/workPanel";

const props = defineProps<{
  projectId: string;
}>();

const wp = useWorkPanelStore();
const expandedDirs = ref<Set<string>>(new Set());

interface FlatNode {
  entry: FileEntry;
  depth: number;
}

const visibleNodes = computed<FlatNode[]>(() => {
  const result: FlatNode[] = [];
  function walk(dirPath: string, depth: number) {
    const items = wp.dirCache.get(dirPath) ?? [];
    for (const entry of items) {
      result.push({ entry, depth });
      if (entry.isDir && expandedDirs.value.has(entry.path)) {
        walk(entry.path, depth + 1);
      }
    }
  }
  walk(".", 0);
  return result;
});

async function refresh() {
  wp.clearProjectCache();
  expandedDirs.value = new Set();
  await wp.loadDir(props.projectId, ".");
  void wp.loadFlatFiles(props.projectId);
}

async function handleNodeClick(entry: FileEntry) {
  if (entry.isDir) {
    const next = new Set(expandedDirs.value);
    if (next.has(entry.path)) {
      next.delete(entry.path);
    } else {
      next.add(entry.path);
      if (!wp.dirCache.has(entry.path)) {
        await wp.loadDir(props.projectId, entry.path);
      }
    }
    expandedDirs.value = next;
  } else {
    await wp.openFile(props.projectId, entry.path);
  }
}

watch(
  () => props.projectId,
  (pid) => {
    if (pid) void refresh();
  },
  { immediate: true }
);
</script>

<template>
  <div
    class="h-56 shrink-0 border-b flex flex-col"
    style="border-color: var(--ds-border-default)"
  >
    <div
      class="px-3 py-1.5 flex items-center justify-between text-[11px] border-b shrink-0"
      style="
        border-color: var(--ds-border-default);
        color: var(--ds-text-muted);
      "
    >
      <span>工作区文件（已自动忽略引擎缓存目录）</span>
      <button
        type="button"
        class="p-1 rounded hover:bg-white/10"
        title="刷新文件树"
        @click="refresh"
      >
        <RefreshCw class="w-3 h-3" />
      </button>
    </div>

    <div class="flex-1 overflow-y-auto py-1">
      <button
        v-for="node in visibleNodes"
        :key="node.entry.path"
        type="button"
        class="w-full py-1 pr-2 flex items-center gap-1.5 text-left text-xs transition-colors hover:bg-white/5"
        :style="{
          paddingLeft: `${10 + node.depth * 14}px`,
          background:
            wp.selectedFile?.path === node.entry.path
              ? 'var(--ds-bg-active)'
              : 'transparent',
          color: 'var(--ds-text-primary)',
        }"
        @click="handleNodeClick(node.entry)"
      >
        <template v-if="node.entry.isDir">
          <ChevronDown
            v-if="expandedDirs.has(node.entry.path)"
            class="w-3 h-3 shrink-0"
            style="color: var(--ds-text-muted)"
          />
          <ChevronRight
            v-else
            class="w-3 h-3 shrink-0"
            style="color: var(--ds-text-muted)"
          />
          <Folder
            class="w-3.5 h-3.5 shrink-0"
            style="color: var(--ds-warning)"
          />
        </template>
        <template v-else>
          <span class="w-3 shrink-0" />
          <FileCode2
            class="w-3.5 h-3.5 shrink-0"
            style="color: var(--ds-text-secondary)"
          />
        </template>
        <span class="truncate font-mono">{{ node.entry.name }}</span>
      </button>
    </div>
  </div>
</template>
