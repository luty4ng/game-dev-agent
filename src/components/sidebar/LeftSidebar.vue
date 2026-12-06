<script setup lang="ts">
import { computed, ref } from "vue";
import {
  Archive,
  CheckSquare,
  ChevronRight,
  FolderPlus,
  Gamepad2,
  GitBranch,
  Pin,
  Plug,
  Plus,
  Search,
  Settings,
  Trash2,
} from "lucide-vue-next";
import { useProjectsStore } from "@/stores/projects";
import { useSessionsStore } from "@/stores/sessions";
import { useChatStore } from "@/stores/chat";
import { useAppStore } from "@/stores/app";
import { pickDirectoryNative } from "@/api/bootstrap";
import type { EngineHint, Session } from "@/types/api";

defineProps<{
  mcpActiveCount?: number;
}>();

const projectsStore = useProjectsStore();
const sessionsStore = useSessionsStore();
const chatStore = useChatStore();
const appStore = useAppStore();

const collapsedProjects = ref<Set<string>>(new Set());
let searchTimer: number | null = null;

const standaloneSessions = computed(() =>
  sessionsStore.sessions.filter((s) => !s.projectId)
);

function sessionsForProject(projectId: string): Session[] {
  return sessionsStore.sessions.filter((s) => s.projectId === projectId);
}

function toggleProjectCollapse(id: string) {
  const next = new Set(collapsedProjects.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  collapsedProjects.value = next;
}

function engineBadge(hint: EngineHint): string {
  switch (hint) {
    case "unity":
      return "Unity";
    case "unreal":
      return "UE";
    case "godot":
      return "Godot";
    case "web":
      return "Web";
    default:
      return "Repo";
  }
}

async function handleNewChat(projectId?: string | null) {
  const created = await sessionsStore.createSession({
    projectId: projectId ?? projectsStore.activeProjectId ?? null,
  });
  await chatStore.loadSession(created.id);
}

async function handleSelectSession(session: Session) {
  if (sessionsStore.batchMode) {
    sessionsStore.toggleBatchSelect(session.id);
    return;
  }
  sessionsStore.activeSessionId = session.id;
  if (session.projectId) {
    projectsStore.activeProjectId = session.projectId;
  }
  await chatStore.loadSession(session.id);
}

async function handleAddProject() {
  const picked = await pickDirectoryNative();
  if (!picked) return;
  try {
    const proj = await projectsStore.addProject(picked);
    appStore.showToast(
      `已添加工程「${proj.name}」(${engineBadge(proj.engineHint)})`,
      "success"
    );
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "添加工程失败",
      "error"
    );
  }
}

function onSearchInput(val: string) {
  sessionsStore.searchQuery = val;
  if (searchTimer !== null) window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    void sessionsStore.fetchSessions();
  }, 220);
}

async function handleQuickBranch(e: MouseEvent, id: string) {
  e.stopPropagation();
  const branch = await sessionsStore.branchSession(id);
  await chatStore.loadSession(branch.id);
}

async function handleQuickPin(e: MouseEvent, s: Session) {
  e.stopPropagation();
  await sessionsStore.updateSession(s.id, { pinned: !s.pinned });
}

async function handleQuickArchive(e: MouseEvent, s: Session) {
  e.stopPropagation();
  await sessionsStore.updateSession(s.id, { archived: !s.archived });
}

async function handleQuickDelete(e: MouseEvent, id: string) {
  e.stopPropagation();
  await sessionsStore.deleteSession(id);
  if (sessionsStore.activeSessionId) {
    await chatStore.loadSession(sessionsStore.activeSessionId);
  } else {
    chatStore.messages = [];
  }
}
</script>

