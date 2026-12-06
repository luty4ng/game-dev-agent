<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import {
  VueFlow,
  type Connection,
  type Edge,
  type Node,
} from "@vue-flow/core";
import { Background } from "@vue-flow/background";
import { Controls } from "@vue-flow/controls";
import { MiniMap } from "@vue-flow/minimap";
import "@vue-flow/core/dist/style.css";
import "@vue-flow/core/dist/theme-default.css";
import "@vue-flow/controls/dist/style.css";
import "@vue-flow/minimap/dist/style.css";
import {
  Check,
  Download,
  Play,
  Plus,
  Save,
  ShieldAlert,
  Square,
  Trash2,
  Upload,
  Workflow,
  X,
} from "lucide-vue-next";
import {
  STARTER_WORKFLOW_TEMPLATES,
  WORKFLOW_NODE_CATALOG,
  getNodeMeta,
} from "@/data/workflowNodes";
import FlowNodeCard from "./FlowNodeCard.vue";
import { useWorkflowsStore } from "@/stores/workflows";
import { useProjectsStore } from "@/stores/projects";
import { useProvidersStore } from "@/stores/providers";
import { useCapabilitiesStore } from "@/stores/capabilities";
import { useAppStore } from "@/stores/app";
import type { WorkflowGraph, WorkflowNode, WorkflowNodeKind } from "@/types/v2";

const workflowsStore = useWorkflowsStore();
const projectsStore = useProjectsStore();
const providersStore = useProvidersStore();
const capStore = useCapabilitiesStore();
const appStore = useAppStore();

const canvasNodes = shallowRef<Node[]>([]);
const canvasEdges = shallowRef<Edge[]>([]);
const workflowName = ref("");
const workflowProjectId = ref("");
const selectedNodeId = ref<string | null>(null);
const paletteOpen = ref(false);
const saving = ref(false);
const approvalDraft = ref("");
const importInputRef = ref<HTMLInputElement | null>(null);

const allMcpTools = computed(() =>
  capStore.mcpServers.flatMap((s) =>
    s.tools.map((t) => ({
      namespacedName: t.namespacedName,
      label: `${s.server.name} · ${t.name}`,
    }))
  )
);

const selectedNode = computed<Node | null>(
  () => canvasNodes.value.find((n) => n.id === selectedNodeId.value) ?? null
);

const selectedRunState = computed(() =>
  selectedNodeId.value
    ? workflowsStore.nodeStates[selectedNodeId.value] ?? null
    : null
);

watch(
  () => workflowsStore.pendingApproval,
  (pa) => {
    if (pa) {
      approvalDraft.value = pa.previewText;
      selectedNodeId.value = pa.nodeId;
    }
  }
);

function syncFromStoreWorkflow() {
  const wf = workflowsStore.activeWorkflow;
  if (!wf) {
    canvasNodes.value = [];
    canvasEdges.value = [];
    workflowName.value = "";
    workflowProjectId.value = "";
    selectedNodeId.value = null;
    return;
  }
  workflowName.value = wf.name;
  workflowProjectId.value = wf.projectId ?? "";
  canvasNodes.value = wf.graph.nodes.map((n) => ({
    id: n.id,
    type: "gdaNode",
    position: { x: n.position.x, y: n.position.y },
    data: {
      kind: n.kind,
      label: n.label,
      config: { ...n.config },
      maxRetries: n.maxRetries ?? 0,
      runState: workflowsStore.nodeStates[n.id],
    },
  }));
  canvasEdges.value = wf.graph.edges.map((e) => ({
    id: e.id,
    source: e.source,
    sourceHandle: e.sourceHandle ?? undefined,
    target: e.target,
    targetHandle: e.targetHandle ?? undefined,
    animated: workflowsStore.running,
    style: {
      stroke:
        e.sourceHandle === "true"
          ? "#22c55e"
          : e.sourceHandle === "false"
            ? "#f59e0b"
            : "#8b5cf6",
      strokeWidth: 2,
    },
  }));
}

watch(() => workflowsStore.activeWorkflowId, syncFromStoreWorkflow, {
  immediate: true,
});

