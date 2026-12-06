<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue";
import {
  ArrowLeft,
  Check,
  CheckCircle2,
  Copy,
  ExternalLink,
  KeyRound,
  Loader2,
  ScanSearch,
  Search,
  ShieldCheck,
  Sparkles,
} from "lucide-vue-next";
import {
  API_KEY_SERVICES,
  SUBSCRIPTION_SERVICES,
  type ApiKeyServicePreset,
  type SubscriptionServicePreset,
} from "@/data/aiServiceCatalog";
import {
  useProvidersStore,
  type DetectSubscriptionResult,
  type GitHubDeviceStartResult,
} from "@/stores/providers";
import { useAppStore } from "@/stores/app";
import { openExternalUrlNative } from "@/api/bootstrap";
import type { ProviderKind } from "@/types/api";

const emit = defineEmits<{
  cancel: [];
  connected: [providerId: string];
}>();

const providersStore = useProvidersStore();
const appStore = useAppStore();

const filterQuery = ref("");
const activeApiPreset = ref<ApiKeyServicePreset | null>(null);
const activeSubPreset = ref<SubscriptionServicePreset | null>(null);

// API Key connect form state
const formName = ref("");
const formBaseUrl = ref("");
const formKind = ref<ProviderKind>("openai_compatible");
const formApiKey = ref("");
const autoSync = ref(true);
const submitting = ref(false);

// Subscription flow state
const oauthFlowId = ref<string | null>(null);
const oauthStatusText = ref("");
const oauthError = ref("");
const oauthBusy = ref(false);
const githubDevice = ref<GitHubDeviceStartResult | null>(null);
const copiedCode = ref(false);

// Local subscription detection state
const detectingLocal = ref(false);
const detectedInfo = ref<DetectSubscriptionResult | null>(null);
const subManualToken = ref("");
const subBaseUrl = ref("");
const subName = ref("");
const subKind = ref<ProviderKind>("openai_compatible");

let pollTimer: number | null = null;

function clearPoll() {
  if (pollTimer !== null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
}

onBeforeUnmount(clearPoll);

function matchesQuery(
  item: { name: string; subtitle: string; keywords: string[] },
  q: string
): boolean {
  if (!q) return true;
  return (
    item.name.toLowerCase().includes(q) ||
    item.subtitle.toLowerCase().includes(q) ||
    item.keywords.some((k) => k.toLowerCase().includes(q))
  );
}

const filteredSubscriptions = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  return SUBSCRIPTION_SERVICES.filter((s) => matchesQuery(s, q));
});

const filteredApiServices = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  return API_KEY_SERVICES.filter((s) => matchesQuery(s, q));
});

function countExistingByBaseUrl(baseUrl: string): number {
  if (!baseUrl) return 0;
  const normalized = baseUrl.trim().replace(/\/+$/, "").toLowerCase();
  return providersStore.providers.filter(
    (p) => p.baseUrl.trim().replace(/\/+$/, "").toLowerCase() === normalized
  ).length;
}

function openApiPreset(preset: ApiKeyServicePreset) {
  clearPoll();
  activeSubPreset.value = null;
  activeApiPreset.value = preset;
  formName.value = preset.isCustom ? "" : preset.name;
  formBaseUrl.value = preset.baseUrl;
  formKind.value = preset.kind;
  formApiKey.value = "";
  autoSync.value = true;
}

function openSubPreset(preset: SubscriptionServicePreset) {
  clearPoll();
  activeApiPreset.value = null;
  activeSubPreset.value = preset;
  oauthFlowId.value = null;
  oauthStatusText.value = "";
  oauthError.value = "";
  oauthBusy.value = false;
  githubDevice.value = null;
  detectedInfo.value = null;
  subManualToken.value = "";
  subBaseUrl.value = preset.defaultBaseUrl;
  subName.value = preset.name;
  subKind.value = preset.defaultKind;
}

