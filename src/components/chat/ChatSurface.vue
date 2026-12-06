<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import {
  AlertCircle,
  GitBranch,
  Search,
  Sparkles,
} from "lucide-vue-next";
import { useSessionsStore } from "@/stores/sessions";
import { useProjectsStore } from "@/stores/projects";
import { useChatStore } from "@/stores/chat";
import { useAppStore } from "@/stores/app";
import MarkdownRenderer from "./MarkdownRenderer.vue";
import ThinkingBlock from "./ThinkingBlock.vue";
import ToolCallGroup, { type ToolDisplayItem } from "./ToolCallGroup.vue";
import ApprovalCard from "./ApprovalCard.vue";
import TranscriptSearch from "./TranscriptSearch.vue";
import EmptyHero from "./EmptyHero.vue";
import ComposerShell from "@/components/composer/ComposerShell.vue";
import type {
  ApprovalDecision,
  AttachmentRef,
  Message,
  PermissionMode,
  SkillInfo,
} from "@/types/api";

const props = defineProps<{
  skills?: SkillInfo[];
  workspaceFiles?: string[];
}>();

const sessionsStore = useSessionsStore();
const projectsStore = useProjectsStore();
const chatStore = useChatStore();
const appStore = useAppStore();

const scrollParentRef = ref<HTMLElement | null>(null);
const composerRef = ref<InstanceType<typeof ComposerShell> | null>(null);
const editingTitle = ref(false);
const titleDraft = ref("");

const currentSession = computed(() => sessionsStore.activeSession);
const currentProject = computed(() => {
  const pid = currentSession.value?.projectId;
  return pid
    ? projectsStore.projects.find((p) => p.id === pid) ?? null
    : projectsStore.activeProject;
});

const visibleMessages = computed(() =>
  chatStore.messages.filter((m) => m.role !== "tool")
);

const searchMatchCount = computed(() => {
  const q = chatStore.searchQuery.trim().toLowerCase();
  if (!q) return 0;
  return visibleMessages.value.filter((m) =>
    messagePlainText(m).toLowerCase().includes(q)
  ).length;
});

const virtualizer = useVirtualizer(
  computed(() => ({
    count: visibleMessages.value.length,
    getScrollElement: () => scrollParentRef.value,
    estimateSize: () => 140,
    overscan: 6,
  }))
);

function messagePlainText(msg: Message): string {
  return msg.content
    .filter((b): b is { type: "text"; text: string } => b.type === "text")
    .map((b) => b.text)
    .join("\n");
}

function messageThinking(msg: Message): string {
  if (msg.reasoningText) return msg.reasoningText;
  return msg.content
    .filter((b): b is { type: "thinking"; text: string } => b.type === "thinking")
    .map((b) => b.text)
    .join("\n");
}

function messageTools(msg: Message): ToolDisplayItem[] {
  const execs = chatStore.toolExecutions.filter((t) => t.messageId === msg.id);
  if (execs.length > 0) {
    return execs.map((e) => ({
      id: e.id,
      source: e.source,
      serverName: e.serverName,
      toolName: e.toolName,
      argsPreview: e.argumentsJson.slice(0, 140),
      status: e.status,
      outputPreview: e.resultText,
      diffPatch: e.diffPatch,
      durationMs:
        e.startedAt && e.finishedAt
          ? Math.max(0, e.finishedAt - e.startedAt)
          : undefined,
    }));
  }
  return msg.content
    .filter((b) => b.type === "tool_use")
    .map((b) => {
      if (b.type !== "tool_use") {
        throw new Error("unreachable");
      }
      return {
        id: b.toolExecId,
        source: b.source,
        serverName: b.serverName,
        toolName: b.toolName,
        argsPreview: JSON.stringify(b.arguments).slice(0, 140),
        status: "succeeded" as const,
      };
    });
}

const liveToolDisplay = computed<ToolDisplayItem[]>(() =>
  chatStore.liveTools.map((t) => ({
    id: t.toolExecId,
    source: t.source,
    serverName: t.serverName,
    toolName: t.toolName,
    argsPreview: t.argsPreview,
    status: t.status,
    outputPreview: t.outputStream || t.resultPreview,
    diffPatch: t.diffPatch,
    durationMs: t.durationMs,
  }))
);

