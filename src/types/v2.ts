import type { PermissionMode } from "./api";

export type BotItemStatus =
  | "planned"
  | "working"
  | "waiting"
  | "needs_you"
  | "done"
  | "canceled";

export type BotTriggerKind = "cron" | "once" | "webhook";

export interface BotConfig {
  id: string;
  name: string;
  avatar: string;
  roleTag: string;
  projectId?: string | null;
  providerId?: string | null;
  modelId?: string | null;
  permissionMode: PermissionMode;
  homeDir: string;
  projectSyncEnabled: boolean;
  enabledSkills: string[];
  enabledMcp: string[];
  muted: boolean;
  enabled: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface BotHomeFiles {
  soulMarkdown: string;
  memoryMarkdown: string;
  homeDir: string;
}

export interface BotItem {
  id: string;
  botId: string;
  title: string;
  description: string;
  doneMeans: string;
  status: BotItemStatus;
  choices: string[];
  snoozedUntil?: number | null;
  sessionId?: string | null;
  lastActivityAt: number;
  createdAt: number;
  updatedAt: number;
}

export interface BotTrigger {
  id: string;
  botId: string;
  kind: BotTriggerKind;
  label: string;
  scheduleExpr: string;
  promptTemplate: string;
  targetWorkflowId?: string | null;
  webhookToken: string;
  enabled: boolean;
  lastFiredAt?: number | null;
  nextFireAt?: number | null;
  createdAt: number;
}

export interface BotRun {
  id: string;
  botId: string;
  triggerId?: string | null;
  itemId?: string | null;
  sessionId?: string | null;
  workflowRunId?: string | null;
  status: string;
  summary: string;
  startedAt: number;
  finishedAt?: number | null;
}

export type WorkflowNodeKind =
  | "text_input"
  | "file_picker"
  | "llm_chat"
  | "agent_task"
  | "json_extract"
  | "file_io"
  | "shell_cmd"
  | "mcp_tool"
  | "condition_foreach"
  | "approval_output";

export interface WorkflowNode {
  id: string;
  kind: WorkflowNodeKind;
  label: string;
  position: { x: number; y: number };
  config: Record<string, unknown>;
  maxRetries: number;
}

export interface WorkflowEdge {
  id: string;
  source: string;
  sourceHandle?: string | null;
  target: string;
  targetHandle?: string | null;
  portType?: string | null;
}

export interface WorkflowGraph {
  nodes: WorkflowNode[];
  edges: WorkflowEdge[];
}

export interface WorkflowDef {
  id: string;
  name: string;
  description: string;
  projectId?: string | null;
  schemaVersion: number;
  graph: WorkflowGraph;
  createdAt: number;
  updatedAt: number;
}

export interface WorkflowNodeRunState {
  nodeId: string;
  status: "pending" | "running" | "waiting_approval" | "succeeded" | "skipped" | "failed";
  output?: Record<string, unknown> | null;
  error?: string | null;
  durationMs?: number | null;
  attempt: number;
}

export interface WorkflowRun {
  id: string;
  workflowId: string;
  status: string;
  inputs: Record<string, unknown>;
  outputs: Record<string, unknown>;
  nodeStates: Record<string, WorkflowNodeRunState>;
  error?: string | null;
  startedAt: number;
  finishedAt?: number | null;
}

export type WorkflowStreamEvent =
  | { type: "run_started"; runId: string; workflowId: string }
  | { type: "node_started"; nodeId: string; attempt: number }
  | {
      type: "node_waiting_approval";
      nodeId: string;
      prompt: string;
      preview: Record<string, unknown>;
    }
  | {
      type: "node_succeeded";
      nodeId: string;
      output: Record<string, unknown>;
      durationMs: number;
    }
  | { type: "node_skipped"; nodeId: string; reason: string }
  | { type: "node_failed"; nodeId: string; error: string; durationMs: number }
  | { type: "run_finished"; runId: string; status: string; error?: string | null };
