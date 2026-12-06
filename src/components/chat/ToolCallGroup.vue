<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  CheckCircle2,
  ChevronRight,
  Clock,
  Loader2,
  Plug,
  Terminal,
  Wrench,
  XCircle,
} from "lucide-vue-next";
import { useSettingsStore } from "@/stores/settings";
import type { ToolExecStatus, ToolSource } from "@/types/api";

export interface ToolDisplayItem {
  id: string;
  source: ToolSource;
  serverName?: string | null;
  toolName: string;
  argsPreview: string;
  status: ToolExecStatus;
  outputPreview?: string | null;
  diffPatch?: string | null;
  durationMs?: number;
}

const props = defineProps<{
  items: ToolDisplayItem[];
  live?: boolean;
}>();

const settingsStore = useSettingsStore();

const allSettled = computed(() =>
  props.items.every(
    (t) =>
      t.status === "succeeded" ||
      t.status === "failed" ||
      t.status === "rejected"
  )
);

const expanded = ref(
  Boolean(props.live) || !settingsStore.settings.autoCollapseSettledGroups
);
const expandedItemIds = ref<Set<string>>(new Set());

watch(allSettled, (settled) => {
  if (settled && settingsStore.settings.autoCollapseSettledGroups) {
    expanded.value = false;
  }
});

function toggleItem(id: string) {
  const next = new Set(expandedItemIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  expandedItemIds.value = next;
}

function statusColor(status: ToolExecStatus): string {
  switch (status) {
    case "succeeded":
      return "var(--ds-success)";
    case "failed":
    case "rejected":
      return "var(--ds-error)";
    case "pending_approval":
      return "var(--ds-warning)";
    default:
      return "var(--ds-purple)";
  }
}
</script>

<template>
  <div
    v-if="items.length > 0"
    class="rounded-lg border overflow-hidden my-2"
    style="
      background: var(--ds-bg-secondary);
      border-color: var(--ds-border-default);
    "
  >
    <button
      type="button"
      class="w-full px-3 py-2 flex items-center gap-2 text-xs text-left transition-colors hover:bg-white/[0.03]"
      style="color: var(--ds-text-secondary)"
      @click="expanded = !expanded"
    >
      <ChevronRight
        class="w-3.5 h-3.5 shrink-0 transition-transform duration-150"
        :class="{ 'rotate-90': expanded }"
      />
      <Loader2
        v-if="!allSettled"
        class="w-3.5 h-3.5 animate-spin shrink-0"
        style="color: var(--ds-purple)"
      />
      <Wrench v-else class="w-3.5 h-3.5 shrink-0" />
      <span class="font-medium truncate">
        {{
          items.length === 1
            ? `工具调用 · ${items[0].toolName}`
            : `工具调用组（${items.length} 步）`
        }}
      </span>
      <span
        class="ml-auto text-[11px] font-mono shrink-0"
        style="color: var(--ds-text-muted)"
      >
        {{ allSettled ? "已完成" : "执行中..." }}
      </span>
    </button>

    <div class="gda-collapse" :class="{ 'is-open': expanded }">
      <div class="gda-collapse-inner">
        <div
          class="border-t divide-y"
          style="border-color: var(--ds-border-default)"
        >
          <div
            v-for="item in items"
            :key="item.id"
            class="px-3 py-2 text-xs"
            style="border-color: var(--ds-border-default)"
          >
            <button
              type="button"
              class="w-full flex items-center gap-2 text-left"
              @click="toggleItem(item.id)"
            >
              <Plug
                v-if="item.source === 'mcp'"
                class="w-3.5 h-3.5 shrink-0"
                style="color: var(--ds-purple)"
              />
              <Terminal
                v-else-if="item.toolName === 'run_command'"
                class="w-3.5 h-3.5 shrink-0"
              />
              <Wrench v-else class="w-3.5 h-3.5 shrink-0" />

              <span class="font-mono font-medium shrink-0">
                {{
                  item.serverName
                    ? `${item.serverName}/${item.toolName}`
                    : item.toolName
                }}
              </span>

              <span
                class="truncate flex-1 min-w-0 font-mono text-[11px]"
                style="color: var(--ds-text-muted)"
              >
                {{ item.argsPreview }}
              </span>

              <span
                v-if="item.durationMs !== undefined"
                class="font-mono text-[11px] tabular-nums shrink-0"
                style="color: var(--ds-text-muted)"
              >
                {{ item.durationMs }}ms
              </span>

              <CheckCircle2
                v-if="item.status === 'succeeded'"
                class="w-3.5 h-3.5 shrink-0"
                :style="{ color: statusColor(item.status) }"
              />
              <XCircle
                v-else-if="item.status === 'failed' || item.status === 'rejected'"
                class="w-3.5 h-3.5 shrink-0"
                :style="{ color: statusColor(item.status) }"
              />
              <Clock
                v-else-if="item.status === 'pending_approval'"
                class="w-3.5 h-3.5 shrink-0"
                :style="{ color: statusColor(item.status) }"
              />
              <Loader2
                v-else
                class="w-3.5 h-3.5 animate-spin shrink-0"
                :style="{ color: statusColor(item.status) }"
              />
            </button>

            <div
              class="gda-collapse"
              :class="{
                'is-open':
                  expandedItemIds.has(item.id) || item.status === 'running',
              }"
            >
              <div class="gda-collapse-inner">
                <div class="mt-2 space-y-2">
                  <pre
                    v-if="item.outputPreview"
                    class="p-2.5 rounded-md font-mono text-[11px] overflow-x-auto max-h-56 overflow-y-auto selectable whitespace-pre-wrap"
                    style="
                      background: var(--ds-code-bg);
                      border: 1px solid var(--ds-border-default);
                      color: var(--ds-text-secondary);
                    "
                  >{{ item.outputPreview }}</pre>

                  <pre
                    v-if="item.diffPatch"
                    class="p-2.5 rounded-md font-mono text-[11px] overflow-x-auto max-h-56 overflow-y-auto selectable whitespace-pre"
                    style="
                      background: var(--ds-code-bg);
                      border: 1px solid var(--ds-border-default);
                      color: var(--ds-text-primary);
                    "
                  >{{ item.diffPatch }}</pre>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