<template>
  <aside
    class="h-full flex flex-col shrink-0 border-r select-none"
    style="
      background: var(--ds-bg-sidebar);
      border-color: var(--ds-border-default);
    "
  >
    <!-- Top actions -->
    <div
      class="p-2.5 space-y-2 border-b"
      style="border-color: var(--ds-border-default)"
    >
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="gda-btn gda-btn-secondary gda-btn-sm flex-1 min-w-0"
          @click="handleNewChat(null)"
        >
          <Plus class="w-3.5 h-3.5 shrink-0" />
          <span class="truncate">新建对话</span>
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-icon"
          title="添加游戏工程目录"
          aria-label="添加游戏工程目录"
          @click="handleAddProject"
        >
          <FolderPlus class="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-icon"
          :style="
            sessionsStore.batchMode
              ? {
                  background: 'var(--ds-bg-active)',
                  color: 'var(--ds-text-primary)',
                }
              : undefined
          "
          title="批量管理会话"
          aria-label="批量管理会话"
          @click="
            sessionsStore.batchMode = !sessionsStore.batchMode;
            sessionsStore.selectedIds.clear();
          "
        >
          <CheckSquare class="w-3.5 h-3.5" />
        </button>
      </div>

      <!-- Search box -->
      <div class="relative">
        <Search
          class="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none"
          style="color: var(--ds-text-muted)"
        />
        <input
          :value="sessionsStore.searchQuery"
          type="text"
          placeholder="搜索会话..."
          class="gda-input !h-[30px] !pl-8"
          @input="onSearchInput(($event.target as HTMLInputElement).value)"
        />
      </div>

      <!-- Collapsible batch action bar -->
      <div class="gda-collapse" :class="{ 'is-open': sessionsStore.batchMode }">
        <div class="gda-collapse-inner">
          <div
            class="flex items-center justify-between px-2.5 py-1.5 rounded-md text-xs"
            style="background: var(--ds-bg-tertiary)"
          >
            <span class="tabular-nums" style="color: var(--ds-text-secondary)">
              已选 {{ sessionsStore.selectedIds.size }} 项
            </span>
            <button
              type="button"
              class="inline-flex items-center gap-1 text-xs font-medium"
              style="color: var(--ds-error)"
              :disabled="sessionsStore.selectedIds.size === 0"
              @click="sessionsStore.deleteSelectedBatch()"
            >
              <Trash2 class="w-3 h-3 shrink-0" />
              <span>删除</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Scrollable project tree & sessions -->
    <div class="flex-1 overflow-y-auto px-2 py-2.5 space-y-3">
      <!-- Empty hint when no projects & no sessions -->
      <div
        v-if="
          projectsStore.projects.length === 0 &&
          standaloneSessions.length === 0
        "
        class="px-3 py-6 text-center space-y-2"
      >
        <p class="text-xs leading-relaxed" style="color: var(--ds-text-muted)">
          添加本地游戏工程目录，
          <br />
          或新建对话开始开发。
        </p>
        <button
          type="button"
          class="gda-btn gda-btn-ghost gda-btn-sm"
          @click="handleAddProject"
        >
          <FolderPlus class="w-3.5 h-3.5 shrink-0" />
          <span>添加工程目录</span>
        </button>
      </div>

      <!-- Projects -->
      <div
        v-for="proj in projectsStore.projects"
        :key="proj.id"
        class="space-y-0.5"
      >
        <div
          class="project-row group"
          :class="{ 'is-active': projectsStore.activeProjectId === proj.id }"
          @click="
            projectsStore.activeProjectId = proj.id;
            toggleProjectCollapse(proj.id);
          "
        >
          <ChevronRight
            class="w-3.5 h-3.5 shrink-0 transition-transform duration-150"
            :class="{ 'rotate-90': !collapsedProjects.has(proj.id) }"
            style="color: var(--ds-text-muted)"
          />
          <Gamepad2
            class="w-3.5 h-3.5 shrink-0"
            style="color: var(--ds-success)"
          />
          <span class="truncate font-medium flex-1 min-w-0">
            {{ proj.name }}
          </span>
          <span class="gda-badge gda-badge-mono !h-[18px] !px-1.5">
            {{ engineBadge(proj.engineHint) }}
          </span>
          <button
            type="button"
            class="row-action-btn opacity-0 group-hover:opacity-100"
            title="在此工程新建会话"
            @click.stop="handleNewChat(proj.id)"
          >
            <Plus class="w-3.5 h-3.5" />
          </button>
        </div>

        <div
          class="gda-collapse"
          :class="{ 'is-open': !collapsedProjects.has(proj.id) }"
        >
          <div class="gda-collapse-inner pl-3 space-y-0.5 pt-0.5">
            <div
              v-for="s in sessionsForProject(proj.id)"
              :key="s.id"
              class="session-row group"
              :class="{ active: sessionsStore.activeSessionId === s.id }"
              @click="handleSelectSession(s)"
            >
              <input
                v-if="sessionsStore.batchMode"
                type="checkbox"
                class="shrink-0"
                :checked="sessionsStore.selectedIds.has(s.id)"
                @click.stop="sessionsStore.toggleBatchSelect(s.id)"
              />
              <span
                v-if="s.status === 'running'"
                class="w-1.5 h-1.5 rounded-full shrink-0 gda-pulse"
                style="background: var(--ds-success)"
              />
              <span
                v-else-if="s.status === 'awaiting_approval'"
                class="w-1.5 h-1.5 rounded-full shrink-0 gda-pulse"
                style="background: var(--ds-warning)"
              />
              <GitBranch
                v-if="s.parentSessionId"
                class="w-3 h-3 shrink-0"
                style="color: var(--ds-purple)"
              />
              <Pin
                v-if="s.pinned"
                class="w-3 h-3 shrink-0"
                style="color: var(--ds-text-muted)"
              />
              <span class="truncate flex-1 min-w-0">{{ s.title }}</span>
              <div class="session-actions">
                <button
                  type="button"
                  class="row-action-btn"
                  title="置顶"
                  @click="handleQuickPin($event, s)"
                >
                  <Pin class="w-3 h-3" />
                </button>
                <button
                  type="button"
                  class="row-action-btn"
                  title="创建分支"
                  @click="handleQuickBranch($event, s.id)"
                >
                  <GitBranch class="w-3 h-3" />
                </button>
                <button
                  type="button"
                  class="row-action-btn"
                  title="归档"
                  @click="handleQuickArchive($event, s)"
                >
                  <Archive class="w-3 h-3" />
                </button>
                <button
                  type="button"
                  class="row-action-btn"
                  style="color: var(--ds-error)"
                  title="删除"
                  @click="handleQuickDelete($event, s.id)"
                >
                  <Trash2 class="w-3 h-3" />
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- Standalone sessions -->
      <div v-if="standaloneSessions.length > 0" class="space-y-0.5">
        <div
          class="px-2 py-1 text-[11px] font-semibold uppercase tracking-wider"
          style="color: var(--ds-text-muted)"
        >
          临时会话
        </div>
        <div
          v-for="s in standaloneSessions"
          :key="s.id"
          class="session-row group"
          :class="{ active: sessionsStore.activeSessionId === s.id }"
          @click="handleSelectSession(s)"
        >
          <input
            v-if="sessionsStore.batchMode"
            type="checkbox"
            class="shrink-0"
            :checked="sessionsStore.selectedIds.has(s.id)"
            @click.stop="sessionsStore.toggleBatchSelect(s.id)"
          />
          <span
            v-if="s.status === 'running'"
            class="w-1.5 h-1.5 rounded-full shrink-0 gda-pulse"
            style="background: var(--ds-success)"
          />
          <span
            v-else-if="s.status === 'awaiting_approval'"
            class="w-1.5 h-1.5 rounded-full shrink-0 gda-pulse"
            style="background: var(--ds-warning)"
          />
          <GitBranch
            v-if="s.parentSessionId"
            class="w-3 h-3 shrink-0"
            style="color: var(--ds-purple)"
          />
          <span class="truncate flex-1 min-w-0">{{ s.title }}</span>
          <div class="session-actions">
            <button
              type="button"
              class="row-action-btn"
              title="创建分支"
              @click="handleQuickBranch($event, s.id)"
            >
              <GitBranch class="w-3 h-3" />
            </button>
            <button
              type="button"
              class="row-action-btn"
              title="归档"
              @click="handleQuickArchive($event, s)"
            >
              <Archive class="w-3 h-3" />
            </button>
            <button
              type="button"
              class="row-action-btn"
              style="color: var(--ds-error)"
              title="删除"
              @click="handleQuickDelete($event, s.id)"
            >
              <Trash2 class="w-3 h-3" />
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Bottom status bar -->
    <div
      class="h-9 px-2.5 border-t flex items-center justify-between gap-2 text-[11px] shrink-0"
      style="
        border-color: var(--ds-border-default);
        color: var(--ds-text-muted);
      "
    >
      <button
        type="button"
        class="status-pill"
        title="查看存储与缓存状态"
        @click="appStore.openSettings('system')"
      >
        <span
          class="w-1.5 h-1.5 rounded-full shrink-0"
          :style="{
            background:
              appStore.health?.runtime.mode === 'redis_connected'
                ? 'var(--ds-success)'
                : 'var(--ds-warning)',
          }"
        />
        <span>
          {{
            appStore.health?.runtime.mode === "redis_connected"
              ? "缓存已连"
              : "内存模式"
          }}
        </span>
      </button>

      <button
        type="button"
        class="status-pill"
        title="管理扩展与游戏引擎服务"
        @click="appStore.openSettings('mcp')"
      >
        <Plug class="w-3 h-3 shrink-0" />
        <span class="tabular-nums">扩展 {{ mcpActiveCount ?? 0 }}</span>
      </button>

      <button
        type="button"
        class="gda-btn gda-btn-subtle gda-btn-icon !w-6 !h-6"
        title="设置 (Ctrl+,)"
        aria-label="打开设置"
        @click="appStore.openSettings('appearance')"
      >
        <Settings class="w-3.5 h-3.5" />
      </button>
    </div>
  </aside>