// Keep live runState synced onto nodes without resetting drag positions
watch(
  () => workflowsStore.nodeStates,
  (states) => {
    canvasNodes.value = canvasNodes.value.map((n) => ({
      ...n,
      data: {
        ...n.data,
        runState: states[n.id],
      },
    }));
  },
  { deep: true }
);

watch(
  () => workflowsStore.running,
  (isRunning) => {
    canvasEdges.value = canvasEdges.value.map((e) => ({
      ...e,
      animated: isRunning,
    }));
  }
);

function serializeGraph(): WorkflowGraph {
  const nodes: WorkflowNode[] = canvasNodes.value.map((n) => ({
    id: n.id,
    kind: n.data.kind as WorkflowNodeKind,
    label: String(n.data.label ?? ""),
    position: { x: Math.round(n.position.x), y: Math.round(n.position.y) },
    config: { ...(n.data.config ?? {}) },
    maxRetries: Number(n.data.maxRetries ?? 0),
  }));
  const edges = canvasEdges.value.map((e) => ({
    id: e.id,
    source: e.source,
    sourceHandle: e.sourceHandle ?? null,
    target: e.target,
    targetHandle: e.targetHandle ?? null,
    portType:
      e.sourceHandle === "true" || e.sourceHandle === "false" ? "BOOL" : "TEXT",
  }));
  return { nodes, edges };
}

function handleConnect(conn: Connection) {
  if (!conn.source || !conn.target || conn.source === conn.target) return;
  const edgeId = `e_${conn.source}_${conn.sourceHandle ?? "out"}_${conn.target}_${Date.now()}`;
  canvasEdges.value = [
    ...canvasEdges.value,
    {
      id: edgeId,
      source: conn.source,
      sourceHandle: conn.sourceHandle ?? undefined,
      target: conn.target,
      targetHandle: conn.targetHandle ?? undefined,
      animated: workflowsStore.running,
      style: {
        stroke:
          conn.sourceHandle === "true"
            ? "#22c55e"
            : conn.sourceHandle === "false"
              ? "#f59e0b"
              : "#8b5cf6",
        strokeWidth: 2,
      },
    },
  ];
}

function addNodeToCanvas(kind: WorkflowNodeKind) {
  const meta = getNodeMeta(kind);
  const idx = canvasNodes.value.length + 1;
  const id = `node_${kind}_${Date.now().toString(36)}`;
  const newNode: Node = {
    id,
    type: "gdaNode",
    position: { x: 80 + (idx % 4) * 250, y: 80 + Math.floor(idx / 4) * 140 },
    data: {
      kind,
      label: meta.label,
      config: { ...meta.defaultConfig },
      maxRetries: 0,
    },
  };
  canvasNodes.value = [...canvasNodes.value, newNode];
  selectedNodeId.value = id;
  paletteOpen.value = false;
}

function removeSelectedNode() {
  if (!selectedNodeId.value) return;
  const id = selectedNodeId.value;
  canvasNodes.value = canvasNodes.value.filter((n) => n.id !== id);
  canvasEdges.value = canvasEdges.value.filter(
    (e) => e.source !== id && e.target !== id
  );
  selectedNodeId.value = null;
}

function updateSelectedConfig(key: string, value: unknown) {
  if (!selectedNodeId.value) return;
  canvasNodes.value = canvasNodes.value.map((n) =>
    n.id === selectedNodeId.value
      ? { ...n, data: { ...n.data, config: { ...n.data.config, [key]: value } } }
      : n
  );
}

function updateSelectedField(key: "label" | "maxRetries", value: unknown) {
  if (!selectedNodeId.value) return;
  canvasNodes.value = canvasNodes.value.map((n) =>
    n.id === selectedNodeId.value ? { ...n, data: { ...n.data, [key]: value } } : n
  );
}

async function createFromTemplate(
  tpl: (typeof STARTER_WORKFLOW_TEMPLATES)[number]
) {
  try {
    await workflowsStore.createWorkflow({
      name: tpl.name,
      description: tpl.description,
      projectId: projectsStore.activeProjectId ?? null,
      graph: JSON.parse(JSON.stringify(tpl.graph)) as WorkflowGraph,
    });
    syncFromStoreWorkflow();
    appStore.showToast(`已创建工作流「${tpl.name}」`, "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "创建失败", "error");
  }
}

async function handleSave(): Promise<boolean> {
  if (!workflowsStore.activeWorkflow) return false;
  saving.value = true;
  try {
    await workflowsStore.saveWorkflow(workflowsStore.activeWorkflow.id, {
      name: workflowName.value.trim() || "未命名工作流",
      projectId: workflowProjectId.value || null,
      graph: serializeGraph(),
    });
    appStore.showToast("工作流已保存", "success");
    return true;
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "保存失败", "error");
    return false;
  } finally {
    saving.value = false;
  }
}

