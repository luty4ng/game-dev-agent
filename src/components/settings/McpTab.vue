<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import {
  CheckCircle2,
  Download,
  Gamepad2,
  Plus,
  RefreshCw,
  Trash2,
  Wrench,
  XCircle,
} from "lucide-vue-next";
import { useCapabilitiesStore } from "@/stores/capabilities";
import { useProjectsStore } from "@/stores/projects";
import { useAppStore } from "@/stores/app";
import { api } from "@/api/http";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";
import type { McpScope, McpTransport } from "@/types/api";

interface McpPresetTemplate {
  id: string;
  displayName: string;
  presetTag: string;
  description: string;
  defaultName: string;
  transport: McpTransport;
  configJson: Record<string, unknown>;
}

const capStore = useCapabilitiesStore();
const projectsStore = useProjectsStore();
const appStore = useAppStore();

const presets = ref<McpPresetTemplate[]>([]);
const scopeFilter = ref<"all" | McpScope>("all");
const showAddForm = ref(false);
const showImportForm = ref(false);
const reconnectingId = ref<string | null>(null);
const expandedToolsId = ref<string | null>(null);

const formName = ref("");
const formScope = ref<McpScope>("global");
const formTransport = ref<McpTransport>("stdio");
const formCommand = ref("uvx");
const formArgs = ref("");
const formUrl = ref("http://127.0.0.1:8080/mcp");
const formPresetTag = ref<string | null>("custom");

const importJsonText = ref(
  `{\n  "mcpServers": {\n    "unity": {\n      "url": "http://127.0.0.1:8080/mcp"\n    }\n  }\n}`
);

const filteredServers = computed(() =>
  capStore.mcpServers.filter(
    (s) => scopeFilter.value === "all" || s.server.scope === scopeFilter.value
  )
);

function transportLabel(transport: McpTransport): string {
  if (transport === "stdio") return "本地命令行";
  if (transport === "streamable_http") return "流式网络接口";
  return "事件流接口";
}

function applyPreset(p: McpPresetTemplate) {
  showAddForm.value = true;
  showImportForm.value = false;
  formName.value = p.defaultName;
  formTransport.value = p.transport;
  formPresetTag.value = p.presetTag;
  if (p.transport === "stdio") {
    formCommand.value = String(p.configJson.command ?? "uvx");
    const argsArr = Array.isArray(p.configJson.args) ? p.configJson.args : [];
    formArgs.value = argsArr.join(" ");
  } else {
    formUrl.value = String(p.configJson.url ?? "http://127.0.0.1:8080/mcp");
  }
}

async function submitNewServer() {
  if (!formName.value.trim()) return;
  const configJson: Record<string, unknown> =
    formTransport.value === "stdio"
      ? {
          command: formCommand.value.trim(),
          args: formArgs.value.trim().split(/\s+/).filter(Boolean),
          env: {},
        }
      : {
          url: formUrl.value.trim(),
          headers: {},
        };

  try {
    const view = await capStore.createMcpServer({
      scope: formScope.value,
      projectId:
        formScope.value === "project" ? projectsStore.activeProjectId : null,
      name: formName.value.trim(),
      transport: formTransport.value,
      configJson,
      presetTag: formPresetTag.value,
    });
    showAddForm.value = false;
    formName.value = "";
    if (view.connected) {
      appStore.showToast(
        `已连接扩展服务「${view.server.name}」（${view.tools.length} 个工具）`,
        "success"
      );
    } else {
      appStore.showToast(
        `已保存「${view.server.name}」：${view.lastError ?? "待引擎启动后重连"}`,
        "info"
      );
    }
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "添加扩展服务失败",
      "error"
    );
  }
}

async function handleReconnect(id: string) {
  reconnectingId.value = id;
  try {
    const updated = await capStore.reconnectMcpServer(id);
    if (updated.connected) {
      appStore.showToast(
        `重连成功：发现 ${updated.tools.length} 个工具`,
        "success"
      );
    } else {
      appStore.showToast(updated.lastError ?? "连接失败", "error");
    }
  } finally {
    reconnectingId.value = null;
  }
}

async function submitImportJson() {
  try {
    const count = await capStore.importMcpJson(
      importJsonText.value,
      formScope.value,
      projectsStore.activeProjectId
    );
    showImportForm.value = false;
    appStore.showToast(`已导入 ${count} 个扩展服务`, "success");
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "导入配置失败",
      "error"
    );
  }
}

