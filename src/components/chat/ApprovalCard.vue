<script setup lang="ts">
import { AlertTriangle, Check, ShieldAlert, X } from "lucide-vue-next";
import type { PendingApprovalItem } from "@/stores/chat";
import type { ApprovalDecision } from "@/types/api";

defineProps<{
  item: PendingApprovalItem;
}>();

const emit = defineEmits<{
  decide: [approvalId: string, decision: ApprovalDecision];
}>();

function riskBadgeColor(level: PendingApprovalItem["riskLevel"]): string {
  if (level === "high") return "var(--ds-error)";
  if (level === "medium") return "var(--ds-warning)";
  return "var(--ds-success)";
}
</script>

<template>
  <div
    class="rounded-xl border p-4 space-y-3 my-3"
    style="
      background: var(--ds-bg-secondary);
      border-color: color-mix(in oklab, var(--ds-warning) 55%, var(--ds-border-default));
    "
  >
    <div class="flex items-start gap-2.5">
      <ShieldAlert
        v-if="item.riskLevel === 'high'"
        class="w-4 h-4 shrink-0 mt-0.5"
        style="color: var(--ds-error)"
      />
      <AlertTriangle
        v-else
        class="w-4 h-4 shrink-0 mt-0.5"
        style="color: var(--ds-warning)"
      />
      <div class="min-w-0 flex-1">
        <div class="text-xs font-semibold flex items-center gap-2 flex-wrap">
          <span>请求执行工具</span>
          <code class="font-mono">{{ item.toolName }}</code>
          <span
            class="gda-badge gda-badge-mono uppercase"
            :style="{ color: riskBadgeColor(item.riskLevel) }"
          >
            {{ item.riskLevel }}
          </span>
        </div>
        <div
          class="text-xs mt-1 leading-relaxed break-words"
          style="color: var(--ds-text-secondary)"
        >
          {{ item.summary }}
        </div>
      </div>
    </div>

    <pre
      v-if="item.diffPreview"
      class="p-2.5 rounded-lg font-mono text-[11px] overflow-x-auto max-h-52 overflow-y-auto selectable"
      style="
        background: var(--ds-code-bg);
        border: 1px solid var(--ds-border-default);
      "
    >{{ item.diffPreview }}</pre>

    <pre
      v-else
      class="p-2.5 rounded-lg font-mono text-[11px] overflow-x-auto max-h-40 overflow-y-auto selectable"
      style="
        background: var(--ds-code-bg);
        border: 1px solid var(--ds-border-default);
        color: var(--ds-text-secondary);
      "
    >{{ JSON.stringify(item.args, null, 2) }}</pre>

    <div class="flex flex-wrap items-center gap-2 pt-1">
      <button
        type="button"
        class="gda-btn gda-btn-primary gda-btn-sm"
        @click="emit('decide', item.approvalId, 'allow_once')"
      >
        <Check class="w-3.5 h-3.5 shrink-0" />
        <span>允许一次</span>
      </button>
      <button
        type="button"
        class="gda-btn gda-btn-ghost gda-btn-sm"
        @click="emit('decide', item.approvalId, 'allow_session')"
      >
        <span>本会话允许</span>
      </button>
      <button
        type="button"
        class="gda-btn gda-btn-danger gda-btn-sm ml-auto"
        @click="emit('decide', item.approvalId, 'reject')"
      >
        <X class="w-3.5 h-3.5 shrink-0" />
        <span>拒绝</span>
      </button>
    </div>
  </div>
</template>