async function handleRun() {
  if (!workflowsStore.activeWorkflow) return;
  const saved = await handleSave();
  if (!saved) return;
  try {
    await workflowsStore.startRun(workflowsStore.activeWorkflow.id);
    appStore.showToast("工作流开始执行", "info");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "启动失败", "error");
  }
}

function exportJson() {
  if (!workflowsStore.activeWorkflow) return;
  const payload = {
    schemaVersion: 1,
    name: workflowName.value.trim() || workflowsStore.activeWorkflow.name,
    description: workflowsStore.activeWorkflow.description,
    graph: serializeGraph(),
  };
  const blob = new Blob([JSON.stringify(payload, null, 2)], {
    type: "application/json",
  });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `${payload.name}.gda-flow.json`;
  a.click();
  URL.revokeObjectURL(url);
  appStore.showToast("已导出无密钥 .gda-flow.json 文件", "success");
}

async function handleImportFile(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0];
  if (!file) return;
  try {
    const raw = await file.text();
    const parsed = JSON.parse(raw) as {
      name?: string;
      description?: string;
      graph?: WorkflowGraph;
    };
    if (!parsed.graph || !Array.isArray(parsed.graph.nodes)) {
      throw new Error("无效的工作流 JSON 结构");
    }
    await workflowsStore.createWorkflow({
      name: parsed.name || file.name.replace(/\.gda-flow\.json$/i, ""),
      description: parsed.description || "",
      projectId: projectsStore.activeProjectId ?? null,
      graph: parsed.graph,
    });
    syncFromStoreWorkflow();
    appStore.showToast("已导入工作流", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "导入失败", "error");
  } finally {
    if (importInputRef.value) importInputRef.value.value = "";
  }
}

onMounted(async () => {
  await workflowsStore.fetchWorkflows();
  syncFromStoreWorkflow();
});

onBeforeUnmount(() => {
  workflowsStore.closeStream();
});
</script>

