import { defineStore } from "pinia";
import { ref } from "vue";
import { api } from "@/api/http";
import { subscribeRunSse, type SseSubscription } from "@/api/sse";
import { useSessionsStore } from "./sessions";
import type {
  AgentStreamEvent,
  ApprovalDecision,
  AttachmentRef,
  Message,
  PermissionMode,
  RiskLevel,
  Session,
  ToolExecStatus,
  ToolExecution,
  ToolSource,
} from "@/types/api";

export interface LiveToolItem {
  toolExecId: string;
  callId: string;
  source: ToolSource;
  serverName?: string;
  toolName: string;
  argsPreview: string;
  status: ToolExecStatus;
  outputStream: string;
  resultPreview?: string;
  diffPatch?: string;
  durationMs?: number;
}

export interface PendingApprovalItem {
  approvalId: string;
  toolExecId: string;
  toolName: string;
  riskLevel: RiskLevel;
  summary: string;
  args: unknown;
  diffPreview?: string;
}

interface SessionDetailResponse {
  session: Session;
  messages: Message[];
  toolExecutions: ToolExecution[];
  activeRunId: string | null;
}

export const useChatStore = defineStore("chat", () => {
  const messages = ref<Message[]>([]);
  const toolExecutions = ref<ToolExecution[]>([]);
  const loading = ref(false);

  // Live streaming state for the currently active run
  const activeRunId = ref<string | null>(null);
  const streamingThinking = ref("");
  const streamingText = ref("");
  const liveTools = ref<LiveToolItem[]>([]);
  const pendingApprovals = ref<PendingApprovalItem[]>([]);
  const lastRunError = ref<string | null>(null);

  // Transcript search (Ctrl+F)
  const searchOpen = ref(false);
  const searchQuery = ref("");

  let currentSse: SseSubscription | null = null;
  let lastEventIdByRun = new Map<string, string>();

  function resetLiveState() {
    streamingThinking.value = "";
    streamingText.value = "";
    liveTools.value = [];
    pendingApprovals.value = [];
    lastRunError.value = null;
  }

  function detachStream() {
    if (currentSse) {
      currentSse.close();
      currentSse = null;
    }
  }

  async function loadSession(sessionId: string) {
    detachStream();
    resetLiveState();
    loading.value = true;
    try {
      const detail = await api.get<SessionDetailResponse>(`/sessions/${sessionId}`);
      messages.value = detail.messages;
      toolExecutions.value = detail.toolExecutions;
      activeRunId.value = detail.activeRunId;
      useSessionsStore().syncLocalSession(detail.session);

      if (detail.activeRunId) {
        attachRunStream(sessionId, detail.activeRunId);
      }
    } finally {
      loading.value = false;
    }
  }

  function attachRunStream(sessionId: string, runId: string) {
    detachStream();
    activeRunId.value = runId;
    const cursor = lastEventIdByRun.get(runId);

    currentSse = subscribeRunSse(
      runId,
      (event, eventId) => {
        if (eventId) lastEventIdByRun.set(runId, eventId);
        applyStreamEvent(sessionId, event);
      },
      (err) => {
        lastRunError.value = err.message;
        activeRunId.value = null;
      },
      cursor
    );
  }

  function applyStreamEvent(sessionId: string, event: AgentStreamEvent) {
    const sessionsStore = useSessionsStore();
    switch (event.type) {
      case "run_started": {
        lastRunError.value = null;
        break;
      }
      case "thinking_delta": {
        streamingThinking.value += event.delta;
        break;
      }
      case "text_delta": {
        streamingText.value += event.delta;
        break;
      }
      case "tool_call_detected": {
        liveTools.value.push({
          toolExecId: event.toolExecId,
          callId: event.callId,
          source: event.source,
          serverName: event.serverName,
          toolName: event.toolName,
          argsPreview: event.argsPreview,
          status: "pending_approval",
          outputStream: "",
        });
        break;
      }
      case "approval_required": {
        pendingApprovals.value.push({
          approvalId: event.approvalId,
          toolExecId: event.toolExecId,
          toolName: event.toolName,
          riskLevel: event.riskLevel,
          summary: event.summary,
          args: event.args,
          diffPreview: event.diffPreview,
        });
        const s = sessionsStore.sessions.find((x) => x.id === sessionId);
        if (s) s.status = "awaiting_approval";
        break;
      }
      case "tool_call_started": {
        const item = liveTools.value.find(
          (t) => t.toolExecId === event.toolExecId
        );
        if (item) item.status = "running";
        pendingApprovals.value = pendingApprovals.value.filter(
          (a) => a.toolExecId !== event.toolExecId
        );
        const s = sessionsStore.sessions.find((x) => x.id === sessionId);
        if (s) s.status = "running";
        break;
      }
      case "tool_call_output_delta": {
        const item = liveTools.value.find(
          (t) => t.toolExecId === event.toolExecId
        );
        if (item) {
          item.outputStream += event.delta;
          if (item.outputStream.length > 32_000) {
            item.outputStream = item.outputStream.slice(-24_000);
          }
        }
        break;
      }
      case "tool_call_finished": {
        const item = liveTools.value.find(
          (t) => t.toolExecId === event.toolExecId
        );
        if (item) {
          item.status = event.status;
          item.resultPreview = event.resultPreview;
          item.diffPatch = event.diffPatch;
          item.durationMs = event.durationMs;
        }
        pendingApprovals.value = pendingApprovals.value.filter(
          (a) => a.toolExecId !== event.toolExecId
        );
        break;
      }
      case "context_usage": {
        const s = sessionsStore.sessions.find((x) => x.id === sessionId);
        if (s) {
          s.contextTokensUsed = event.usedTokens;
          s.contextTokensMax = event.maxTokens;
        }
        break;
      }
      case "run_finished": {
        if (event.finishReason === "error" && event.error) {
          lastRunError.value = event.error;
        }
        detachStream();
        activeRunId.value = null;
        // Reload persisted messages and updated session state from SQLite
        void (async () => {
          try {
            const detail = await api.get<SessionDetailResponse>(
              `/sessions/${sessionId}`
            );
            if (sessionsStore.activeSessionId === sessionId) {
              messages.value = detail.messages;
              toolExecutions.value = detail.toolExecutions;
              resetLiveState();
              if (event.finishReason === "error" && event.error) {
                lastRunError.value = event.error;
              }
            }
            sessionsStore.syncLocalSession(detail.session);
          } catch {
            // Keep existing messages visible
          }
        })();
        break;
      }
    }
  }

  async function sendPrompt(input: {
    sessionId: string;
    prompt: string;
    attachments?: AttachmentRef[];
    activatedSkills?: string[];
    modelId?: string | null;
    permissionMode?: PermissionMode;
  }) {
    resetLiveState();
    const res = await api.post<{ runId: string; userMsgId: string }>(
      `/sessions/${input.sessionId}/runs`,
      {
        prompt: input.prompt,
        attachments: input.attachments ?? [],
        activatedSkills: input.activatedSkills ?? [],
        modelId: input.modelId ?? null,
        permissionMode: input.permissionMode ?? null,
      }
    );

    // Optimistically reload user message then attach SSE stream
    const detail = await api.get<SessionDetailResponse>(
      `/sessions/${input.sessionId}`
    );
    messages.value = detail.messages;
    toolExecutions.value = detail.toolExecutions;
    useSessionsStore().syncLocalSession(detail.session);

    attachRunStream(input.sessionId, res.runId);
  }

  async function cancelActiveRun() {
    if (!activeRunId.value) return;
    await api.post(`/runs/${activeRunId.value}/cancel`);
  }

  async function submitApproval(approvalId: string, decision: ApprovalDecision) {
    await api.post(`/approvals/${approvalId}`, { decision });
    pendingApprovals.value = pendingApprovals.value.filter(
      (a) => a.approvalId !== approvalId
    );
  }

  async function compactCurrentSession(sessionId: string) {
    await api.post(`/sessions/${sessionId}/compact`);
    await loadSession(sessionId);
  }

  return {
    messages,
    toolExecutions,
    loading,
    activeRunId,
    streamingThinking,
    streamingText,
    liveTools,
    pendingApprovals,
    lastRunError,
    searchOpen,
    searchQuery,
    loadSession,
    sendPrompt,
    cancelActiveRun,
    submitApproval,
    compactCurrentSession,
    detachStream,
  };
});
