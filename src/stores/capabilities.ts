import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "@/api/http";
import type { McpScope, McpServerConfig, McpTransport, SkillInfo, SkillScope } from "@/types/api";

export interface ExternalSkillCandidate {
  sourceTool: string;
  name: string;
  description: string;
  sourceDir: string;
}

export interface McpToolSummary {
  name: string;
  namespacedName: string;
  description: string;
}

export interface McpServerStatusView {
  server: McpServerConfig;
  connected: boolean;
  lastError?: string | null;
  tools: McpToolSummary[];
}

export const useCapabilitiesStore = defineStore("capabilities", () => {
  const skills = ref<SkillInfo[]>([]);
  const externalSkills = ref<ExternalSkillCandidate[]>([]);
  const mcpServers = ref<McpServerStatusView[]>([]);
  const loadingSkills = ref(false);
  const loadingMcp = ref(false);

  const activeMcpCount = computed(
    () => mcpServers.value.filter((s) => s.connected).length
  );

  // ==================== Skills ====================

  async function fetchSkills(projectId?: string | null) {
    loadingSkills.value = true;
    try {
      const qs = projectId ? `?projectId=${encodeURIComponent(projectId)}` : "";
      skills.value = await api.get<SkillInfo[]>(`/skills${qs}`);
    } finally {
      loadingSkills.value = false;
    }
  }

  async function reloadSkills(projectId?: string | null) {
    loadingSkills.value = true;
    try {
      const qs = projectId ? `?projectId=${encodeURIComponent(projectId)}` : "";
      skills.value = await api.post<SkillInfo[]>(`/skills/reload${qs}`);
    } finally {
      loadingSkills.value = false;
    }
  }

  async function toggleSkill(skill: SkillInfo, enabled: boolean, pinned = skill.pinned) {
    await api.patch(`/skills/${encodeURIComponent(skill.skillKey)}`, {
      scope: skill.scope,
      projectId: skill.projectId ?? null,
      enabled,
      pinned,
    });
    const idx = skills.value.findIndex((s) => s.skillKey === skill.skillKey);
    if (idx !== -1) {
      skills.value[idx] = { ...skills.value[idx], enabled, pinned };
    }
  }

  async function readSkillContent(path: string): Promise<string> {
    const res = await api.get<{ path: string; content: string }>(
      `/skills/content?path=${encodeURIComponent(path)}`
    );
    return res.content;
  }

  async function scanExternalSkills() {
    externalSkills.value = await api.get<ExternalSkillCandidate[]>("/skills/external");
    return externalSkills.value;
  }

  async function importSkills(
    sourceDirs: string[],
    targetScope: SkillScope,
    projectId?: string | null
  ) {
    const res = await api.post<{ imported: string[] }>("/skills/import", {
      sourceDirs,
      targetScope,
      projectId: projectId ?? null,
    });
    await fetchSkills(projectId);
    return res.imported;
  }

  // ==================== MCP Servers (M5) ====================

  async function fetchMcpServers(projectId?: string | null) {
    loadingMcp.value = true;
    try {
      const qs = projectId ? `?projectId=${encodeURIComponent(projectId)}` : "";
      mcpServers.value = await api.get<McpServerStatusView[]>(`/mcp/servers${qs}`);
    } catch {
      mcpServers.value = [];
    } finally {
      loadingMcp.value = false;
    }
  }

  async function createMcpServer(input: {
    scope: McpScope;
    projectId?: string | null;
    name: string;
    transport: McpTransport;
    configJson: Record<string, unknown>;
    presetTag?: string | null;
    enabled?: boolean;
    autoApprove?: string[];
  }) {
    const created = await api.post<McpServerStatusView>("/mcp/servers", input);
    mcpServers.value.push(created);
    return created;
  }

  async function updateMcpServer(
    id: string,
    patch: {
      name?: string;
      transport?: McpTransport;
      configJson?: Record<string, unknown>;
      enabled?: boolean;
      autoApprove?: string[];
    }
  ) {
    const updated = await api.patch<McpServerStatusView>(`/mcp/servers/${id}`, patch);
    const idx = mcpServers.value.findIndex((s) => s.server.id === id);
    if (idx !== -1) mcpServers.value[idx] = updated;
    return updated;
  }

  async function deleteMcpServer(id: string) {
    await api.delete(`/mcp/servers/${id}`);
    mcpServers.value = mcpServers.value.filter((s) => s.server.id !== id);
  }

  async function reconnectMcpServer(id: string) {
    const updated = await api.post<McpServerStatusView>(
      `/mcp/servers/${id}/reconnect`
    );
    const idx = mcpServers.value.findIndex((s) => s.server.id === id);
    if (idx !== -1) mcpServers.value[idx] = updated;
    return updated;
  }

  async function importMcpJson(
    rawJson: string,
    scope: McpScope,
    projectId?: string | null
  ) {
    const res = await api.post<{ imported: number }>("/mcp/import", {
      rawJson,
      scope,
      projectId: projectId ?? null,
    });
    await fetchMcpServers(projectId);
    return res.imported;
  }

  return {
    skills,
    externalSkills,
    mcpServers,
    activeMcpCount,
    loadingSkills,
    loadingMcp,
    fetchSkills,
    reloadSkills,
    toggleSkill,
    readSkillContent,
    scanExternalSkills,
    importSkills,
    fetchMcpServers,
    createMcpServer,
    updateMcpServer,
    deleteMcpServer,
    reconnectMcpServer,
    importMcpJson,
  };
});