<template>
  <div class="flex-1 flex min-w-0 h-full overflow-hidden">
    <!-- Left Workflow List Rail -->
    <aside
      class="w-[232px] shrink-0 h-full border-r flex flex-col"
      style="
        background: var(--ds-bg-sidebar);
        border-color: var(--ds-border-default);
      "
    >
      <div
        class="h-11 px-3 border-b flex items-center justify-between gap-2 shrink-0"
        style="border-color: var(--ds-border-default)"
      >
        <span class="text-xs font-semibold">工作流画布</span>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="gda-btn gda-btn-subtle gda-btn-icon"
            title="导入 .gda-flow.json"
            @click="importInputRef?.click()"
          >
            <Upload class="w-3.5 h-3.5" />
          </button>
          <input
            ref="importInputRef"
            type="file"
            accept=".json"
            class="hidden"
            @change="handleImportFile"
          />
          <button
            type="button"
            class="gda-btn gda-btn-primary gda-btn-sm"
            @click="createFromTemplate(STARTER_WORKFLOW_TEMPLATES[1])"
          >
            <Plus class="w-3.5 h-3.5 shrink-0" />
            <span>新建</span>
          </button>
        </div>
      </div>

      <div class="p-2 space-y-1 flex-1 overflow-y-auto">
        <div
          v-if="workflowsStore.workflows.length === 0"
          class="p-3 space-y-2.5 text-center"
        >
          <p class="text-xs leading-relaxed m-0" style="color: var(--ds-text-muted)">
            暂无已保存的工作流，可从示例模板快速体验。
          </p>
          <button
            type="button"
            class="gda-btn gda-btn-secondary gda-btn-sm w-full"
            @click="createFromTemplate(STARTER_WORKFLOW_TEMPLATES[0])"
          >
            创建示例审批分流流
          </button>
        </div>

        <button
          v-for="wf in workflowsStore.workflows"
          :key="wf.id"
          type="button"
          class="wf-list-item group"
          :class="{ 'is-active': workflowsStore.activeWorkflowId === wf.id }"
          @click="workflowsStore.selectWorkflow(wf.id)"
        >
          <Workflow class="w-3.5 h-3.5 shrink-0" style="color: var(--ds-purple)" />
          <span class="flex-1 truncate text-left">{{ wf.name }}</span>
          <span
            class="text-[10px] font-mono shrink-0"
            style="color: var(--ds-text-muted)"
          >
            {{ wf.graph.nodes.length }}
          </span>
        </button>
      </div>

      <div
        class="p-2 border-t space-y-1 shrink-0"
        style="border-color: var(--ds-border-default)"
      >
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-sm w-full justify-start"
          @click="createFromTemplate(STARTER_WORKFLOW_TEMPLATES[0])"
        >
          <Plus class="w-3.5 h-3.5 shrink-0" />
          <span>载入示例分流模板</span>
        </button>
      </div>
    </aside>

    <!-- Center ComfyUI-style Canvas -->
    <div class="flex-1 min-w-0 h-full flex flex-col relative overflow-hidden">
      <!-- Empty Canvas Splash -->
      <div
        v-if="!workflowsStore.activeWorkflow"
        class="flex-1 flex items-center justify-center p-6 workflow-empty-bg"
      >
        <div class="max-w-md w-full gda-settings-panel py-10 px-6 text-center space-y-4">
          <div
            class="w-11 h-11 rounded-2xl border mx-auto flex items-center justify-center"
            style="
              background: var(--ds-bg-primary);
              border-color: var(--ds-border-strong);
            "
          >
            <Workflow class="w-5 h-5" />
          </div>
          <div class="space-y-1">
            <div class="text-sm font-semibold">可视化游戏开发工作流画布</div>
            <p class="text-xs leading-relaxed m-0" style="color: var(--ds-text-muted)">
              拖拽节点并连接强类型端口，串联模型、自主 Agent、脚本命令、Unity/Blender MCP 工具与人工审批门，一键执行并实时高亮状态。
            </p>
          </div>
          <div class="flex items-center justify-center gap-2">
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              @click="createFromTemplate(STARTER_WORKFLOW_TEMPLATES[0])"
            >
              <Plus class="w-4 h-4 shrink-0" />
              <span>体验示例画布</span>
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-secondary"
              @click="createFromTemplate(STARTER_WORKFLOW_TEMPLATES[1])"
            >
              新建空白画布
            </button>
          </div>
        </div>
      </div>

      <!-- Active Workflow Canvas -->
      <template v-else>
        <!-- Canvas Toolbar -->
        <header
          class="h-11 px-3 border-b flex items-center justify-between gap-2 shrink-0 z-20"
          style="
            background: var(--ds-bg-secondary);
            border-color: var(--ds-border-default);
          "
        >
          <div class="flex items-center gap-2 min-w-0">
            <input
              v-model="workflowName"
              class="gda-input !h-7 w-48 font-medium"
              placeholder="工作流名称"
            />
            <select
              v-model="workflowProjectId"
              class="gda-select !h-7 w-40 !text-xs"
            >
              <option value="">不绑定工程</option>
              <option
                v-for="p in projectsStore.projects"
                :key="p.id"
                :value="p.id"
              >
                {{ p.name }}
              </option>
            </select>

            <div class="relative">
              <button
                type="button"
                class="gda-btn gda-btn-secondary gda-btn-sm"
                @click="paletteOpen = !paletteOpen"
              >
                <Plus class="w-3.5 h-3.5 shrink-0" />
                <span>添加节点</span>
              </button>

              <Transition name="gda-popover">
                <div
                  v-if="paletteOpen"
                  class="absolute top-full left-0 mt-1.5 w-64 rounded-xl border p-2 z-40 space-y-1 max-h-80 overflow-y-auto"
                  style="
                    background: var(--ds-bg-elevated);
                    border-color: var(--ds-border-strong);
                    box-shadow: var(--ds-shadow-elevated);
                  "
                >
                  <button
                    v-for="meta in WORKFLOW_NODE_CATALOG"
                    :key="meta.kind"
                    type="button"
                    class="w-full px-2.5 py-2 rounded-lg text-left text-xs flex items-center gap-2.5 transition-colors hover:bg-white/[0.06]"
                    @click="addNodeToCanvas(meta.kind)"
                  >
                    <span
                      class="w-2.5 h-2.5 rounded-full shrink-0"
                      :style="{ background: meta.accent }"
                    />
                    <span class="flex-1 font-medium">{{ meta.label }}</span>
                    <span
                      class="text-[10px] shrink-0"
                      style="color: var(--ds-text-muted)"
                    >
                      {{ meta.category }}
                    </span>
                  </button>
                </div>
              </Transition>
            </div>
          </div>

          <div class="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              class="gda-btn gda-btn-ghost gda-btn-sm"
              title="导出 .gda-flow.json（不含密钥）"
              @click="exportJson"
            >
              <Download class="w-3.5 h-3.5 shrink-0" />
              <span>导出</span>
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-secondary gda-btn-sm"
              :disabled="saving"
              @click="handleSave"
            >
              <Save class="w-3.5 h-3.5 shrink-0" />
              <span>{{ saving ? "保存中..." : "保存" }}</span>
            </button>
            <button
              v-if="workflowsStore.running"
              type="button"
              class="gda-btn gda-btn-danger gda-btn-sm"
              @click="workflowsStore.cancelActiveRun()"
            >
              <Square class="w-3.5 h-3.5 shrink-0" />
              <span>停止</span>
            </button>
            <button
              v-else
              type="button"
              class="gda-btn gda-btn-primary gda-btn-sm"
              :disabled="canvasNodes.length === 0"
              @click="handleRun"
            >
              <Play class="w-3.5 h-3.5 shrink-0" />
              <span>运行工作流</span>
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-subtle gda-btn-icon"
              title="删除此工作流"
              style="color: var(--ds-error)"
              @click="workflowsStore.deleteWorkflow(workflowsStore.activeWorkflow.id)"
            >
              <Trash2 class="w-3.5 h-3.5" />
            </button>
          </div>
        </header>

        <!-- Vue Flow Canvas -->
        <div class="flex-1 min-h-0 relative" @click="paletteOpen = false">
          <VueFlow
            v-model:nodes="canvasNodes"
            v-model:edges="canvasEdges"
            :default-viewport="{ x: 20, y: 20, zoom: 1 }"
            :min-zoom="0.35"
            :max-zoom="2"
            fit-view-on-init
            class="gda-vue-flow"
            @connect="handleConnect"
            @node-click="({ node }) => (selectedNodeId = node.id)"
            @pane-click="selectedNodeId = null"
          >
            <Background pattern-color="rgba(148, 163, 184, 0.22)" :gap="22" />
            <Controls />
            <MiniMap
              node-color="#3f3f46"
              mask-color="rgba(0, 0, 0, 0.35)"
            />

            <template #node-gdaNode="nodeProps">
              <FlowNodeCard
                :id="nodeProps.id"
                :selected="nodeProps.selected"
                :data="nodeProps.data"
              />
            </template>
          </VueFlow>
        </div>
      </template>
    </div>

    <!-- Right Node Inspector & Live Approval Drawer -->
    <aside
      v-if="selectedNode || workflowsStore.pendingApproval"
      class="w-[330px] shrink-0 h-full border-l flex flex-col overflow-hidden"
      style="
        background: var(--ds-bg-sidebar);
        border-color: var(--ds-border-default);
      "
    >
      <div
        class="h-11 px-3.5 border-b flex items-center justify-between gap-2 shrink-0"
        style="border-color: var(--ds-border-default)"
      >
        <span class="text-xs font-semibold truncate">
          {{
            workflowsStore.pendingApproval
              ? "人工审批门 · 等待放行"
              : `节点检查器 · ${selectedNode?.data.label}`
          }}
        </span>
        <button
          type="button"
          class="gda-btn gda-btn-subtle gda-btn-icon"
          @click="selectedNodeId = null"
        >
          <X class="w-3.5 h-3.5" />
        </button>
      </div>

      <div class="flex-1 overflow-y-auto p-4 space-y-4">
        <!-- Pending Approval Card -->
        <div
          v-if="workflowsStore.pendingApproval"
          class="p-3.5 rounded-xl border space-y-3"
          style="
            background: color-mix(in oklab, var(--ds-warning) 10%, var(--ds-bg-secondary));
            border-color: var(--ds-warning);
          "
        >
          <div class="flex items-center gap-2 text-xs font-semibold" style="color: var(--ds-warning)">
            <ShieldAlert class="w-4 h-4 shrink-0" />
            <span>{{ workflowsStore.pendingApproval.prompt }}</span>
          </div>
          <textarea
            v-model="approvalDraft"
            rows="6"
            class="gda-textarea font-mono selectable"
          />
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="gda-btn gda-btn-danger gda-btn-sm"
              @click="workflowsStore.approvePendingNode(false)"
            >
              拒绝中止
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-primary gda-btn-sm"
              @click="workflowsStore.approvePendingNode(true, approvalDraft)"
            >
              <Check class="w-3.5 h-3.5 shrink-0" />
              <span>批准并继续</span>
            </button>
          </div>
        </div>

        <!-- Selected Node Editor -->
        <template v-if="selectedNode">
          <div>
            <label class="gda-label">节点名称</label>
            <input
              :value="selectedNode.data.label"
              class="gda-input"
              @input="
                updateSelectedField(
                  'label',
                  ($event.target as HTMLInputElement).value
                )
              "
            />
          </div>

          <div v-if="selectedNode.data.kind === 'text_input'">
            <label class="gda-label">输入文本内容</label>
            <textarea
              rows="5"
              class="gda-textarea"
              :value="String(selectedNode.data.config.text ?? '')"
              @input="
                updateSelectedConfig(
                  'text',
                  ($event.target as HTMLTextAreaElement).value
                )
              "
            />
          </div>

          <div
            v-else-if="
              selectedNode.data.kind === 'file_picker' ||
              selectedNode.data.kind === 'file_io'
            "
            class="space-y-3"
          >
            <div v-if="selectedNode.data.kind === 'file_io'">
              <label class="gda-label">读写模式</label>
              <select
                class="gda-select"
                :value="String(selectedNode.data.config.mode ?? 'read')"
                @change="
                  updateSelectedConfig(
                    'mode',
                    ($event.target as HTMLSelectElement).value
                  )
                "
              >
                <option value="read">读取文件</option>
                <option value="write">写入文件</option>
              </select>
            </div>
            <div>
              <label class="gda-label">工程内相对路径</label>
              <input
                class="gda-input font-mono"
                :value="String(selectedNode.data.config.path ?? '')"
                placeholder="Assets/Scripts/Player.cs"
                @input="
                  updateSelectedConfig(
                    'path',
                    ($event.target as HTMLInputElement).value
                  )
                "
              />
            </div>
            <div v-if="selectedNode.data.config.mode === 'write'">
              <label class="gda-label">写入内容模板（支持 &#123;&#123;input&#125;&#125;）</label>
              <textarea
                rows="4"
                class="gda-textarea font-mono"
                :value="String(selectedNode.data.config.content ?? '{{input}}')"
                @input="
                  updateSelectedConfig(
                    'content',
                    ($event.target as HTMLTextAreaElement).value
                  )
                "
              />
            </div>
          </div>

          <div
            v-else-if="
              selectedNode.data.kind === 'llm_chat' ||
              selectedNode.data.kind === 'agent_task'
            "
            class="space-y-3"
          >
            <div>
              <label class="gda-label">执行模型</label>
              <select
                class="gda-select"
                :value="String(selectedNode.data.config.modelId ?? '')"
                @change="
                  updateSelectedConfig(
                    'modelId',
                    ($event.target as HTMLSelectElement).value
                  )
                "
              >
                <option value="">默认可用模型</option>
                <option
                  v-for="m in providersStore.enabledModels"
                  :key="m.id"
                  :value="m.id"
                >
                  {{ m.displayName }}
                </option>
              </select>
            </div>
            <div v-if="selectedNode.data.kind === 'llm_chat'">
              <label class="gda-label">系统提示词</label>
              <textarea
                rows="3"
                class="gda-textarea"
                :value="String(selectedNode.data.config.systemPrompt ?? '')"
                @input="
                  updateSelectedConfig(
                    'systemPrompt',
                    ($event.target as HTMLTextAreaElement).value
                  )
                "
              />
            </div>
            <div>
              <label class="gda-label">任务提示词（支持 &#123;&#123;input&#125;&#125; 引用上游输出）</label>
              <textarea
                rows="5"
                class="gda-textarea"
                :value="String(selectedNode.data.config.prompt ?? '{{input}}')"
                @input="
                  updateSelectedConfig(
                    'prompt',
                    ($event.target as HTMLTextAreaElement).value
                  )
                "
              />
            </div>
          </div>

          <div v-else-if="selectedNode.data.kind === 'json_extract'">
            <label class="gda-label">提取字段路径（如 result.items，留空保留整段 JSON）</label>
            <input
              class="gda-input font-mono"
              :value="String(selectedNode.data.config.fieldPath ?? '')"
              @input="
                updateSelectedConfig(
                  'fieldPath',
                  ($event.target as HTMLInputElement).value
                )
              "
            />
          </div>

          <div v-else-if="selectedNode.data.kind === 'shell_cmd'">
            <label class="gda-label">PowerShell / CMD 命令</label>
            <textarea
              rows="3"
              class="gda-textarea font-mono"
              :value="String(selectedNode.data.config.command ?? '')"
              @input="
                updateSelectedConfig(
                  'command',
                  ($event.target as HTMLTextAreaElement).value
                )
              "
            />
          </div>

          <div v-else-if="selectedNode.data.kind === 'mcp_tool'" class="space-y-3">
            <div>
              <label class="gda-label">目标 MCP 工具</label>
              <select
                class="gda-select"
                :value="String(selectedNode.data.config.toolName ?? '')"
                @change="
                  updateSelectedConfig(
                    'toolName',
                    ($event.target as HTMLSelectElement).value
                  )
                "
              >
                <option value="">请选择已连接的引擎工具...</option>
                <option
                  v-for="t in allMcpTools"
                  :key="t.namespacedName"
                  :value="t.namespacedName"
                >
                  {{ t.label }}
                </option>
              </select>
            </div>
            <div>
              <label class="gda-label">调用参数 JSON</label>
              <textarea
                rows="4"
                class="gda-textarea font-mono"
                :value="String(selectedNode.data.config.argsJson ?? '{}')"
                @input="
                  updateSelectedConfig(
                    'argsJson',
                    ($event.target as HTMLTextAreaElement).value
                  )
                "
              />
            </div>
          </div>

          <div
            v-else-if="selectedNode.data.kind === 'condition_foreach'"
            class="space-y-3"
          >
            <div>
              <label class="gda-label">控制模式</label>
              <select
                class="gda-select"
                :value="String(selectedNode.data.config.mode ?? 'condition')"
                @change="
                  updateSelectedConfig(
                    'mode',
                    ($event.target as HTMLSelectElement).value
                  )
                "
              >
                <option value="condition">条件分支（绿口 True / 橙口 False）</option>
                <option value="foreach">列表批处理拆分（按行或 JSON 数组）</option>
              </select>
            </div>
            <template v-if="selectedNode.data.config.mode !== 'foreach'">
              <div>
                <label class="gda-label">判断规则</label>
                <select
                  class="gda-select"
                  :value="String(selectedNode.data.config.operator ?? 'contains')"
                  @change="
                    updateSelectedConfig(
                      'operator',
                      ($event.target as HTMLSelectElement).value
                    )
                  "
                >
                  <option value="contains">包含关键字</option>
                  <option value="not_contains">不包含关键字</option>
                  <option value="equals">完全等于</option>
                  <option value="non_empty">输出非空</option>
                </select>
              </div>
              <div>
                <label class="gda-label">匹配关键字</label>
                <input
                  class="gda-input font-mono"
                  :value="String(selectedNode.data.config.matchValue ?? '')"
                  @input="
                    updateSelectedConfig(
                      'matchValue',
                      ($event.target as HTMLInputElement).value
                    )
                  "
                />
              </div>
            </template>
          </div>

          <div
            v-else-if="selectedNode.data.kind === 'approval_output'"
            class="space-y-3"
          >
            <label class="flex items-center gap-2 text-xs cursor-pointer">
              <input
                type="checkbox"
                :checked="Boolean(selectedNode.data.config.requireApproval)"
                style="accent-color: var(--ds-purple)"
                @change="
                  updateSelectedConfig(
                    'requireApproval',
                    ($event.target as HTMLInputElement).checked
                  )
                "
              />
              <span>执行到本节点时暂停等待人工审批</span>
            </label>
            <div>
              <label class="gda-label">输出模板（支持 &#123;&#123;input&#125;&#125;）</label>
              <textarea
                rows="3"
                class="gda-textarea font-mono"
                :value="String(selectedNode.data.config.template ?? '{{input}}')"
                @input="
                  updateSelectedConfig(
                    'template',
                    ($event.target as HTMLTextAreaElement).value
                  )
                "
              />
            </div>
          </div>

          <div>
            <label class="gda-label">失败自动重试次数（0–5，防死循环）</label>
            <input
              type="number"
              min="0"
              max="5"
              class="gda-input font-mono w-24"
              :value="Number(selectedNode.data.maxRetries ?? 0)"
              @change="
                updateSelectedField(
                  'maxRetries',
                  Number(($event.target as HTMLInputElement).value)
                )
              "
            />
          </div>

          <!-- Live Node Execution Result -->
          <div
            v-if="selectedRunState"
            class="p-3 rounded-xl border space-y-2"
            style="
              background: var(--ds-bg-primary);
              border-color: var(--ds-border-default);
            "
          >
            <div class="flex items-center justify-between text-xs">
              <span class="font-semibold">最近运行输出</span>
              <span class="gda-badge gda-badge-mono">
                {{ selectedRunState.status }}
              </span>
            </div>
            <pre
              v-if="selectedRunState.output"
              class="text-[11px] font-mono whitespace-pre-wrap break-all max-h-48 overflow-y-auto selectable m-0"
              style="color: var(--ds-text-secondary)"
            >{{
                typeof selectedRunState.output.text === "string"
                  ? selectedRunState.output.text
                  : JSON.stringify(selectedRunState.output, null, 2)
              }}</pre>
            <div
              v-if="selectedRunState.error"
              class="text-xs font-mono break-all"
              style="color: var(--ds-error)"
            >
              {{ selectedRunState.error }}
            </div>
          </div>

          <div
            class="pt-3 border-t flex justify-end"
            style="border-color: var(--ds-border-default)"
          >
            <button
              type="button"
              class="gda-btn gda-btn-danger gda-btn-sm"
              @click="removeSelectedNode"
            >
              <Trash2 class="w-3.5 h-3.5 shrink-0" />
              <span>删除节点</span>
            </button>
          </div>
        </template>
      </div>
    </aside>
  </div>
