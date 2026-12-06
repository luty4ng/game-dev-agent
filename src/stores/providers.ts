import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "@/api/http";
import type { ApiMode, ModelEntry, ProviderConfig, ProviderKind } from "@/types/api";

export interface ConnectionTestResult {
  ok: boolean;
  latencyMs: number;
  modelCount: number;
  message: string;
}

export interface OpenRouterOAuthStartResult {
  flowId: string;
  authUrl: string;
  callbackUrl: string;
}

export interface GitHubDeviceStartResult {
  flowId: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export interface OAuthFlowStatusResult {
  flowId: string;
  kind: string;
  status: "pending" | "completed" | "expired" | "error";
  message?: string | null;
  provider?: ProviderConfig | null;
}

export interface DetectSubscriptionResult {
  detected: boolean;
  sourceLabel?: string | null;
  maskedToken?: string | null;
  suggestedBaseUrl: string;
  hint: string;
}

export const useProvidersStore = defineStore("providers", () => {
  const providers = ref<ProviderConfig[]>([]);
  const models = ref<ModelEntry[]>([]);
  const loading = ref(false);

  const enabledModels = computed(() => {
    const enabledProviderIds = new Set(
      providers.value.filter((p) => p.enabled).map((p) => p.id)
    );
    return models.value.filter(
      (m) => m.enabled && enabledProviderIds.has(m.providerId)
    );
  });

  function upsertLocalProvider(item: ProviderConfig) {
    const idx = providers.value.findIndex((p) => p.id === item.id);
    if (idx !== -1) providers.value[idx] = item;
    else providers.value.push(item);
  }

  async function fetchAll() {
    loading.value = true;
    try {
      const [pList, mList] = await Promise.all([
        api.get<ProviderConfig[]>("/providers"),
        api.get<ModelEntry[]>("/models"),
      ]);
      providers.value = pList;
      models.value = mList;
    } finally {
      loading.value = false;
    }
  }

  async function createProvider(input: {
    name: string;
    kind: ProviderKind;
    baseUrl: string;
    apiKey?: string;
    extraHeaders?: Record<string, string>;
  }) {
    const created = await api.post<ProviderConfig>("/providers", input);
    upsertLocalProvider(created);
    return created;
  }

  async function updateProvider(
    id: string,
    input: {
      name?: string;
      kind?: ProviderKind;
      baseUrl?: string;
      apiKey?: string;
      clearApiKey?: boolean;
      extraHeaders?: Record<string, string>;
      enabled?: boolean;
    }
  ) {
    const updated = await api.patch<ProviderConfig>(`/providers/${id}`, input);
    upsertLocalProvider(updated);
    return updated;
  }

  async function deleteProvider(id: string) {
    await api.delete(`/providers/${id}`);
    providers.value = providers.value.filter((p) => p.id !== id);
    models.value = models.value.filter((m) => m.providerId !== id);
  }

  async function testProvider(id: string): Promise<ConnectionTestResult> {
    return api.post<ConnectionTestResult>(`/providers/${id}/test`);
  }

  async function syncProviderModels(id: string): Promise<ModelEntry[]> {
    const synced = await api.post<ModelEntry[]>(`/providers/${id}/sync-models`);
    models.value = [
      ...models.value.filter((m) => m.providerId !== id),
      ...synced,
    ];
    return synced;
  }

  async function startOpenRouterOAuth(): Promise<OpenRouterOAuthStartResult> {
    return api.post<OpenRouterOAuthStartResult>("/providers/oauth/openrouter/start");
  }

  async function getOAuthFlowStatus(flowId: string): Promise<OAuthFlowStatusResult> {
    const res = await api.get<OAuthFlowStatusResult>(
      `/providers/oauth/flows/${encodeURIComponent(flowId)}`
    );
    if (res.provider) {
      upsertLocalProvider(res.provider);
    }
    return res;
  }

  async function startGitHubDeviceFlow(): Promise<GitHubDeviceStartResult> {
    return api.post<GitHubDeviceStartResult>("/providers/oauth/github/start");
  }

  async function pollGitHubDeviceFlow(flowId: string): Promise<OAuthFlowStatusResult> {
    const res = await api.post<OAuthFlowStatusResult>(
      `/providers/oauth/github/poll/${encodeURIComponent(flowId)}`
    );
    if (res.provider) {
      upsertLocalProvider(res.provider);
    }
    return res;
  }

  async function detectLocalSubscription(
    serviceId: string
  ): Promise<DetectSubscriptionResult> {
    return api.post<DetectSubscriptionResult>("/providers/subscription/detect", {
      serviceId,
    });
  }

  async function importSubscription(input: {
    serviceId: string;
    name: string;
    baseUrl: string;
    kind?: ProviderKind;
    useDetected: boolean;
    manualToken?: string;
    extraHeaders?: Record<string, string>;
  }): Promise<ProviderConfig> {
    const created = await api.post<ProviderConfig>(
      "/providers/subscription/import",
      input
    );
    upsertLocalProvider(created);
    return created;
  }

  async function createModel(input: {
    providerId: string;
    modelSlug: string;
    displayName?: string;
    apiMode?: ApiMode;
    contextWindow?: number;
    maxOutputTokens?: number;
    supportsVision?: boolean;
    supportsTools?: boolean;
    supportsReasoning?: boolean;
  }) {
    const created = await api.post<ModelEntry>("/models", input);
    const idx = models.value.findIndex((m) => m.id === created.id);
    if (idx !== -1) models.value[idx] = created;
    else models.value.push(created);
    return created;
  }

  async function updateModel(id: string, patch: Partial<ModelEntry>) {
    const updated = await api.patch<ModelEntry>(`/models/${encodeURIComponent(id)}`, patch);
    const idx = models.value.findIndex((m) => m.id === id);
    if (idx !== -1) models.value[idx] = updated;
    return updated;
  }

  async function deleteModel(id: string) {
    await api.delete(`/models/${encodeURIComponent(id)}`);
    models.value = models.value.filter((m) => m.id !== id);
  }

  return {
    providers,
    models,
    enabledModels,
    loading,
    fetchAll,
    createProvider,
    updateProvider,
    deleteProvider,
    testProvider,
    syncProviderModels,
    startOpenRouterOAuth,
    getOAuthFlowStatus,
    startGitHubDeviceFlow,
    pollGitHubDeviceFlow,
    detectLocalSubscription,
    importSubscription,
    createModel,
    updateModel,
    deleteModel,
  };
});