onMounted(async () => {
  await capStore.fetchMcpServers(projectsStore.activeProjectId);
  try {
    presets.value = await api.get<McpPresetTemplate[]>("/mcp/presets");
  } catch {
    presets.value = [];
  }
});
</script>

<template>
  <div class="gda-settings-page">
    <div class="gda-settings-header">
      <div>
        <h2 class="gda-settings-title">扩展服务与游戏引擎预设</h2>
        <p class="gda-settings-desc">
          内置扩展协议客户端，支持本地命令行与流式网络接口接入 Unity、Blender、Unreal 等游戏引擎工具，自动注入对话助手。
        </p>
      </div>
      <div class="flex items-center gap-2 shrink-0">
        <button
          type="button"
          class="gda-btn gda-btn-ghost"
          @click="
            showImportForm = !showImportForm;
            showAddForm = false;
          "
        >
          <Download class="w-3.5 h-3.5 shrink-0" />
          <span>导入配置</span>
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-primary"
          @click="
            showAddForm = !showAddForm;
            showImportForm = false;
          "
        >
          <Plus class="w-3.5 h-3.5 shrink-0" />
          <span>添加服务</span>
        </button>
      </div>
    </div>

    <!-- Game engine presets (spacious grouped rows) -->
    <section class="gda-settings-section">
      <div class="gda-settings-section-title">游戏引擎一键模板</div>
      <div class="gda-settings-group">
        <div
          v-for="p in presets"
          :key="p.id"
          class="gda-settings-row"
        >
          <div class="gda-settings-row-info">
            <div class="flex items-center gap-2">
              <Gamepad2
                class="w-4 h-4 shrink-0"
                style="color: var(--ds-success)"
              />
              <span class="text-sm font-medium">{{ p.displayName }}</span>
              <span class="gda-badge">{{ transportLabel(p.transport) }}</span>
            </div>
            <div class="gda-settings-row-sub">
              {{ p.description }}
            </div>
          </div>
          <button
            type="button"
            class="gda-btn gda-btn-secondary gda-btn-sm"
            @click="applyPreset(p)"
          >
            使用模板
          </button>
        </div>
      </div>
    </section>

    <!-- Collapsible manual add form -->
    <div class="gda-collapse" :class="{ 'is-open': showAddForm }">
      <div class="gda-collapse-inner">
        <div
          class="gda-settings-panel space-y-4 mb-1"
          style="border-color: var(--ds-border-strong)"
        >
          <div class="text-sm font-semibold">配置扩展服务</div>
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
            <div>
              <label class="gda-label">唯一标识名称</label>
              <input
                v-model="formName"
                class="gda-input font-mono"
                placeholder="例如 unity / blender"
              />
            </div>
            <div>
              <label class="gda-label">生效范围</label>
              <select v-model="formScope" class="gda-select">
                <option value="global">全局</option>
                <option v-if="projectsStore.activeProjectId" value="project">
                  当前工程
                </option>
              </select>
            </div>
            <div>
              <label class="gda-label">连接方式</label>
              <select v-model="formTransport" class="gda-select">
                <option value="stdio">本地命令行（子进程）</option>
                <option value="streamable_http">流式网络接口</option>
                <option value="sse">事件流接口</option>
              </select>
            </div>
          </div>

          <div
            v-if="formTransport === 'stdio'"
            class="grid grid-cols-1 sm:grid-cols-3 gap-3.5"
          >
            <div>
              <label class="gda-label">启动命令</label>
              <input
                v-model="formCommand"
                class="gda-input font-mono"
                placeholder="例如 uvx / npx / python"
              />
            </div>
            <div class="sm:col-span-2">
              <label class="gda-label">启动参数（空格分隔）</label>
              <input
                v-model="formArgs"
                class="gda-input font-mono"
                placeholder="blender-mcp"
              />
            </div>
          </div>

          <div v-else>
            <label class="gda-label">服务接口地址</label>
            <input
              v-model="formUrl"
              class="gda-input font-mono"
              placeholder="http://127.0.0.1:8080/mcp"
            />
          </div>

          <div class="flex justify-end gap-2 pt-1">
            <button
              type="button"
              class="gda-btn gda-btn-ghost"
              @click="showAddForm = false"
            >
              取消
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              :disabled="!formName.trim()"
              @click="submitNewServer"
            >
              保存并连接
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Collapsible JSON importer -->
    <div class="gda-collapse" :class="{ 'is-open': showImportForm }">
      <div class="gda-collapse-inner">
        <div
          class="gda-settings-panel space-y-3 mb-1"
          style="border-color: var(--ds-border-strong)"
        >
          <div class="text-sm font-semibold">
            粘贴标准扩展服务配置（支持常见桌面助手格式）
          </div>
          <textarea
            v-model="importJsonText"
            rows="6"
            class="gda-textarea font-mono selectable"
          />
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="gda-btn gda-btn-ghost"
              @click="showImportForm = false"
            >
              取消
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              @click="submitImportJson"
            >
              一键导入并连接
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Configured servers -->
    <section class="gda-settings-section">
      <div class="flex items-center justify-between gap-3">
        <div class="gda-settings-section-title">
          已配置服务（{{ filteredServers.length }}）
        </div>
        <div class="gda-segmented">
          <button
            v-for="sc in (['all', 'global', 'project'] as const)"
            :key="sc"
            type="button"
            class="gda-segmented-item"
            :class="{ 'is-active': scopeFilter === sc }"
            @click="scopeFilter = sc"
          >
            {{ sc === "all" ? "全部" : sc === "global" ? "全局" : "项目级" }}
          </button>
        </div>
      </div>

      <div class="gda-settings-group">
        <div
          v-if="filteredServers.length === 0"
          class="px-4 py-8 text-center text-xs"
          style="color: var(--ds-text-muted)"
        >
          尚未配置扩展服务，点击上方游戏引擎一键模板即可快速添加。
        </div>

        <div
          v-for="item in filteredServers"
          :key="item.server.id"
          class="border-b last:border-b-0"
          style="border-color: var(--ds-border-default)"
        >
          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="flex items-center gap-2 flex-wrap">
                <CheckCircle2
                  v-if="item.connected"
                  class="w-4 h-4 shrink-0"
                  style="color: var(--ds-success)"
                />
                <XCircle
                  v-else
                  class="w-4 h-4 shrink-0"
                  style="color: var(--ds-text-muted)"
                />
                <span class="text-sm font-medium font-mono">
                  {{ item.server.name }}
                </span>
                <span class="gda-badge">
                  {{ transportLabel(item.server.transport) }}
                </span>
                <span class="gda-badge">
                  {{ item.server.scope === "global" ? "全局" : "项目级" }}
                </span>
              </div>
              <div
                v-if="item.lastError"
                class="mt-1.5 text-xs font-mono break-all"
                style="color: var(--ds-error)"
              >
                {{ item.lastError }}
              </div>
            </div>

            <div class="flex items-center gap-2 shrink-0">
              <button
                type="button"
                class="gda-btn gda-btn-ghost gda-btn-sm"
                @click="
                  expandedToolsId =
                    expandedToolsId === item.server.id ? null : item.server.id
                "
              >
                <Wrench class="w-3.5 h-3.5 shrink-0" />
                <span class="tabular-nums">{{ item.tools.length }} 工具</span>
              </button>
              <button
                type="button"
                class="gda-btn gda-btn-ghost gda-btn-sm"
                :disabled="reconnectingId === item.server.id"
                @click="handleReconnect(item.server.id)"
              >
                <RefreshCw
                  class="w-3.5 h-3.5 shrink-0"
                  :class="{ 'animate-spin': reconnectingId === item.server.id }"
                />
                <span>重连</span>
              </button>
              <ToggleSwitch
                :model-value="item.server.enabled"
                :aria-label="`启用 ${item.server.name}`"
                @update:model-value="
                  capStore.updateMcpServer(item.server.id, { enabled: $event })
                "
              />
              <button
                type="button"
                class="gda-btn gda-btn-subtle gda-btn-icon"
                style="color: var(--ds-error)"
                title="删除服务"
                @click="capStore.deleteMcpServer(item.server.id)"
              >
                <Trash2 class="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          <div
            class="gda-collapse"
            :class="{
              'is-open':
                expandedToolsId === item.server.id && item.tools.length > 0,
            }"
          >
            <div class="gda-collapse-inner">
              <div
                class="px-4 pb-3 pt-2 border-t space-y-1.5 max-h-48 overflow-y-auto"
                style="
                  border-color: var(--ds-border-default);
                  background: var(--ds-bg-primary);
                "
              >
                <div
                  v-for="t in item.tools"
                  :key="t.namespacedName"
                  class="flex items-baseline justify-between gap-4 text-xs"
                >
                  <span
                    class="font-mono shrink-0"
                    style="color: var(--ds-purple)"
                  >
                    {{ t.name }}
                  </span>
                  <span
                    class="truncate text-right"
                    style="color: var(--ds-text-muted)"
                  >
                    {{ t.description || "无描述" }}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
