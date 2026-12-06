<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Columns2, GitBranch, RefreshCw, Rows2 } from "lucide-vue-next";
import { useWorkPanelStore } from "@/stores/workPanel";
import { useChatStore } from "@/stores/chat";

const props = defineProps<{
  projectId: string | null;
}>();

const wp = useWorkPanelStore();
const chatStore = useChatStore();
const viewMode = ref<"unified" | "split">("unified");
const selectedKey = ref<string | null>(null);

interface DiffEntry {
  key: string;
  label: string;
  source: "git" | "session";
  status: string;
  patch: string;
}

const allDiffs = computed<DiffEntry[]>(() => {
  const list: DiffEntry[] = [];
  if (wp.gitDiff?.files) {
    for (const f of wp.gitDiff.files) {
      list.push({
        key: `git:${f.path}`,
        label: f.path,
        source: "git",
        status: f.status || "M",
        patch: f.patch || "(untracked or binary change)",
      });
    }
  }
  for (const exec of chatStore.toolExecutions) {
    if (exec.diffPatch) {
      list.push({
        key: `tool:${exec.id}`,
        label: `${exec.toolName} (${exec.id.slice(0, 6)})`,
        source: "session",
        status: "Agent",
        patch: exec.diffPatch,
      });
    }
  }
  return list;
});

const activeDiff = computed(
  () =>
    allDiffs.value.find((d) => d.key === selectedKey.value) ??
    allDiffs.value[0] ??
    null
);

const splitRows = computed(() => {
  if (!activeDiff.value) return [];
  const lines = activeDiff.value.patch.split(/\r?\n/);
  const rows: Array<{
    left: string;
    right: string;
    leftKind: string;
    rightKind: string;
  }> = [];
  for (const line of lines) {
    if (line.startsWith("-") && !line.startsWith("---")) {
      rows.push({ left: line, right: "", leftKind: "del", rightKind: "empty" });
    } else if (line.startsWith("+") && !line.startsWith("+++")) {
      rows.push({ left: "", right: line, leftKind: "empty", rightKind: "add" });
    } else {
      rows.push({
        left: line,
        right: line,
        leftKind: line.startsWith("@@") ? "hunk" : "ctx",
        rightKind: line.startsWith("@@") ? "hunk" : "ctx",
      });
    }
  }
  return rows;
});

function refresh() {
  if (props.projectId) {
    void wp.loadGitDiff(props.projectId);
  }
}

watch(
  () => props.projectId,
  (pid) => {
    if (pid) void wp.loadGitDiff(pid);
  },
  { immediate: true }
);
</script>

<template>
  <div class="flex-1 flex flex-col min-h-0">
    <!-- Toolbar -->
    <div
      class="px-3 py-1.5 border-b flex items-center justify-between gap-2 text-xs shrink-0"
      style="border-color: var(--ds-border-default)"
    >
      <div class="flex items-center gap-1.5 min-w-0">
        <GitBranch class="w-3.5 h-3.5 shrink-0" style="color: var(--ds-purple)" />
        <span class="font-mono truncate">
          {{ wp.gitDiff?.branch || "工作区变更" }}
        </span>
      </div>
      <div class="flex items-center gap-1 shrink-0">
        <button
          type="button"
          class="p-1 rounded"
          :style="{
            background:
              viewMode === 'unified' ? 'var(--ds-bg-active)' : 'transparent',
          }"
          title="行内 Diff (Unified)"
          @click="viewMode = 'unified'"
        >
          <Rows2 class="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          class="p-1 rounded"
          :style="{
            background:
              viewMode === 'split' ? 'var(--ds-bg-active)' : 'transparent',
          }"
          title="分栏 Diff (Split)"
          @click="viewMode = 'split'"
        >
          <Columns2 class="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          class="p-1 rounded hover:bg-white/10"
          title="刷新 Diff"
          @click="refresh"
        >
          <RefreshCw class="w-3.5 h-3.5" />
        </button>
      </div>
    </div>

    <!-- Changed file selector -->
    <div
      v-if="allDiffs.length > 0"
      class="max-h-36 overflow-y-auto border-b py-1 shrink-0"
      style="border-color: var(--ds-border-default)"
    >
      <button
        v-for="item in allDiffs"
        :key="item.key"
        type="button"
        class="w-full px-3 py-1 flex items-center justify-between gap-2 text-left text-xs font-mono hover:bg-white/5"
        :style="{
          background:
            activeDiff?.key === item.key ? 'var(--ds-bg-active)' : 'transparent',
        }"
        @click="selectedKey = item.key"
      >
        <span class="truncate">{{ item.label }}</span>
        <span
          class="text-[10px] px-1.5 rounded shrink-0"
          style="
            background: var(--ds-bg-tertiary);
            color: var(--ds-text-secondary);
          "
        >
          {{ item.status }}
        </span>
      </button>
    </div>

    <!-- Diff body -->
    <div
      v-if="!activeDiff"
      class="flex-1 flex items-center justify-center text-xs p-6 text-center"
      style="color: var(--ds-text-muted)"
    >
      当前工程暂无未提交 Git Diff 或本次会话文件修改记录
    </div>

    <div
      v-else-if="viewMode === 'unified'"
      class="flex-1 overflow-auto font-mono text-[11px] selectable p-2"
      style="background: var(--ds-code-bg)"
    >
      <div
        v-for="(line, i) in activeDiff.patch.split(/\r?\n/)"
        :key="i"
        class="px-2 whitespace-pre leading-5"
        :style="{
          background:
            line.startsWith('+') && !line.startsWith('+++')
              ? 'var(--ds-diff-add-bg)'
              : line.startsWith('-') && !line.startsWith('---')
                ? 'var(--ds-diff-del-bg)'
                : 'transparent',
          color: line.startsWith('@@')
            ? 'var(--ds-purple)'
            : 'var(--ds-text-primary)',
        }"
      >
        {{ line || " " }}
      </div>
    </div>

    <div
      v-else
      class="flex-1 overflow-auto font-mono text-[11px] selectable"
      style="background: var(--ds-code-bg)"
    >
      <div
        v-for="(row, i) in splitRows"
        :key="i"
        class="grid grid-cols-2 border-b"
        style="border-color: var(--ds-border-default)"
      >
        <div
          class="px-2 py-0.5 whitespace-pre overflow-x-hidden border-r"
          :style="{
            borderColor: 'var(--ds-border-default)',
            background:
              row.leftKind === 'del' ? 'var(--ds-diff-del-bg)' : 'transparent',
            color:
              row.leftKind === 'hunk'
                ? 'var(--ds-purple)'
                : 'var(--ds-text-primary)',
          }"
        >
          {{ row.left || " " }}
        </div>
        <div
          class="px-2 py-0.5 whitespace-pre overflow-x-hidden"
          :style="{
            background:
              row.rightKind === 'add' ? 'var(--ds-diff-add-bg)' : 'transparent',
            color:
              row.rightKind === 'hunk'
                ? 'var(--ds-purple)'
                : 'var(--ds-text-primary)',
          }"
        >
          {{ row.right || " " }}
        </div>
      </div>
    </div>
  </div>
</template>
