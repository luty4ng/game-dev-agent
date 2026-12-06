<script setup lang="ts">
import { computed, ref } from "vue";
import {
  CheckCircle2,
  Cpu,
  KeyRound,
  Loader2,
  Plus,
  RefreshCw,
  Trash2,
  XCircle,
} from "lucide-vue-next";
import {
  useProvidersStore,
  type ConnectionTestResult,
} from "@/stores/providers";
import { useAppStore } from "@/stores/app";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";
import AddAiServiceView from "./AddAiServiceView.vue";
import type { ApiMode, ProviderKind } from "@/types/api";

const providersStore = useProvidersStore();
const appStore = useAppStore();

const showAddCatalog = ref(false);
const selectedProviderId = ref<string>(providersStore.providers[0]?.id ?? "");
const apiKeyInput = ref("");
const testing = ref(false);
const syncing = ref(false);
const testResult = ref<ConnectionTestResult | null>(null);

const newModelSlug = ref("");
const newModelName = ref("");
const newModelMode = ref<ApiMode>("chat_completions");

const selectedProvider = computed(() => {
  const found = providersStore.providers.find(
    (p) => p.id === selectedProviderId.value
  );
  return found ?? providersStore.providers[0] ?? null;
});

const providerModels = computed(() =>
  selectedProvider.value
    ? providersStore.models.filter(
        (m) => m.providerId === selectedProvider.value?.id
      )
    : []
);

function kindLabel(kind: ProviderKind): string {
  switch (kind) {
    case "openai_responses":
      return "新一代响应协议";
    case "openai_compatible":
      return "对话补全兼容协议";
    case "anthropic_reserved":
      return "Anthropic 协议";
    case "gemini_reserved":
      return "Gemini 协议";
    default:
      return "兼容协议";
  }
}

function apiModeLabel(mode: ApiMode): string {
  return mode === "responses" ? "响应协议" : "对话补全协议";
}

function selectProvider(id: string) {
  selectedProviderId.value = id;
  apiKeyInput.value = "";
  testResult.value = null;
}

function handleServiceConnected(providerId: string) {
  showAddCatalog.value = false;
  selectProvider(providerId);
}

async function saveProviderFields(patch: {
  name?: string;
  baseUrl?: string;
  kind?: ProviderKind;
  enabled?: boolean;
}) {
  if (!selectedProvider.value) return;
  try {
    await providersStore.updateProvider(selectedProvider.value.id, patch);
    appStore.showToast("服务配置已更新", "success");
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "保存失败",
      "error"
    );
  }
}

async function saveApiKey() {
  if (!selectedProvider.value || !apiKeyInput.value.trim()) return;
  try {
    await providersStore.updateProvider(selectedProvider.value.id, {
      apiKey: apiKeyInput.value.trim(),
    });
    apiKeyInput.value = "";
    appStore.showToast("密钥已加密存入 Windows 凭据管理器", "success");
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "写入密钥失败",
      "error"
    );
  }
}

async function clearApiKey() {
  if (!selectedProvider.value) return;
  await providersStore.updateProvider(selectedProvider.value.id, {
    clearApiKey: true,
  });
  appStore.showToast("已清除该服务的密钥", "info");
}

async function runTest() {
  if (!selectedProvider.value) return;
  testing.value = true;
  testResult.value = null;
  try {
    testResult.value = await providersStore.testProvider(
      selectedProvider.value.id
    );
  } catch (err) {
    testResult.value = {
      ok: false,
      latencyMs: 0,
      modelCount: 0,
      message: err instanceof Error ? err.message : String(err),
    };
  } finally {
    testing.value = false;
  }
}

async function runSyncModels() {
  if (!selectedProvider.value) return;
  syncing.value = true;
  try {
    const list = await providersStore.syncProviderModels(
      selectedProvider.value.id
    );
    appStore.showToast(`已同步 ${list.length} 个模型`, "success");
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "同步模型列表失败",
      "error"
    );
  } finally {
    syncing.value = false;
  }
}

async function removeProvider(id: string) {
  await providersStore.deleteProvider(id);
  selectedProviderId.value = providersStore.providers[0]?.id ?? "";
  appStore.showToast("已删除该 AI 服务", "info");
}