</template>

<style scoped>
.wf-list-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 9px;
  border-radius: var(--radius-xs);
  border: 1px solid transparent;
  background: transparent;
  color: var(--ds-text-secondary);
  font-size: var(--text-xs);
  transition:
    background-color 140ms var(--ease-out-expo),
    color 140ms var(--ease-out-expo);
}

.wf-list-item:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.wf-list-item.is-active {
  background: var(--ds-bg-active);
  border-color: var(--ds-border-default);
  color: var(--ds-text-primary);
  font-weight: 500;
}

.workflow-empty-bg {
  background-color: var(--ds-bg-primary);
  background-image: radial-gradient(
    circle,
    color-mix(in oklab, var(--ds-text-muted) 26%, transparent) 1px,
    transparent 1px
  );
  background-size: 22px 22px;
}

.gda-vue-flow {
  background: var(--ds-bg-primary);
}

:deep(.vue-flow__controls) {
  background: var(--ds-bg-elevated);
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--radius-sm);
  overflow: hidden;
  box-shadow: var(--ds-shadow-soft);
}

:deep(.vue-flow__controls-button) {
  background: transparent;
  border-bottom-color: var(--ds-border-default);
  fill: var(--ds-text-secondary);
}

:deep(.vue-flow__controls-button:hover) {
  background: var(--ds-bg-hover);
  fill: var(--ds-text-primary);
}

:deep(.vue-flow__minimap) {
  background: var(--ds-bg-secondary);
  border: 1px solid var(--ds-border-default);
  border-radius: var(--radius-sm);
}
</style>