function backToCatalog() {
  clearPoll();
  activeApiPreset.value = null;
  activeSubPreset.value = null;
  oauthError.value = "";
  oauthStatusText.value = "";
  githubDevice.value = null;
}

async function finishConnected(providerId: string, providerName: string) {
  clearPoll();
  if (autoSync.value) {
    try {
      const models = await providersStore.syncProviderModels(providerId);
      if (models.length > 0) {
        appStore.showToast(
          `已连接「${providerName}」，并同步 ${models.length} 个模型`,
          "success"
        );
      } else {
        appStore.showToast(`已连接「${providerName}」`, "success");
      }
    } catch {
      appStore.showToast(
        `已保存「${providerName}」，可在服务详情页手动同步或添加模型`,
        "info"
      );
    }
  } else {
    appStore.showToast(`已添加「${providerName}」`, "success");
  }
  emit("connected", providerId);
}

async function submitApiPreset() {
  if (!activeApiPreset.value) return;
  const name = formName.value.trim();
  const baseUrl = formBaseUrl.value.trim();
  const apiKey = formApiKey.value.trim();
  if (!name || !baseUrl) {
    appStore.showToast("请填写服务名称与接口地址", "error");
    return;
  }
  if (!activeApiPreset.value.apiKeyOptional && !apiKey) {
    appStore.showToast("请输入 API 密钥", "error");
    return;
  }

  submitting.value = true;
  try {
    const created = await providersStore.createProvider({
      name,
      kind: formKind.value,
      baseUrl,
      apiKey: apiKey || undefined,
      extraHeaders: activeApiPreset.value.extraHeaders,
    });
    await finishConnected(created.id, created.name);
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "连接服务失败",
      "error"
    );
  } finally {
    submitting.value = false;
  }
}

async function startOpenRouterFlow() {
  clearPoll();
  oauthBusy.value = true;
  oauthError.value = "";
  oauthStatusText.value = "正在初始化本地安全回调并打开浏览器...";
  try {
    const started = await providersStore.startOpenRouterOAuth();
    oauthFlowId.value = started.flowId;
    oauthStatusText.value = "已打开浏览器，请在 OpenRouter 页面确认授权...";
    await openExternalUrlNative(started.authUrl);

    pollTimer = window.setInterval(async () => {
      if (!oauthFlowId.value) return;
      try {
        const res = await providersStore.getOAuthFlowStatus(oauthFlowId.value);
        if (res.status === "completed" && res.provider) {
          oauthBusy.value = false;
          await finishConnected(res.provider.id, res.provider.name);
        } else if (res.status === "error" || res.status === "expired") {
          clearPoll();
          oauthBusy.value = false;
          oauthError.value = res.message ?? "授权未完成，请重试";
        }
      } catch (err) {
        clearPoll();
        oauthBusy.value = false;
        oauthError.value = err instanceof Error ? err.message : "检查授权状态失败";
      }
    }, 1500);
  } catch (err) {
    oauthBusy.value = false;
    oauthError.value = err instanceof Error ? err.message : "无法发起授权";
  }
}

async function startGitHubFlow() {
  clearPoll();
  oauthBusy.value = true;
  oauthError.value = "";
  oauthStatusText.value = "正在向 GitHub 请求设备验证码...";
  try {
    const started = await providersStore.startGitHubDeviceFlow();
    githubDevice.value = started;
    oauthFlowId.value = started.flowId;
    oauthStatusText.value = "请复制下方验证码，并在打开的 GitHub 页面粘贴确认。";
    const intervalMs = Math.max(started.interval, 5) * 1000;

    pollTimer = window.setInterval(async () => {
      if (!oauthFlowId.value) return;
      try {
        const res = await providersStore.pollGitHubDeviceFlow(oauthFlowId.value);
        if (res.status === "completed" && res.provider) {
          oauthBusy.value = false;
          await finishConnected(res.provider.id, res.provider.name);
        } else if (res.status === "error" || res.status === "expired") {
          clearPoll();
          oauthBusy.value = false;
          oauthError.value = res.message ?? "GitHub 授权已失效";
        } else if (res.message) {
          oauthStatusText.value = res.message;
        }
      } catch (err) {
        clearPoll();
        oauthBusy.value = false;
        oauthError.value = err instanceof Error ? err.message : "轮询授权状态失败";
      }
    }, intervalMs);
  } catch (err) {
    oauthBusy.value = false;
    oauthError.value = err instanceof Error ? err.message : "无法连接 GitHub";
  }
}

