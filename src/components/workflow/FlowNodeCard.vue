<script setup lang="ts">
import { computed } from "vue";
import { Handle, Position } from "@vue-flow/core";
import {
  CheckCircle2,
  Clock,
  Loader2,
  ShieldAlert,
  XCircle,
} from "lucide-vue-next";
import { getNodeMeta } from "@/data/workflowNodes";
import type { WorkflowNodeKind, WorkflowNodeRunState } from "@/types/v2";

const props = defineProps<{
  id: string;
  selected?: boolean;
  data: {
    kind: WorkflowNodeKind;
    label: string;
    config: Record<string, unknown>;
    runState?: WorkflowNodeRunState;
  };
}>();

const meta = computed(() => getNodeMeta(props.data.kind));

const summaryLine = computed(() => {
  const cfg = props.data.config ?? {};
  switch (props.data.kind) {
    case "text_input":
      return String(cfg.text ?? "点击右侧填写输入文本");
    case "file_picker":
    case "file_io":
      return String(cfg.path ?? "未指定文件路径");
    case "llm_chat":
    case "agent_task":
      return String(cfg.prompt ?? "{{input}}");
    case "shell_cmd":
      return String(cfg.command ?? "未配置命令");
    case "mcp_tool":
      return String(cfg.toolName ?? "未选择 MCP 工具");
    case "condition_foreach":
      return cfg.mode === "foreach"
        ? "列表逐项拆分批处理"
        : `条件：${String(cfg.operator ?? "contains")} "${String(cfg.matchValue ?? "")}"`;
    case "approval_output":
      return cfg.requireApproval ? "暂停等待人工审批" : "直接输出预览结果";
    case "json_extract":
      return cfg.fieldPath ? `提取字段：${String(cfg.fieldPath)}` : "解析整段 JSON";
    default:
      return meta.value.category;
  }
});

const statusClass = computed(() => {
  const st = props.data.runState?.status;
  return st ? `is-${st}` : "";
});
</script>

<template>
  <div
    class="flow-node-card"
    :class="[statusClass, { 'is-selected': selected }]"
  >
    <!-- Header -->
    <div class="flow-node-header">
      <span
        class="w-2 h-2 rounded-full shrink-0"
        :style="{ background: meta.accent }"
      />
      <span class="text-xs font-semibold truncate flex-1">
        {{ data.label || meta.label }}
      </span>
      <span class="shrink-0 flex items-center gap-1 text-[10px] font-mono">
        <Loader2
          v-if="data.runState?.status === 'running'"
          class="w-3.5 h-3.5 animate-spin"
          style="color: var(--ds-purple)"
        />
        <ShieldAlert
          v-else-if="data.runState?.status === 'waiting_approval'"
          class="w-3.5 h-3.5"
          style="color: var(--ds-warning)"
        />
        <CheckCircle2
          v-else-if="data.runState?.status === 'succeeded'"
          class="w-3.5 h-3.5"
          style="color: var(--ds-success)"
        />
        <XCircle
          v-else-if="data.runState?.status === 'failed'"
          class="w-3.5 h-3.5"
          style="color: var(--ds-error)"
        />
        <Clock
          v-else-if="data.runState?.status === 'skipped'"
          class="w-3 h-3"
          style="color: var(--ds-text-muted)"
        />
        <span
          v-if="data.runState?.durationMs !== undefined && data.runState?.durationMs !== null"
          style="color: var(--ds-text-muted)"
        >
          {{ data.runState.durationMs }}ms
        </span>
      </span>
    </div>

    <!-- Compact body -->
    <div class="px-3 py-2 space-y-1">
      <div class="text-[10px]" style="color: var(--ds-text-muted)">
        {{ meta.label }} · {{ meta.category }}
      </div>
      <div
        class="text-[11px] font-mono truncate"
        style="color: var(--ds-text-secondary)"
      >
        {{ summaryLine }}
      </div>
      <div
        v-if="data.runState?.error"
        class="text-[10px] truncate"
        style="color: var(--ds-error)"
      >
        {{ data.runState.error }}
      </div>
    </div>

    <!-- Typed Ports -->
    <Handle
      v-if="meta.portIn"
      id="in"
      type="target"
      :position="Position.Left"
      class="flow-handle"
    />

    <template v-if="meta.portOut === 'single'">
      <Handle
        id="out"
        type="source"
        :position="Position.Right"
        class="flow-handle"
      />
    </template>

    <template v-else-if="meta.portOut === 'branch'">
      <Handle
        id="true"
        type="source"
        :position="Position.Right"
        class="flow-handle flow-handle-true"
        style="top: 38%"
        title="命中分支 (True)"
      />
      <Handle
        id="false"
        type="source"
        :position="Position.Right"
        class="flow-handle flow-handle-false"
        style="top: 72%"
        title="未命中分支 (False)"
      />
    </template>
  </div>
</template>

<style scoped>
.flow-node-card {
  width: 224px;
  border-radius: var(--radius-md);
  border: 1px solid var(--ds-border-strong);
  background: var(--ds-bg-elevated);
  color: var(--ds-text-primary);
  box-shadow: var(--ds-shadow-soft);
  transition:
    border-color 150ms var(--ease-out-expo),
    box-shadow 150ms var(--ease-out-expo),
    opacity 150ms var(--ease-out-expo);
}

.flow-node-card.is-selected {
  border-color: var(--ds-purple);
  box-shadow: 0 0 0 2px color-mix(in oklab, var(--ds-purple) 30%, transparent);
}

.flow-node-card.is-running {
  border-color: var(--ds-purple);
  box-shadow: 0 0 0 3px color-mix(in oklab, var(--ds-purple) 26%, transparent);
}

.flow-node-card.is-waiting_approval {
  border-color: var(--ds-warning);
  box-shadow: 0 0 0 3px color-mix(in oklab, var(--ds-warning) 28%, transparent);
}

.flow-node-card.is-succeeded {
  border-color: color-mix(in oklab, var(--ds-success) 75%, transparent);
}

.flow-node-card.is-failed {
  border-color: var(--ds-error);
}

.flow-node-card.is-skipped {
  opacity: 0.48;
}

.flow-node-header {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 7px 10px;
  border-bottom: 1px solid var(--ds-border-default);
  border-top-left-radius: var(--radius-md);
  border-top-right-radius: var(--radius-md);
  background: var(--ds-bg-secondary);
}

.flow-handle {
  width: 10px !important;
  height: 10px !important;
  border: 2px solid var(--ds-bg-primary) !important;
  background: var(--ds-text-secondary) !important;
}

.flow-handle-true {
  background: var(--ds-success) !important;
}

.flow-handle-false {
  background: var(--ds-warning) !important;
}
</style>