function startEditTitle() {
  if (!currentSession.value) return;
  titleDraft.value = currentSession.value.title;
  editingTitle.value = true;
}

async function commitTitle() {
  editingTitle.value = false;
  if (!currentSession.value || !titleDraft.value.trim()) return;
  if (titleDraft.value.trim() !== currentSession.value.title) {
    await sessionsStore.updateSession(currentSession.value.id, {
      title: titleDraft.value.trim(),
    });
  }
}

async function handleSend(payload: {
  prompt: string;
  attachments: AttachmentRef[];
  activatedSkills: string[];
}) {
  let sessionId = sessionsStore.activeSessionId;
  if (!sessionId) {
    const created = await sessionsStore.createSession({
      projectId: projectsStore.activeProjectId,
    });
    sessionId = created.id;
  }

  try {
    await chatStore.sendPrompt({
      sessionId,
      prompt: payload.prompt,
      attachments: payload.attachments,
      activatedSkills: payload.activatedSkills,
      modelId: currentSession.value?.modelId,
      permissionMode: currentSession.value?.permissionMode,
    });
    scrollToBottom();
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "发送失败",
      "error"
    );
  }
}

async function handleModelChange(modelId: string) {
  if (!currentSession.value) return;
  await sessionsStore.updateSession(currentSession.value.id, { modelId });
}

async function handlePermissionChange(permissionMode: PermissionMode) {
  if (!currentSession.value) return;
  await sessionsStore.updateSession(currentSession.value.id, { permissionMode });
}

async function handleFork(fromMsgId?: string) {
  if (!currentSession.value) return;
  const branch = await sessionsStore.branchSession(
    currentSession.value.id,
    fromMsgId
  );
  await chatStore.loadSession(branch.id);
  appStore.showToast(`已创建分支会话「${branch.title}」`, "success");
}

async function handleCompact() {
  if (!currentSession.value) return;
  await chatStore.compactCurrentSession(currentSession.value.id);
  appStore.showToast("已完成上下文摘要压缩", "success");
}

async function handleApproval(approvalId: string, decision: ApprovalDecision) {
  await chatStore.submitApproval(approvalId, decision);
}

function scrollToBottom() {
  void nextTick(() => {
    const el = scrollParentRef.value;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  });
}

watch(
  () => [
    visibleMessages.value.length,
    chatStore.streamingText.length,
    chatStore.liveTools.length,
    chatStore.pendingApprovals.length,
  ],
  () => {
    const el = scrollParentRef.value;
    if (!el) return;
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 180;
    if (nearBottom) {
      scrollToBottom();
    }
  }
);
</script>

