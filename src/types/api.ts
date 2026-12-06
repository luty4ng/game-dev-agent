export type EngineHint = "generic" | "unity" | "unreal" | "godot" | "web";
export type PermissionMode = "ask" | "accept_edits" | "auto";
export type SessionStatus = "idle" | "running" | "awaiting_approval" | "error";
export type MessageRole = "system" | "user" | "assistant" | "tool" | "summary";
export type ToolSource = "builtin" | "mcp";
export type ToolExecStatus =
  | "pending_approval"
  | "approved"
  | "rejected"
  | "running"
  | "succeeded"
  | "failed";
export type ProviderKind =
  | "openai_compatible"
  | "openai_responses"
  | "anthropic_reserved"
  | "gemini_reserved";
export type ApiMode = "chat_completions" | "responses";
export type McpScope = "global" | "project";
export type McpTransport = "stdio" | "streamable_http" | "sse";
export type SkillScope = "builtin" | "global" | "project";
export type RiskLevel = "low" | "medium" | "high";
export type ApprovalDecision = "allow_once" | "allow_session" | "reject";

export interface BackendBootstrap {
  baseUrl: string;
  token: string;
  appVersion: string;
  dataDir: string;
}

export type RuntimeHealth =
  | { mode: "redis_connected"; latencyMs: number; url: string }
  | { mode: "memory_fallback"; reason: string; configuredUrl: string };

export interface HealthResponse {
  status: string;
  version: string;
  sqlite: string;
  runtime: RuntimeHealth;
}

export interface Project {
  id: string;
  name: string;
  rootPath: string;
  engineHint: EngineHint;
  defaultModelId?: string | null;
  ignorePatterns: string[];
  archived: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface Session {
  id: string;
  projectId?: string | null;
  parentSessionId?: string | null;
  forkedFromMsgId?: string | null;
  title: string;
  permissionMode: PermissionMode;
  providerId?: string | null;
  modelId?: string | null;
  status: SessionStatus;
  archived: boolean;
  pinned: boolean;
  contextTokensUsed: number;
  contextTokensMax: number;
  createdAt: number;
  updatedAt: number;
}

export interface AttachmentRef {
  kind: string;
  name: string;
  path?: string;
  mimeType?: string;
  dataUrl?: string;
  textSnippet?: string;
}

export type ContentBlock =
  | { type: "text"; text: string }
  | { type: "thinking"; text: string }
  | { type: "image"; dataUrl: string; mimeType?: string; name?: string }
  | { type: "file_ref"; path: string; name: string; snippet?: string }
  | {
      type: "tool_use";
      toolExecId: string;
      callId: string;
      source: ToolSource;
      serverName?: string;
      toolName: string;
      arguments: unknown;
    }
  | {
      type: "tool_result";
      toolExecId: string;
      callId: string;
      status: ToolExecStatus;
      output: string;
      diffPatch?: string;
    };

export interface TokenUsage {
  promptTokens: number;
  completionTokens: number;
  cachedTokens: number;
}

export interface Message {
  id: string;
  sessionId: string;
  parentMsgId?: string | null;
  role: MessageRole;
  content: ContentBlock[];
  reasoningText?: string | null;
  usage?: TokenUsage | null;
  isCompacted: boolean;
  createdAt: number;
}

export interface ToolExecution {
  id: string;
  sessionId: string;
  messageId: string;
  toolCallId: string;
  source: ToolSource;
  serverName?: string | null;
  toolName: string;
  argumentsJson: string;
  status: ToolExecStatus;
  resultText?: string | null;
  diffPatch?: string | null;
  startedAt?: number | null;
  finishedAt?: number | null;
}

export interface ProviderConfig {
  id: string;
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  apiKeyRef?: string | null;
  apiKeyMasked?: string | null;
  hasApiKey: boolean;
  extraHeaders: Record<string, string>;
  enabled: boolean;
  isBuiltin: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface ModelEntry {
  id: string;
  providerId: string;
  modelSlug: string;
  displayName: string;
  apiMode: ApiMode;
  contextWindow: number;
  maxOutputTokens: number;
  supportsVision: boolean;
  supportsTools: boolean;
  supportsReasoning: boolean;
  enabled: boolean;
}

export interface McpServerConfig {
  id: string;
  scope: McpScope;
  projectId?: string | null;
  name: string;
  transport: McpTransport;
  configJson: Record<string, unknown>;
  presetTag?: string | null;
  enabled: boolean;
  autoApprove: string[];
  createdAt: number;
  updatedAt: number;
}

export interface SkillInfo {
  skillKey: string;
  name: string;
  description: string;
  tags: string[];
  scope: SkillScope;
  projectId?: string | null;
  path: string;
  enabled: boolean;
  pinned: boolean;
}

export interface AppSettings {
  theme: "dark" | "light" | "system";
  fontScale: number;
  density: "compact" | "comfortable";
  autoCollapseThinking: boolean;
  autoCollapseSettledGroups: boolean;
  contextDisplayMode: "used" | "remaining";
  sendOnEnter: boolean;
  defaultPermissionMode: PermissionMode;
  maxAgentSteps: number;
  autoCompactThreshold: number;
  preferredShell: string;
  providerMaxRetries: number;
  redisUrl: string;
  redisEnabled: boolean;
  closeToTray: boolean;
  defaultModelId?: string | null;
}

export type AgentStreamEvent =
  | { type: "run_started"; runId: string; sessionId: string; assistantMsgId: string }
  | { type: "thinking_delta"; delta: string }
  | { type: "text_delta"; delta: string }
  | {
      type: "tool_call_detected";
      toolExecId: string;
      callId: string;
      source: ToolSource;
      serverName?: string;
      toolName: string;
      argsPreview: string;
    }
  | {
      type: "approval_required";
      approvalId: string;
      toolExecId: string;
      toolName: string;
      riskLevel: RiskLevel;
      summary: string;
      args: unknown;
      diffPreview?: string;
    }
  | { type: "tool_call_started"; toolExecId: string }
  | {
      type: "tool_call_output_delta";
      toolExecId: string;
      stream: "stdout" | "stderr";
      delta: string;
    }
  | {
      type: "tool_call_finished";
      toolExecId: string;
      status: ToolExecStatus;
      resultPreview: string;
      diffPatch?: string;
      durationMs: number;
    }
  | { type: "context_usage"; usedTokens: number; maxTokens: number; compacted?: boolean }
  | {
      type: "run_finished";
      finishReason: "stop" | "cancelled" | "max_steps" | "error";
      error?: string;
    };