async function copyDeviceCode() {
  if (!githubDevice.value) return;
  try {
    await navigator.clipboard.writeText(githubDevice.value.userCode);
    copiedCode.value = true;
    window.setTimeout(() => (copiedCode.value = false), 1800);
  } catch {
    appStore.showToast("复制失败，请手动选中验证码", "info");
  }
}

async function openGitHubVerifyPage() {
  if (!githubDevice.value) return;
  await openExternalUrlNative(githubDevice.value.verificationUri);
}

async function runDetectLocal() {
  if (!activeSubPreset.value) return;
  detectingLocal.value = true;
  try {
    const res = await providersStore.detectLocalSubscription(
      activeSubPreset.value.id
    );
    detectedInfo.value = res;
    if (res.suggestedBaseUrl && !subBaseUrl.value.trim()) {
      subBaseUrl.value = res.suggestedBaseUrl;
    }
    if (!res.detected) {
      appStore.showToast("未在本机检测到已登录的客户端凭证，可下方手动粘贴令牌", "info");
    }
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "检测本机凭证失败",
      "error"
    );
  } finally {
    detectingLocal.value = false;
  }
}

async function importSubscriptionCredential(useDetected: boolean) {
  if (!activeSubPreset.value) return;
  if (!useDetected && !subManualToken.value.trim()) {
    appStore.showToast("请粘贴订阅访问令牌或密钥", "error");
    return;
  }
  submitting.value = true;
  try {
    const created = await providersStore.importSubscription({
      serviceId: activeSubPreset.value.id,
      name: subName.value.trim() || activeSubPreset.value.name,
      baseUrl: subBaseUrl.value.trim() || activeSubPreset.value.defaultBaseUrl,
      kind: subKind.value,
      useDetected,
      manualToken: useDetected ? undefined : subManualToken.value.trim(),
      extraHeaders: activeSubPreset.value.extraHeaders,
    });
    await finishConnected(created.id, created.name);
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "导入订阅失败",
      "error"
    );
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <Transition name="gda-tab" mode="out-in">
    <!-- 1. Service Picker Catalog -->
    <div v-if="!activeApiPreset && !activeSubPreset" key="catalog" class="gda-settings-page">
      <div class="gda-settings-header items-center">
        <div>
          <h2 class="gda-settings-title">添加 AI 服务</h2>
          <p class="gda-settings-desc">
            支持搬入已有订阅账号，或选择预设地址后直接填入 API 密钥连接；所有凭据均加密存入本机 Windows 凭据管理器。
          </p>
        </div>
        <button
          type="button"
          class="gda-btn gda-btn-ghost shrink-0"
          @click="emit('cancel')"
        >
          取消
        </button>
      </div>

      <!-- Search filter -->
      <div class="relative">
        <Search
          class="w-4 h-4 absolute left-3.5 top-1/2 -translate-y-1/2 pointer-events-none"
          style="color: var(--ds-text-muted)"
        />
        <input
          v-model="filterQuery"
          type="text"
          class="gda-input !h-10 !pl-10"
          placeholder="筛选服务（如 OpenAI、DeepSeek、通义千问、智谱、Copilot...）"
        />
      </div>

      <!-- Section 1: Subscription login -->
      <section v-if="filteredSubscriptions.length > 0" class="gda-settings-section">
        <div class="gda-settings-section-title">用订阅登录</div>
        <div class="service-grid">
          <button
            v-for="sub in filteredSubscriptions"
            :key="sub.id"
            type="button"
            class="service-card"
            @click="openSubPreset(sub)"
          >
            <span class="service-badge">{{ sub.badge }}</span>
            <span class="service-meta">
              <span class="service-name">{{ sub.name }}</span>
              <span class="service-sub">
                {{ sub.subtitle }}
                <template v-if="countExistingByBaseUrl(sub.defaultBaseUrl) > 0">
                  · 已有 {{ countExistingByBaseUrl(sub.defaultBaseUrl) }} 个
                </template>
              </span>
            </span>
          </button>
        </div>
      </section>

      <!-- Section 2: API Key connection -->
      <section v-if="filteredApiServices.length > 0" class="gda-settings-section">
        <div class="gda-settings-section-title">用 API 密钥连接</div>
        <div class="service-grid">
          <button
            v-for="svc in filteredApiServices"
            :key="svc.id"
            type="button"
            class="service-card"
            @click="openApiPreset(svc)"
          >
            <span class="service-badge">{{ svc.badge }}</span>
            <span class="service-meta">
              <span class="service-name">{{ svc.name }}</span>
              <span class="service-sub">{{ svc.subtitle }}</span>
            </span>
          </button>
        </div>
      </section>

      <div
        v-if="filteredSubscriptions.length === 0 && filteredApiServices.length === 0"
        class="gda-settings-panel py-10 text-center text-xs"
        style="color: var(--ds-text-muted)"
      >
        未找到匹配「{{ filterQuery }}」的服务，可使用「自定义端点」接入任意兼容接口。
      </div>
    </div>

    <!-- 2. API Key Preset Quick Connect -->
    <div v-else-if="activeApiPreset" key="api-connect" class="gda-settings-page">
      <div class="flex items-center justify-between gap-3">
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-sm"
          @click="backToCatalog"
        >
          <ArrowLeft class="w-3.5 h-3.5 shrink-0" />
          <span>返回服务列表</span>
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-sm"
          @click="emit('cancel')"
        >
          取消
        </button>
      </div>

      <div class="gda-settings-panel space-y-5">
        <div class="flex items-center gap-3">
          <span class="service-badge !w-9 !h-9 !text-sm">
            {{ activeApiPreset.badge }}
          </span>
          <div class="min-w-0">
            <div class="text-base font-semibold truncate">
              连接 {{ activeApiPreset.name }}
            </div>
            <div class="text-xs truncate" style="color: var(--ds-text-muted)">
              {{
                activeApiPreset.isCustom
                  ? "填写兼容接口地址与密钥即可接入"
                  : "已自动预设官方接口地址，填入 API 密钥即可使用"
              }}
            </div>
          </div>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div>
            <label class="gda-label">显示名称</label>
            <input
              v-model="formName"
              class="gda-input"
              placeholder="例如：DeepSeek / 团队自建网关"
            />
          </div>
          <div>
            <label class="gda-label">接口协议</label>
            <select v-model="formKind" class="gda-select">
              <option value="openai_compatible">对话补全兼容协议</option>
              <option value="openai_responses">新一代响应协议</option>
            </select>
          </div>
        </div>

        <div>
          <label class="gda-label">服务接口地址</label>
          <input
            v-model="formBaseUrl"
            class="gda-input font-mono"
            placeholder="https://api.example.com/v1"
          />
        </div>

        <div>
          <label class="gda-label flex items-center gap-1.5">
            <KeyRound class="w-3.5 h-3.5 shrink-0" />
            <span>
              API 密钥{{
                activeApiPreset.apiKeyOptional ? "（本地模型可留空）" : ""
              }}
            </span>
          </label>
          <input
            v-model="formApiKey"
            type="password"
            autofocus
            class="gda-input font-mono"
            :placeholder="
              activeApiPreset.apiKeyOptional
                ? '本地 Ollama 默认无需密钥'
                : '请输入 API 密钥（仅加密保存在本机凭据管理器）'
            "
            @keydown.enter="submitApiPreset"
          />
        </div>

        <label class="flex items-center gap-2 text-xs cursor-pointer select-none">
          <input
            v-model="autoSync"
            type="checkbox"
            class="rounded"
            style="accent-color: var(--ds-purple)"
          />
          <span style="color: var(--ds-text-secondary)">
            保存后自动拉取可用模型列表
          </span>
        </label>

        <div
          class="pt-3 border-t flex items-center justify-between gap-3"
          style="border-color: var(--ds-border-default)"
        >
          <span
            class="text-[11px] flex items-center gap-1.5"
            style="color: var(--ds-text-muted)"
          >
            <ShieldCheck class="w-3.5 h-3.5 shrink-0" style="color: var(--ds-success)" />
            密钥不会明文写入数据库或日志
          </span>
          <div class="flex items-center gap-2 shrink-0">
            <button
              type="button"
              class="gda-btn gda-btn-ghost"
              @click="backToCatalog"
            >
              上一步
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              :disabled="
                submitting ||
                !formName.trim() ||
                !formBaseUrl.trim() ||
                (!activeApiPreset.apiKeyOptional && !formApiKey.trim())
              "
              @click="submitApiPreset"
            >
              <Loader2 v-if="submitting" class="w-3.5 h-3.5 animate-spin shrink-0" />
              <span>{{ submitting ? "正在连接..." : "连接并保存" }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- 3. Subscription Login & Import Flow -->
    <div v-else-if="activeSubPreset" key="sub-connect" class="gda-settings-page">
      <div class="flex items-center justify-between gap-3">
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-sm"
          @click="backToCatalog"
        >
          <ArrowLeft class="w-3.5 h-3.5 shrink-0" />
          <span>返回服务列表</span>
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-sm"
          @click="openExternalUrlNative(activeSubPreset.consoleUrl)"
        >
          <ExternalLink class="w-3.5 h-3.5 shrink-0" />
          <span>{{ activeSubPreset.consoleLabel }}</span>
        </button>
      </div>

      <div class="gda-settings-panel space-y-5">
        <div class="flex items-center gap-3">
          <span class="service-badge !w-9 !h-9 !text-sm">
            {{ activeSubPreset.badge }}
          </span>
          <div class="min-w-0">
            <div class="text-base font-semibold truncate">
              {{ activeSubPreset.name }}
            </div>
            <div class="text-xs" style="color: var(--ds-text-muted)">
              将已有订阅搬入本工作台，授权凭据仅加密保存在本机 Windows 凭据管理器
            </div>
          </div>
        </div>

        <!-- Mode A: OpenRouter PKCE OAuth -->
        <div
          v-if="activeSubPreset.flowMode === 'openrouter_oauth'"
          class="p-4 rounded-xl border space-y-3"
          style="
            background: var(--ds-bg-primary);
            border-color: var(--ds-border-default);
          "
        >
          <div class="flex items-center justify-between gap-3">
            <div>
              <div class="text-sm font-medium">官方浏览器一键授权</div>
              <div class="text-xs mt-0.5" style="color: var(--ds-text-muted)">
                使用标准 PKCE 安全协议通过本地回环回调自动换取密钥，无需手动复制粘贴。
              </div>
            </div>
            <button
              type="button"
              class="gda-btn gda-btn-primary shrink-0"
              :disabled="oauthBusy"
              @click="startOpenRouterFlow"
            >
              <Loader2 v-if="oauthBusy" class="w-3.5 h-3.5 animate-spin shrink-0" />
              <ExternalLink v-else class="w-3.5 h-3.5 shrink-0" />
              <span>{{ oauthBusy ? "等待授权中..." : "打开浏览器授权" }}</span>
            </button>
          </div>
          <div
            v-if="oauthStatusText && !oauthError"
            class="text-xs flex items-center gap-2"
            style="color: var(--ds-text-secondary)"
          >
            <Loader2 v-if="oauthBusy" class="w-3.5 h-3.5 animate-spin shrink-0" />
            <span>{{ oauthStatusText }}</span>
          </div>
          <div
            v-if="oauthError"
            class="text-xs"
            style="color: var(--ds-error)"
          >
            {{ oauthError }}
          </div>
        </div>

        <!-- Mode B: GitHub Copilot Device Flow -->
        <div
          v-else-if="activeSubPreset.flowMode === 'github_device'"
          class="p-4 rounded-xl border space-y-3.5"
          style="
            background: var(--ds-bg-primary);
            border-color: var(--ds-border-default);
          "
        >
          <div class="flex items-center justify-between gap-3">
            <div>
              <div class="text-sm font-medium">GitHub 设备码授权登录</div>
              <div class="text-xs mt-0.5" style="color: var(--ds-text-muted)">
                获取一次性 8 位设备码并在 GitHub 官方页面确认，即可接入你的 Copilot 订阅。
              </div>
            </div>
            <button
              type="button"
              class="gda-btn gda-btn-primary shrink-0"
              :disabled="oauthBusy && !githubDevice"
              @click="startGitHubFlow"
            >
              <Loader2
                v-if="oauthBusy && !githubDevice"
                class="w-3.5 h-3.5 animate-spin shrink-0"
              />
              <Sparkles v-else class="w-3.5 h-3.5 shrink-0" />
              <span>{{ githubDevice ? "重新获取验证码" : "获取设备验证码" }}</span>
            </button>
          </div>

          <div
            v-if="githubDevice"
            class="p-3.5 rounded-lg border flex flex-wrap items-center justify-between gap-3"
            style="
              background: var(--ds-bg-secondary);
              border-color: var(--ds-border-strong);
            "
          >
            <div>
              <div class="text-[11px]" style="color: var(--ds-text-muted)">
                一次性授权验证码
              </div>
              <div
                class="text-lg font-mono font-bold tracking-widest mt-0.5 selectable"
                style="color: var(--ds-text-primary)"
              >
                {{ githubDevice.userCode }}
              </div>
            </div>
            <div class="flex items-center gap-2 shrink-0">
              <button
                type="button"
                class="gda-btn gda-btn-secondary gda-btn-sm"
                @click="copyDeviceCode"
              >
                <Check v-if="copiedCode" class="w-3.5 h-3.5 shrink-0" />
                <Copy v-else class="w-3.5 h-3.5 shrink-0" />
                <span>{{ copiedCode ? "已复制" : "复制验证码" }}</span>
              </button>
              <button
                type="button"
                class="gda-btn gda-btn-primary gda-btn-sm"
                @click="openGitHubVerifyPage"
              >
                <ExternalLink class="w-3.5 h-3.5 shrink-0" />
                <span>打开 GitHub 授权页</span>
              </button>
            </div>
          </div>

          <div
            v-if="oauthStatusText && !oauthError"
            class="text-xs flex items-center gap-2"
            style="color: var(--ds-text-secondary)"
          >
            <Loader2 v-if="oauthBusy" class="w-3.5 h-3.5 animate-spin shrink-0" />
            <span>{{ oauthStatusText }}</span>
          </div>
          <div
            v-if="oauthError"
            class="text-xs"
            style="color: var(--ds-error)"
          >
            {{ oauthError }}
          </div>
        </div>

        <!-- Local CLI Credential Import (explicit user trigger only) -->
        <div
          class="p-4 rounded-xl border space-y-3"
          style="
            background: var(--ds-bg-primary);
            border-color: var(--ds-border-default);
          "
        >
          <div class="flex items-center justify-between gap-3">
            <div class="min-w-0">
              <div class="text-sm font-medium">导入本机已登录订阅凭证</div>
              <div class="text-xs mt-0.5" style="color: var(--ds-text-muted)">
                仅在你主动点击时检查本机已登录的官方 CLI 凭证，并直接转存至 Windows 凭据管理器（前端不接触明文）。
              </div>
            </div>
            <button
              type="button"
              class="gda-btn gda-btn-secondary shrink-0"
              :disabled="detectingLocal"
              @click="runDetectLocal"
            >
              <Loader2
                v-if="detectingLocal"
                class="w-3.5 h-3.5 animate-spin shrink-0"
              />
              <ScanSearch v-else class="w-3.5 h-3.5 shrink-0" />
              <span>检测本机凭证</span>
            </button>
          </div>

          <div
            v-if="detectedInfo?.detected"
            class="p-3 rounded-lg border flex flex-wrap items-center justify-between gap-3"
            style="
              border-color: color-mix(in oklab, var(--ds-success) 45%, transparent);
              background: color-mix(in oklab, var(--ds-success) 8%, transparent);
            "
          >
            <div class="flex items-center gap-2 text-xs">
              <CheckCircle2
                class="w-4 h-4 shrink-0"
                style="color: var(--ds-success)"
              />
              <span>
                已检测到「{{ detectedInfo.sourceLabel }}」（<code class="font-mono">{{ detectedInfo.maskedToken }}</code>）
              </span>
            </div>
            <button
              type="button"
              class="gda-btn gda-btn-primary gda-btn-sm"
              :disabled="submitting"
              @click="importSubscriptionCredential(true)"
            >
              一键导入并连接
            </button>
          </div>

          <div
            v-else-if="detectedInfo && !detectedInfo.detected"
            class="text-xs"
            style="color: var(--ds-text-muted)"
          >
            {{ detectedInfo.hint }}
          </div>
        </div>

        <!-- Manual token / subscription endpoint fallback -->
        <div class="space-y-3.5 pt-1">
          <div class="text-xs font-semibold" style="color: var(--ds-text-secondary)">
            或手动填入订阅令牌与接口地址
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
            <div>
              <label class="gda-label">显示名称</label>
              <input v-model="subName" class="gda-input" />
            </div>
            <div>
              <label class="gda-label">服务接口地址</label>
              <input v-model="subBaseUrl" class="gda-input font-mono" />
            </div>
          </div>
          <div>
            <label class="gda-label">订阅访问令牌 / 密钥</label>
            <input
              v-model="subManualToken"
              type="password"
              class="gda-input font-mono"
              :placeholder="activeSubPreset.tokenPlaceholder"
            />
          </div>

          <div class="flex justify-end gap-2 pt-1">
            <button
              type="button"
              class="gda-btn gda-btn-ghost"
              @click="backToCatalog"
            >
              返回列表
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              :disabled="submitting || !subManualToken.trim() || !subBaseUrl.trim()"
              @click="importSubscriptionCredential(false)"
            >
              <Loader2 v-if="submitting" class="w-3.5 h-3.5 animate-spin shrink-0" />
              <span>{{ submitting ? "正在导入..." : "保存订阅连接" }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.service-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

@media (max-width: 820px) {
  .service-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

.service-card {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 12px 13px;
  border-radius: var(--radius-md);
  border: 1px solid var(--ds-border-default);
  background: var(--ds-bg-secondary);
  color: var(--ds-text-primary);
  text-align: left;
  min-width: 0;
  transition:
    background-color 150ms var(--ease-out-expo),
    border-color 150ms var(--ease-out-expo),
    transform 120ms var(--ease-out-expo);
}

.service-card:hover {
  background: var(--ds-bg-hover);
  border-color: var(--ds-border-strong);
}

.service-card:active {
  transform: scale(0.985);
}

.service-badge {
  width: 30px;
  height: 30px;
  border-radius: 9999px;
  background: var(--ds-bg-tertiary);
  border: 1px solid var(--ds-border-default);
  color: var(--ds-text-primary);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  font-weight: 600;
  flex-shrink: 0;
}

.service-meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
  gap: 2px;
}

.service-name {
  font-size: var(--text-xs);
  font-weight: 600;
  color: var(--ds-text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.service-sub {
  font-size: 11px;
  color: var(--ds-text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