<template>
  <section
    class="flex-1 flex flex-col min-w-0 h-full"
    style="background: var(--ds-bg-primary)"
  >
    <!-- Session header -->
    <div
      class="h-11 shrink-0 px-4 border-b flex items-center justify-between gap-3"
      style="border-color: var(--ds-border-default)"
    >
      <div class="flex items-center gap-2 min-w-0">
        <input
          v-if="editingTitle"
          v-model="titleDraft"
          class="px-2 py-0.5 rounded text-sm font-medium border bg-transparent"
          style="
            border-color: var(--ds-border-strong);
            color: var(--ds-text-primary);
          "
          autofocus
          @blur="commitTitle"
          @keydown.enter="commitTitle"
          @keydown.esc="editingTitle = false"
        />
        <button
          v-else
          type="button"
          class="text-sm font-medium truncate hover:underline text-left"
          style="color: var(--ds-text-primary)"
          @click="startEditTitle"
        >
          {{ currentSession?.title ?? "新会话" }}
        </button>

        <span
          v-if="currentProject"
          class="text-[11px] px-2 py-0.5 rounded-full font-mono shrink-0 border"
          style="
            background: var(--ds-bg-secondary);
            border-color: var(--ds-border-default);
            color: var(--ds-text-secondary);
          "
        >
          {{ currentProject.name }}
        </span>

        <span
          v-if="currentSession?.parentSessionId"
          class="inline-flex items-center gap-1 text-[11px] px-1.5 py-0.5 rounded"
          style="
            background: var(--ds-bg-tertiary);
            color: var(--ds-purple);
          "
        >
          <GitBranch class="w-3 h-3" />
          <span>分支</span>
        </span>
      </div>

      <div class="flex items-center gap-1 shrink-0">
        <button
          v-if="currentSession"
          type="button"
          class="gda-btn gda-btn-subtle gda-btn-icon"
          title="从当前会话创建分支"
          aria-label="从当前会话创建分支"
          @click="handleFork()"
        >
          <GitBranch class="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-subtle gda-btn-icon"
          :class="{ 'is-active': chatStore.searchOpen }"
          title="在会话中搜索 (Ctrl+F)"
          aria-label="在会话中搜索"
          @click="chatStore.searchOpen = !chatStore.searchOpen"
        >
          <Search class="w-3.5 h-3.5" />
        </button>
      </div>
    </div>

    <!-- Transcript search bar -->
    <TranscriptSearch
      :open="chatStore.searchOpen"
      :model-value="chatStore.searchQuery"
      :match-count="searchMatchCount"
      @update:model-value="chatStore.searchQuery = $event"
      @close="
        chatStore.searchOpen = false;
        chatStore.searchQuery = '';
      "
    />

    <!-- Message list or EmptyHero -->
    <EmptyHero
      v-if="
        visibleMessages.length === 0 &&
        !chatStore.activeRunId &&
        !chatStore.streamingText
      "
      :project-name="currentProject?.name"
      :engine-hint="currentProject?.engineHint"
      @pick-prompt="composerRef?.setPromptText($event)"
    />

    <div
      v-else
      ref="scrollParentRef"
      class="flex-1 overflow-y-auto px-4 py-5"
    >
      <div class="max-w-3xl mx-auto">
        <!-- Virtualized persisted messages -->
        <div
          :style="{
            height: `${virtualizer.getTotalSize()}px`,
            width: '100%',
            position: 'relative',
          }"
        >
          <div
            v-for="vRow in virtualizer.getVirtualItems()"
            :key="visibleMessages[vRow.index].id"
            :ref="
              (el) => {
                if (el) virtualizer.measureElement(el as HTMLElement);
              }
            "
            :data-index="vRow.index"
            :style="{
              position: 'absolute',
              top: 0,
              left: 0,
              width: '100%',
              transform: `translateY(${vRow.start}px)`,
            }"
            class="pb-4"
          >
            <template
              v-for="msg in [visibleMessages[vRow.index]]"
              :key="msg.id"
            >
              <!-- Summary message -->
              <div
                v-if="msg.role === 'summary'"
                class="rounded-xl border px-3.5 py-2.5 text-xs"
                style="
                  background: var(--ds-bg-secondary);
                  border-color: var(--ds-border-strong);
                  color: var(--ds-text-secondary);
                "
              >
                <div
                  class="font-semibold mb-1"
                  style="color: var(--ds-purple)"
                >
                  上下文压缩摘要
                </div>
                <div class="whitespace-pre-wrap selectable">
                  {{ messagePlainText(msg) }}
                </div>
              </div>

              <!-- User message -->
              <div
                v-else-if="msg.role === 'user'"
                class="group flex justify-end"
              >
                <div class="max-w-[85%] space-y-1">
                  <div
                    class="rounded-2xl px-4 py-2.5 text-sm selectable whitespace-pre-wrap"
                    style="
                      background: var(--ds-bg-tertiary);
                      color: var(--ds-text-primary);
                    "
                  >
                    {{ messagePlainText(msg) }}
                  </div>
                  <div
                    class="flex items-center justify-end gap-2 opacity-0 group-hover:opacity-100 transition-opacity px-1"
                  >
                    <button
                      type="button"
                      class="text-[11px] inline-flex items-center gap-1"
                      style="color: var(--ds-text-muted)"
                      @click="handleFork(msg.id)"
                    >
                      <GitBranch class="w-3 h-3" />
                      <span>从此消息分支</span>
                    </button>
                  </div>
                </div>
              </div>

              <!-- Assistant message -->
              <div v-else class="group flex gap-3 items-start">
                <div
                  class="w-6 h-6 rounded-full shrink-0 mt-0.5 flex items-center justify-center border"
                  style="
                    background: var(--ds-bg-secondary);
                    border-color: var(--ds-border-default);
                  "
                >
                  <Sparkles
                    class="w-3.5 h-3.5"
                    style="color: var(--ds-success)"
                  />
                </div>
                <div class="flex-1 min-w-0">
                  <ThinkingBlock
                    v-if="messageThinking(msg)"
                    :text="messageThinking(msg)"
                  />
                  <ToolCallGroup
                    v-if="messageTools(msg).length > 0"
                    :items="messageTools(msg)"
                  />
                  <MarkdownRenderer
                    v-if="messagePlainText(msg)"
                    :source="messagePlainText(msg)"
                    :highlight-query="chatStore.searchQuery"
                  />
                  <div
                    class="mt-1.5 flex items-center gap-3 opacity-0 group-hover:opacity-100 transition-opacity"
                  >
                    <button
                      type="button"
                      class="text-[11px] inline-flex items-center gap-1"
                      style="color: var(--ds-text-muted)"
                      @click="handleFork(msg.id)"
                    >
                      <GitBranch class="w-3 h-3" />
                      <span>从此分支</span>
                    </button>
                    <span
                      v-if="msg.usage"
                      class="text-[11px] font-mono"
                      style="color: var(--ds-text-muted)"
                    >
                      {{ msg.usage.promptTokens + msg.usage.completionTokens }}
                      tok
                    </span>
                  </div>
                </div>
              </div>
            </template>
          </div>
        </div>

        <!-- Live streaming assistant turn -->
        <div
          v-if="
            chatStore.activeRunId ||
            chatStore.streamingThinking ||
            chatStore.streamingText ||
            liveToolDisplay.length > 0
          "
          class="flex gap-3 items-start pt-2 pb-4"
        >
          <div
            class="w-6 h-6 rounded-full shrink-0 mt-0.5 flex items-center justify-center border"
            style="
              background: var(--ds-bg-secondary);
              border-color: var(--ds-border-default);
            "
          >
            <Sparkles
              class="w-3.5 h-3.5 gda-pulse"
              style="color: var(--ds-purple)"
            />
          </div>
          <div class="flex-1 min-w-0">
            <ThinkingBlock
              v-if="chatStore.streamingThinking"
              :text="chatStore.streamingThinking"
              :streaming="Boolean(chatStore.activeRunId)"
            />
            <ToolCallGroup
              v-if="liveToolDisplay.length > 0"
              :items="liveToolDisplay"
              live
            />
            <ApprovalCard
              v-for="ap in chatStore.pendingApprovals"
              :key="ap.approvalId"
              :item="ap"
              @decide="handleApproval"
            />
            <MarkdownRenderer
              v-if="chatStore.streamingText"
              :source="chatStore.streamingText"
              :highlight-query="chatStore.searchQuery"
            />
            <div
              v-else-if="
                chatStore.activeRunId &&
                !chatStore.streamingThinking &&
                liveToolDisplay.length === 0
              "
              class="text-xs py-1"
              style="color: var(--ds-text-muted)"
            >
              正在连接模型并生成响应...
            </div>
          </div>
        </div>

        <!-- Error banner -->
        <div
          v-if="chatStore.lastRunError"
          class="my-3 p-3 rounded-xl border flex items-start gap-2.5 text-xs"
          style="
            background: color-mix(in oklab, var(--ds-error) 10%, transparent);
            border-color: var(--ds-error);
            color: var(--ds-error);
          "
        >
          <AlertCircle class="w-4 h-4 shrink-0 mt-0.5" />
          <div class="selectable break-all">{{ chatStore.lastRunError }}</div>
        </div>
      </div>
    </div>

    <!-- Bottom floating Composer -->
    <ComposerShell
      ref="composerRef"
      :running="Boolean(chatStore.activeRunId)"
      :model-id="currentSession?.modelId"
      :permission-mode="currentSession?.permissionMode ?? 'ask'"
      :context-used="currentSession?.contextTokensUsed ?? 0"
      :context-max="currentSession?.contextTokensMax ?? 128000"
      :skills="props.skills"
      :workspace-files="props.workspaceFiles"
      @send="handleSend"
      @stop="chatStore.cancelActiveRun()"
      @compact="handleCompact"
      @update:model-id="handleModelChange"
      @update:permission-mode="handlePermissionChange"
    />
  </section>
</template>

<style scoped>
.hdr-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: var(--radius-2xs);
  border: none;
  background: transparent;
  color: var(--ds-text-secondary);
}

.hdr-btn:hover,
.hdr-btn.active {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}
</style>