</template>

<style scoped>
.project-row {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 8px;
  border-radius: var(--radius-2xs);
  font-size: var(--text-xs);
  color: var(--ds-text-primary);
  cursor: pointer;
  transition: background-color 140ms var(--ease-out-expo);
}

.project-row:hover,
.project-row.is-active {
  background: var(--ds-bg-hover);
}

.session-row {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  padding: 0 8px;
  border-radius: var(--radius-2xs);
  font-size: var(--text-xs);
  color: var(--ds-text-secondary);
  cursor: pointer;
  transition:
    background-color 140ms var(--ease-out-expo),
    color 140ms var(--ease-out-expo);
}

.session-row:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.session-row.active {
  background: var(--ds-bg-active);
  color: var(--ds-text-primary);
  font-weight: 500;
}

.session-actions {
  position: absolute;
  right: 4px;
  top: 50%;
  transform: translateY(-50%);
  display: flex;
  align-items: center;
  gap: 2px;
  padding-left: 14px;
  opacity: 0;
  pointer-events: none;
  background: linear-gradient(90deg, transparent 0%, var(--ds-bg-sidebar) 30%);
  transition: opacity 140ms var(--ease-out-expo);
}

.session-row.active .session-actions {
  background: linear-gradient(90deg, transparent 0%, var(--ds-bg-tertiary) 30%);
}

.session-row:hover .session-actions {
  opacity: 1;
  pointer-events: auto;
}

.row-action-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: var(--radius-3xs);
  border: none;
  background: transparent;
  color: var(--ds-text-muted);
  transition:
    background-color 120ms var(--ease-out-expo),
    color 120ms var(--ease-out-expo);
}

.row-action-btn:hover {
  background: var(--ds-bg-active);
  color: var(--ds-text-primary);
}

.status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 6px;
  border-radius: var(--radius-3xs);
  border: none;
  background: transparent;
  color: var(--ds-text-muted);
  white-space: nowrap;
  transition:
    background-color 120ms var(--ease-out-expo),
    color 120ms var(--ease-out-expo);
}

.status-pill:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}
</style>
