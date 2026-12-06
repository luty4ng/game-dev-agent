import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "@/api/http";
import { getBackendBootstrap } from "@/api/bootstrap";
import type {
  WorkflowDef,
  WorkflowGraph,
  WorkflowNodeRunState,
  WorkflowRun,
  WorkflowStreamEvent,
} from "@/types/v2";

export const useWorkflowsStore = defineStore("workflows", () => {
  const workflows = ref<WorkflowDef[]>([]);
  const activeWorkflowId = ref<string | null>(null);
  const runs = ref<WorkflowRun[]>([]);
  const activeRunId = ref<string | null>(null);
  const nodeStates = ref<Record<string, WorkflowNodeRunState>>({});
  const pendingApproval = ref<{
    runId: string;
    nodeId: string;
    prompt: string;
    previewText: string;
  } | null>(null);
  const running = ref(false);
  let activeEs: EventSource | null = null;

  const activeWorkflow = computed(
    () => workflows.value.find((w) => w.id === activeWorkflowId.value) ?? null
  );

  function closeStream() {
    if (activeEs) {
      activeEs.close();
      activeEs = null;
    }
  }

  async function fetchWorkflows() {
    workflows.value = await api.get<WorkflowDef[]>("/workflows");
    if (
      activeWorkflowId.value &&
      !workflows.value.some((w) => w.id === activeWorkflowId.value)
    ) {
      activeWorkflowId.value = workflows.value[0]?.id ?? null;
    } else if (!activeWorkflowId.value && workflows.value.length > 0) {
      activeWorkflowId.value = workflows.value[0].id;
    }
    if (activeWorkflowId.value) {
      await fetchRuns(activeWorkflowId.value);
    }
  }

  async function fetchRuns(workflowId: string) {
    runs.value = await api.get<WorkflowRun[]>(`/workflows/${workflowId}/runs`);
    const latest = runs.value[0];
    if (latest) {
      nodeStates.value = { ...latest.nodeStates };
    } else {
      nodeStates.value = {};
    }
  }

  async function selectWorkflow(id: string) {
    closeStream();
    activeWorkflowId.value = id;
    pendingApproval.value = null;
    running.value = false;
    await fetchRuns(id);
  }

  async function createWorkflow(input: {
    name: string;
    description?: string;
    projectId?: string | null;
    graph: WorkflowGraph;
  }) {
    const created = await api.post<WorkflowDef>("/workflows", input);
    workflows.value.unshift(created);
    await selectWorkflow(created.id);
    return created;
  }

  async function saveWorkflow(
    id: string,
    patch: {
      name?: string;
      description?: string;
      projectId?: string | null;
      graph?: WorkflowGraph;
    }
  ) {
    const updated = await api.patch<WorkflowDef>(`/workflows/${id}`, patch);
    const idx = workflows.value.findIndex((w) => w.id === id);
    if (idx !== -1) workflows.value[idx] = updated;
    return updated;
  }

  async function deleteWorkflow(id: string) {
    await api.delete(`/workflows/${id}`);
    workflows.value = workflows.value.filter((w) => w.id !== id);
    if (activeWorkflowId.value === id) {
      activeWorkflowId.value = workflows.value[0]?.id ?? null;
      nodeStates.value = {};
      runs.value = [];
      if (activeWorkflowId.value) {
        await fetchRuns(activeWorkflowId.value);
      }
    }
  }

  async function startRun(
    workflowId: string,
    inputs: Record<string, unknown> = {}
  ) {
    closeStream();
    pendingApproval.value = null;
    running.value = true;
    const run = await api.post<WorkflowRun>(`/workflows/${workflowId}/runs`, {
      inputs,
    });
    activeRunId.value = run.id;
    nodeStates.value = { ...run.nodeStates };
    runs.value.unshift(run);

    const { baseUrl, token } = await getBackendBootstrap();
    const url = `${baseUrl}/api/v1/workflow-runs/${encodeURIComponent(run.id)}/events?token=${encodeURIComponent(token)}`;
    const es = new EventSource(url);
    activeEs = es;

    es.addEventListener("workflow", (msg: MessageEvent<string>) => {
      try {
        const ev = JSON.parse(msg.data) as WorkflowStreamEvent;
        applyStreamEvent(run.id, ev);
      } catch {
        // ignore malformed chunk
      }
    });

    es.onerror = () => {
      if (!running.value) {
        closeStream();
      }
    };

    return run;
  }

  function applyStreamEvent(runId: string, ev: WorkflowStreamEvent) {
    if (ev.type === "node_started") {
      nodeStates.value[ev.nodeId] = {
        nodeId: ev.nodeId,
        status: "running",
        attempt: ev.attempt,
      };
    } else if (ev.type === "node_waiting_approval") {
      nodeStates.value[ev.nodeId] = {
        nodeId: ev.nodeId,
        status: "waiting_approval",
        output: ev.preview,
        attempt: 1,
      };
      pendingApproval.value = {
        runId,
        nodeId: ev.nodeId,
        prompt: ev.prompt,
        previewText:
          typeof ev.preview?.text === "string"
            ? ev.preview.text
            : JSON.stringify(ev.preview ?? {}, null, 2),
      };
    } else if (ev.type === "node_succeeded") {
      nodeStates.value[ev.nodeId] = {
        nodeId: ev.nodeId,
        status: "succeeded",
        output: ev.output,
        durationMs: ev.durationMs,
        attempt: nodeStates.value[ev.nodeId]?.attempt ?? 1,
      };
      if (pendingApproval.value?.nodeId === ev.nodeId) {
        pendingApproval.value = null;
      }
    } else if (ev.type === "node_skipped") {
      nodeStates.value[ev.nodeId] = {
        nodeId: ev.nodeId,
        status: "skipped",
        durationMs: 0,
        attempt: 0,
      };
    } else if (ev.type === "node_failed") {
      nodeStates.value[ev.nodeId] = {
        nodeId: ev.nodeId,
        status: "failed",
        error: ev.error,
        durationMs: ev.durationMs,
        attempt: nodeStates.value[ev.nodeId]?.attempt ?? 1,
      };
    } else if (ev.type === "run_finished") {
      running.value = false;
      pendingApproval.value = null;
      closeStream();
      if (activeWorkflowId.value) {
        void fetchRuns(activeWorkflowId.value);
      }
    }
  }

  async function cancelActiveRun() {
    if (!activeRunId.value) return;
    await api.post(`/workflow-runs/${activeRunId.value}/cancel`);
    running.value = false;
    pendingApproval.value = null;
    closeStream();
  }

  async function approvePendingNode(approved: boolean, editedText?: string) {
    if (!pendingApproval.value) return;
    const { runId, nodeId } = pendingApproval.value;
    await api.post(`/workflow-runs/${runId}/approve`, {
      nodeId,
      approved,
      editedText,
    });
    pendingApproval.value = null;
  }

  return {
    workflows,
    activeWorkflowId,
    activeWorkflow,
    runs,
    activeRunId,
    nodeStates,
    pendingApproval,
    running,
    fetchWorkflows,
    selectWorkflow,
    createWorkflow,
    saveWorkflow,
    deleteWorkflow,
    startRun,
    cancelActiveRun,
    approvePendingNode,
    closeStream,
  };
});