async function addManualModel() {
  if (!selectedProvider.value || !newModelSlug.value.trim()) return;
  try {
    await providersStore.createModel({
      providerId: selectedProvider.value.id,
      modelSlug: newModelSlug.value.trim(),
      displayName: newModelName.value.trim() || newModelSlug.value.trim(),
      apiMode: newModelMode.value,
    });
    newModelSlug.value = "";
    newModelName.value = "";
    appStore.showToast("模型已添加", "success");
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "添加模型失败",
      "error"
    );
  }
}
</script>

<template>
  <Transition name="gda-tab" mode="out-in">
    <AddAiServiceView
      v-if="showAddCatalog"
      key="add-catalog"
      @cancel="showAddCatalog = false"
      @connected="handleServiceConnected"
    />

    <div v-else key="provider-list" class="gda-settings-page">
      <div class="gda-settings-header">
        <div>
          <h2 class="gda-settings-title">模型与 AI 服务</h2>
          <p class="gda-settings-desc">
            不会预置任何默认服务商或模型。你可以搬入已有订阅账号，或选择预设服务地址填入 API 密钥；所有凭据均通过 Windows 凭据管理器加密存储。
          </p>
        </div>
        <button
          type="button"
          class="gda-btn gda-btn-primary"
          @click="showAddCatalog = true"
        >
          <Plus class="w-3.5 h-3.5 shrink-0" />
          <span>添加 AI 服务</span>
        </button>
      </div>

      <!-- Clean empty state when no providers configured -->
      <div
        v-if="providersStore.providers.length === 0"
        class="gda-settings-panel py-12 px-6 flex flex-col items-center justify-center text-center gap-3"
      >
        <div
          class="w-11 h-11 rounded-2xl border flex items-center justify-center"
          style="
            background: var(--ds-bg-primary);
            border-color: var(--ds-border-strong);
            color: var(--ds-text-secondary);
          "
        >
          <Cpu class="w-5 h-5" />
        </div>
        <div class="space-y-1 max-w-md">
          <div class="text-sm font-semibold">尚未添加任何 AI 服务</div>
          <p class="text-xs leading-relaxed m-0" style="color: var(--ds-text-muted)">
            点击下方按钮即可通过订阅登录（OpenRouter、GitHub Copilot、Claude / ChatGPT 等）或预设 API 密钥（DeepSeek、通义千问、智谱、OpenAI、自定义端点等）快速接入。
          </p>
        </div>
        <button
          type="button"
          class="gda-btn gda-btn-primary mt-1"
          @click="showAddCatalog = true"
        >
          <Plus class="w-4 h-4 shrink-0" />
          <span>添加第一个 AI 服务</span>
        </button>
      </div>

      <!-- Provider list & management -->
      <template v-else>
        <section class="gda-settings-section">
          <div class="gda-settings-section-title">
            已连接服务（{{ providersStore.providers.length }}）
          </div>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="p in providersStore.providers"
              :key="p.id"
              type="button"
              class="provider-chip"
              :class="{ 'is-active': selectedProvider?.id === p.id }"
              @click="selectProvider(p.id)"
            >
              <span
                class="w-2 h-2 rounded-full shrink-0"
                :style="{
                  background: !p.enabled
                    ? 'var(--ds-text-muted)'
                    : p.hasApiKey || p.baseUrl.includes('127.0.0.1') || p.baseUrl.includes('localhost')
                      ? 'var(--ds-success)'
                      : 'var(--ds-warning)',
                }"
              />
              <span>{{ p.name }}</span>
            </button>
          </div>
        </section>

        <!-- Selected provider details -->
        <template v-if="selectedProvider">
          <section class="gda-settings-section">
            <div class="gda-settings-section-title">服务地址与凭据</div>
            <div class="gda-settings-panel space-y-4">
              <div class="flex items-center justify-between gap-4">
                <div class="flex items-center gap-2.5 min-w-0">
                  <span class="text-sm font-semibold truncate">
                    {{ selectedProvider.name }}
                  </span>
                  <span class="gda-badge">
                    {{ kindLabel(selectedProvider.kind) }}
                  </span>
                </div>
                <div class="flex items-center gap-3 shrink-0">
                  <div class="flex items-center gap-2">
                    <span class="text-xs" style="color: var(--ds-text-secondary)">
                      启用
                    </span>
                    <ToggleSwitch
                      :model-value="selectedProvider.enabled"
                      aria-label="启用该服务"
                      @update:model-value="saveProviderFields({ enabled: $event })"
                    />
                  </div>
                  <button
                    type="button"
                    class="gda-btn gda-btn-danger gda-btn-sm"
                    @click="removeProvider(selectedProvider.id)"
                  >
                    <Trash2 class="w-3.5 h-3.5 shrink-0" />
                    <span>删除</span>
                  </button>
                </div>
              </div>

              <div class="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                <div>
                  <label class="gda-label">服务接口地址</label>
                  <input
                    :value="selectedProvider.baseUrl"
                    class="gda-input font-mono"
                    @change="
                      saveProviderFields({
                        baseUrl: ($event.target as HTMLInputElement).value,
                      })
                    "
                  />
                </div>
                <div>
                  <label class="gda-label">接口协议</label>
                  <select
                    :value="selectedProvider.kind"
                    class="gda-select"
                    @change="
                      saveProviderFields({
                        kind: ($event.target as HTMLSelectElement)
                          .value as ProviderKind,
                      })
                    "
                  >
                    <option value="openai_compatible">对话补全兼容协议</option>
                    <option value="openai_responses">新一代响应协议</option>
                  </select>
                </div>
              </div>

              <div>
                <div class="flex items-center justify-between gap-2 mb-1.5">
                  <label class="gda-label !mb-0 flex items-center gap-1.5">
                    <KeyRound class="w-3.5 h-3.5 shrink-0" />
                    <span>API 密钥 / 订阅令牌（系统凭据管理器加密）</span>
                  </label>
                  <span
                    v-if="selectedProvider.hasApiKey"
                    class="text-xs font-mono"
                    style="color: var(--ds-success)"
                  >
                    已加密存储 · {{ selectedProvider.apiKeyMasked }}
                  </span>
                  <span
                    v-else
                    class="text-xs"
                    style="color: var(--ds-text-muted)"
                  >
                    尚未录入密钥
                  </span>
                </div>
                <div class="flex items-center gap-2">
                  <input
                    v-model="apiKeyInput"
                    type="password"
                    class="gda-input font-mono flex-1"
                    placeholder="粘贴新的密钥或令牌后点击安全保存"
                  />
                  <button
                    type="button"
                    class="gda-btn gda-btn-primary"
                    :disabled="!apiKeyInput.trim()"
                    @click="saveApiKey"
                  >
                    安全保存
                  </button>
                  <button
                    v-if="selectedProvider.hasApiKey"
                    type="button"
                    class="gda-btn gda-btn-ghost"
                    @click="clearApiKey"
                  >
                    清除
                  </button>
                </div>
              </div>

              <div
                class="pt-3 border-t flex flex-wrap items-center gap-2"
                style="border-color: var(--ds-border-default)"
              >
                <button
                  type="button"
                  class="gda-btn gda-btn-secondary"
                  :disabled="testing"
                  @click="runTest"
                >
                  <Loader2
                    v-if="testing"
                    class="w-3.5 h-3.5 animate-spin shrink-0"
                  />
                  <span>测试连通性</span>
                </button>
                <button
                  type="button"
                  class="gda-btn gda-btn-ghost"
                  :disabled="syncing"
                  @click="runSyncModels"
                >
                  <RefreshCw
                    class="w-3.5 h-3.5 shrink-0"
                    :class="{ 'animate-spin': syncing }"
                  />
                  <span>同步可用模型</span>
                </button>
              </div>

              <div
                v-if="testResult"
                class="flex items-center gap-2 text-xs px-3 py-2.5 rounded-lg border"
                :style="{
                  borderColor: testResult.ok
                    ? 'color-mix(in oklab, var(--ds-success) 45%, transparent)'
                    : 'color-mix(in oklab, var(--ds-error) 45%, transparent)',
                  color: testResult.ok ? 'var(--ds-success)' : 'var(--ds-error)',
                  background: 'var(--ds-bg-primary)',
                }"
              >
                <CheckCircle2 v-if="testResult.ok" class="w-4 h-4 shrink-0" />
                <XCircle v-else class="w-4 h-4 shrink-0" />
                <span class="min-w-0 break-all">
                  {{ testResult.message }}
                  <template v-if="testResult.ok">
                    · {{ testResult.latencyMs }} 毫秒
                  </template>
                </span>
              </div>
            </div>
          </section>

          <!-- Models directory -->
          <section class="gda-settings-section">
            <div class="gda-settings-section-title">
              可用模型目录（{{ providerModels.length }}）
            </div>
            <div class="gda-settings-group">
              <div
                class="p-3.5 border-b grid grid-cols-1 sm:grid-cols-[1fr_150px_140px_auto] gap-2 items-center"
                style="border-color: var(--ds-border-default)"
              >
                <input
                  v-model="newModelSlug"
                  class="gda-input font-mono"
                  placeholder="模型标识（如 deepseek-chat / gpt-4.1）"
                />
                <input
                  v-model="newModelName"
                  class="gda-input"
                  placeholder="显示名称（可选）"
                />
                <select v-model="newModelMode" class="gda-select">
                  <option value="chat_completions">对话补全协议</option>
                  <option value="responses">响应协议</option>
                </select>
                <button
                  type="button"
                  class="gda-btn gda-btn-primary"
                  :disabled="!newModelSlug.trim()"
                  @click="addManualModel"
                >
                  <Plus class="w-3.5 h-3.5 shrink-0" />
                  <span>添加模型</span>
                </button>
              </div>

              <div
                v-if="providerModels.length === 0"
                class="px-4 py-6 text-center text-xs"
                style="color: var(--ds-text-muted)"
              >
                暂无模型，可点击上方「同步可用模型」或手动输入模型标识添加。
              </div>

              <div
                v-for="m in providerModels"
                :key="m.id"
                class="gda-settings-row"
              >
                <div class="gda-settings-row-info">
                  <div class="flex items-center gap-2 flex-wrap">
                    <span class="text-sm font-medium">{{ m.displayName }}</span>
                    <span class="gda-badge gda-badge-mono tabular-nums">
                      {{ Math.round(m.contextWindow / 1000) }}k 上下文
                    </span>
                    <span v-if="m.supportsReasoning" class="gda-badge">
                      深度推理
                    </span>
                    <span v-if="m.supportsVision" class="gda-badge">
                      图像理解
                    </span>
                  </div>
                  <div class="gda-settings-row-sub font-mono truncate">
                    {{ m.modelSlug }} · {{ apiModeLabel(m.apiMode) }}
                  </div>
                </div>

                <div class="flex items-center gap-2.5 shrink-0">
                  <ToggleSwitch
                    :model-value="m.enabled"
                    :aria-label="`启用 ${m.displayName}`"
                    @update:model-value="
                      providersStore.updateModel(m.id, { enabled: $event })
                    "
                  />
                  <button
                    type="button"
                    class="gda-btn gda-btn-subtle gda-btn-icon"
                    title="删除模型"
                    @click="providersStore.deleteModel(m.id)"
                  >
                    <Trash2 class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            </div>
          </section>
        </template>
      </template>
    </div>
  </Transition>
</template>

<style scoped>
.provider-chip {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 32px;
  padding: 0 12px;
  border-radius: var(--radius-xs);
  border: 1px solid var(--ds-border-default);
  background: var(--ds-bg-secondary);
  color: var(--ds-text-secondary);
  font-size: var(--text-xs);
  font-weight: 500;
  white-space: nowrap;
  transition:
    background-color 140ms var(--ease-out-expo),
    border-color 140ms var(--ease-out-expo),
    color 140ms var(--ease-out-expo);
}

.provider-chip:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.provider-chip.is-active {
  background: var(--ds-bg-active);
  border-color: var(--ds-border-strong);
  color: var(--ds-text-primary);
  font-weight: 600;
}
</style>
