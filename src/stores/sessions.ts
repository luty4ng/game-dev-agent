import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "@/api/http";
import type { PermissionMode, Session } from "@/types/api";

export const useSessionsStore = defineStore("sessions", () => {
  const sessions = ref<Session[]>([]);
  const activeSessionId = ref<string | null>(null);
  const searchQuery = ref("");
  const showArchived = ref(false);
  const batchMode = ref(false);
  const selectedIds = ref<Set<string>>(new Set());
  const loading = ref(false);

  const activeSession = computed(
    () => sessions.value.find((s) => s.id === activeSessionId.value) ?? null
  );

  async function fetchSessions() {
    loading.value = true;
    try {
      const params = new URLSearchParams();
      params.set("includeArchived", String(showArchived.value));
      if (searchQuery.value.trim()) {
        params.set("q", searchQuery.value.trim());
      }
      sessions.value = await api.get<Session[]>(`/sessions?${params.toString()}`);
    } finally {
      loading.value = false;
    }
  }

  async function createSession(input?: {
    projectId?: string | null;
    title?: string;
    permissionMode?: PermissionMode;
    modelId?: string | null;
  }) {
    const created = await api.post<Session>("/sessions", input ?? {});
    sessions.value.unshift(created);
    activeSessionId.value = created.id;
    return created;
  }

  async function updateSession(
    id: string,
    patch: {
      projectId?: string | null;
      title?: string;
      permissionMode?: PermissionMode;
      modelId?: string | null;
      archived?: boolean;
      pinned?: boolean;
    }
  ) {
    const updated = await api.patch<Session>(`/sessions/${id}`, patch);
    const idx = sessions.value.findIndex((s) => s.id === id);
    if (idx !== -1) sessions.value[idx] = updated;
    if (updated.archived && !showArchived.value) {
      sessions.value = sessions.value.filter((s) => s.id !== id);
      if (activeSessionId.value === id) {
        activeSessionId.value = sessions.value[0]?.id ?? null;
      }
    }
    return updated;
  }

  async function deleteSession(id: string) {
    await api.delete(`/sessions/${id}`);
    sessions.value = sessions.value.filter((s) => s.id !== id);
    if (activeSessionId.value === id) {
      activeSessionId.value = sessions.value[0]?.id ?? null;
    }
  }

  async function deleteSelectedBatch() {
    const ids = Array.from(selectedIds.value);
    if (ids.length === 0) return;
    await api.post("/sessions/batch-delete", { ids });
    sessions.value = sessions.value.filter((s) => !selectedIds.value.has(s.id));
    if (activeSessionId.value && selectedIds.value.has(activeSessionId.value)) {
      activeSessionId.value = sessions.value[0]?.id ?? null;
    }
    selectedIds.value.clear();
    batchMode.value = false;
  }

  async function branchSession(id: string, fromMsgId?: string, title?: string) {
    const branch = await api.post<Session>(`/sessions/${id}/branch`, {
      fromMsgId: fromMsgId ?? null,
      title: title ?? null,
    });
    sessions.value.unshift(branch);
    activeSessionId.value = branch.id;
    return branch;
  }

  function syncLocalSession(updated: Session) {
    const idx = sessions.value.findIndex((s) => s.id === updated.id);
    if (idx !== -1) sessions.value[idx] = updated;
    else sessions.value.unshift(updated);
  }

  function toggleBatchSelect(id: string) {
    const next = new Set(selectedIds.value);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds.value = next;
  }

  return {
    sessions,
    activeSessionId,
    activeSession,
    searchQuery,
    showArchived,
    batchMode,
    selectedIds,
    loading,
    fetchSessions,
    createSession,
    updateSession,
    deleteSession,
    deleteSelectedBatch,
    branchSession,
    syncLocalSession,
    toggleBatchSelect,
  };
});
