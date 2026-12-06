import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "@/api/http";
import type { PermissionMode } from "@/types/api";
import type {
  BotConfig,
  BotHomeFiles,
  BotItem,
  BotItemStatus,
  BotRun,
  BotTrigger,
  BotTriggerKind,
} from "@/types/v2";

export const useBotsStore = defineStore("bots", () => {
  const bots = ref<BotConfig[]>([]);
  const items = ref<BotItem[]>([]);
  const triggers = ref<BotTrigger[]>([]);
  const runs = ref<BotRun[]>([]);
  const homeFiles = ref<BotHomeFiles | null>(null);
  const activeBotId = ref<string | null>(null);
  const loading = ref(false);

  const activeBot = computed(
    () => bots.value.find((b) => b.id === activeBotId.value) ?? null
  );

  /** Unmuted bots' `needs_you` item count — drives the ActivityRail unread badge. */
  const needsYouCount = computed(() => {
    const mutedIds = new Set(bots.value.filter((b) => b.muted).map((b) => b.id));
    return items.value.filter(
      (i) => i.status === "needs_you" && !mutedIds.has(i.botId)
    ).length;
  });

  async function fetchOverview() {
    loading.value = true;
    try {
      const [bList, allItems] = await Promise.all([
        api.get<BotConfig[]>("/bots"),
        api.get<BotItem[]>("/bots/items"),
      ]);
      bots.value = bList;
      items.value = allItems;
      if (activeBotId.value && !bList.some((b) => b.id === activeBotId.value)) {
        activeBotId.value = bList[0]?.id ?? null;
      } else if (!activeBotId.value && bList.length > 0) {
        activeBotId.value = bList[0].id;
      }
      if (activeBotId.value) {
        await loadBotDetails(activeBotId.value);
      }
    } finally {
      loading.value = false;
    }
  }

  async function loadBotDetails(botId: string) {
    activeBotId.value = botId;
    const [home, trigs, rList] = await Promise.all([
      api.get<BotHomeFiles>(`/bots/${botId}/home`),
      api.get<BotTrigger[]>(`/bots/${botId}/triggers`),
      api.get<BotRun[]>(`/bots/${botId}/runs`),
    ]);
    homeFiles.value = home;
    triggers.value = trigs;
    runs.value = rList;
  }

  async function createBot(input: {
    name: string;
    avatar?: string;
    roleTag?: string;
    projectId?: string | null;
    modelId?: string | null;
    permissionMode?: PermissionMode;
    soulMarkdown?: string;
    memoryMarkdown?: string;
  }) {
    const created = await api.post<BotConfig>("/bots", input);
    bots.value.unshift(created);
    await loadBotDetails(created.id);
    return created;
  }

  async function updateBot(id: string, patch: Record<string, unknown>) {
    const updated = await api.patch<BotConfig>(`/bots/${id}`, patch);
    const idx = bots.value.findIndex((b) => b.id === id);
    if (idx !== -1) bots.value[idx] = updated;
    return updated;
  }

  async function deleteBot(id: string) {
    await api.delete(`/bots/${id}`);
    bots.value = bots.value.filter((b) => b.id !== id);
    items.value = items.value.filter((i) => i.botId !== id);
    if (activeBotId.value === id) {
      activeBotId.value = bots.value[0]?.id ?? null;
      if (activeBotId.value) {
        await loadBotDetails(activeBotId.value);
      } else {
        homeFiles.value = null;
        triggers.value = [];
        runs.value = [];
      }
    }
  }

  async function saveHomeFiles(botId: string, files: BotHomeFiles) {
    const saved = await api.put<BotHomeFiles>(`/bots/${botId}/home`, files);
    homeFiles.value = saved;
    return saved;
  }

  async function appendMemory(botId: string, line: string) {
    const updated = await api.post<BotHomeFiles>(`/bots/${botId}/memory`, { line });
    homeFiles.value = updated;
    return updated;
  }

  async function createItem(
    botId: string,
    input: {
      title: string;
      description?: string;
      doneMeans?: string;
      status?: BotItemStatus;
      choices?: string[];
      wakeImmediately?: boolean;
    }
  ) {
    const created = await api.post<BotItem>(`/bots/${botId}/items`, input);
    items.value.unshift(created);
    if (input.wakeImmediately) {
      runs.value = await api.get<BotRun[]>(`/bots/${botId}/runs`);
    }
    return created;
  }

  async function updateItem(itemId: string, patch: Partial<BotItem>) {
    const updated = await api.patch<BotItem>(`/bots/items/${itemId}`, patch);
    const idx = items.value.findIndex((i) => i.id === itemId);
    if (idx !== -1) items.value[idx] = updated;
    return updated;
  }

  async function deleteItem(itemId: string) {
    await api.delete(`/bots/items/${itemId}`);
    items.value = items.value.filter((i) => i.id !== itemId);
  }

  async function respondItem(itemId: string, reply: string) {
    const run = await api.post<BotRun>(`/bots/items/${itemId}/respond`, { reply });
    runs.value.unshift(run);
    items.value = await api.get<BotItem[]>("/bots/items");
    return run;
  }

  async function createTrigger(
    botId: string,
    input: {
      kind: BotTriggerKind;
      label: string;
      scheduleExpr?: string;
      promptTemplate?: string;
      targetWorkflowId?: string | null;
      enabled?: boolean;
    }
  ) {
    const created = await api.post<BotTrigger>(`/bots/${botId}/triggers`, input);
    triggers.value.unshift(created);
    return created;
  }

  async function updateTrigger(triggerId: string, patch: Record<string, unknown>) {
    const updated = await api.patch<BotTrigger>(`/bots/triggers/${triggerId}`, patch);
    const idx = triggers.value.findIndex((t) => t.id === triggerId);
    if (idx !== -1) triggers.value[idx] = updated;
    return updated;
  }

  async function deleteTrigger(triggerId: string) {
    await api.delete(`/bots/triggers/${triggerId}`);
    triggers.value = triggers.value.filter((t) => t.id !== triggerId);
  }

  async function wakeBot(
    botId: string,
    input: { prompt?: string; itemId?: string; triggerId?: string } = {}
  ) {
    const run = await api.post<BotRun>(`/bots/${botId}/wake`, input);
    runs.value.unshift(run);
    items.value = await api.get<BotItem[]>("/bots/items");
    return run;
  }

  return {
    bots,
    items,
    triggers,
    runs,
    homeFiles,
    activeBotId,
    activeBot,
    needsYouCount,
    loading,
    fetchOverview,
    loadBotDetails,
    createBot,
    updateBot,
    deleteBot,
    saveHomeFiles,
    appendMemory,
    createItem,
    updateItem,
    deleteItem,
    respondItem,
    createTrigger,
    updateTrigger,
    deleteTrigger,
    wakeBot,
  };
});
