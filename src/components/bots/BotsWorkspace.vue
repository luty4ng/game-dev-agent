<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import {
  Bell,
  BellOff,
  Bot,
  CheckCircle2,
  Clock,
  ExternalLink,
  FileText,
  Inbox,
  Play,
  Plus,
  Send,
  Settings2,
  Trash2,
  Workflow,
  Zap,
} from "lucide-vue-next";
import { useBotsStore } from "@/stores/bots";
import { useProjectsStore } from "@/stores/projects";
import { useProvidersStore } from "@/stores/providers";
import { useWorkflowsStore } from "@/stores/workflows";
import { useSessionsStore } from "@/stores/sessions";
import { useChatStore } from "@/stores/chat";
import { useAppStore } from "@/stores/app";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";
import type { PermissionMode } from "@/types/api";
import type { BotItem, BotItemStatus, BotTriggerKind } from "@/types/v2";

const botsStore = useBotsStore();
const projectsStore = useProjectsStore();
const providersStore = useProvidersStore();
const workflowsStore = useWorkflowsStore();
const sessionsStore = useSessionsStore();
const chatStore = useChatStore();
const appStore = useAppStore();

type BotSubTab = "items" | "home" | "triggers" | "settings";

const showGlobalInbox = ref(false);
const showCreatePanel = ref(false);
const activeSubTab = ref<BotSubTab>("items");
const statusFilter = ref<"all" | BotItemStatus>("all");

// Create Bot form
const newBotName = ref("");
const newBotAvatar = ref("守");
const newBotRole = ref("");
const newBotProjectId = ref<string>("");
const newBotModelId = ref<string>("");
const newBotPerm = ref<PermissionMode>("ask");
const newBotSoul = ref("");

// New item form
const newItemTitle = ref("");
const newItemDesc = ref("");
const newItemDone = ref("");
const wakeOnCreate = ref(true);

// Reply box per item
const replyDrafts = ref<Record<string, string>>({});

// Home files editors
const soulDraft = ref("");
const memoryDraft = ref("");
const quickMemLine = ref("");
const savingHome = ref(false);

// Trigger form
const trigKind = ref<BotTriggerKind>("cron");
const trigLabel = ref("");
const trigExpr = ref("every:60m");
const trigPrompt = ref("");
const trigWorkflowId = ref("");

const BOT_TEMPLATES = [
  {
    name: "构建守护 Bot",
    avatar: "构",
    role: "编译与构建巡检",
    soul: "# 构建守护 Bot\n\n你是游戏工程的构建守护助手，负责检查 Unity / UE / Rust 编译报错与警告，定位具体文件和行号，并给出最小修复方案。\n\n## 绝对禁区\n- 未经主人确认，不得回滚未提交代码或删除构建脚本。",
  },
  {
    name: "资产规范审查 Bot",
    avatar: "资",
    role: "美术与 Prefab 合规审查",
    soul: "# 资产规范审查 Bot\n\n你负责巡检游戏工程中的贴图尺寸、命名规范、场景引用完整性与大体积资源预警，定期产出简明整改清单。",
  },
  {
    name: "数值与配置巡检 Bot",
    avatar: "数",
    role: "策划表与平衡回归",
    soul: "# 数值与配置巡检 Bot\n\n你负责检查策划配置表（CSV / JSON / ScriptableObject）中的越界数值、缺失字段与异常倍率变化。",
  },
  {
    name: "自定义常驻 Bot",
    avatar: "助",
    role: "通用游戏研发助手",
    soul: "",
  },
];

const STATUS_META: Record<BotItemStatus, { label: string; color: string }> = {
  needs_you: { label: "需你处理", color: "var(--ds-warning)" },
  working: { label: "执行中", color: "var(--ds-purple)" },
  planned: { label: "待规划", color: "var(--ds-text-secondary)" },
  waiting: { label: "等待中", color: "var(--ds-text-muted)" },
  done: { label: "已完成", color: "var(--ds-success)" },
  canceled: { label: "已取消", color: "var(--ds-text-muted)" },
};

watch(
  () => botsStore.homeFiles,
  (hf) => {
    soulDraft.value = hf?.soulMarkdown ?? "";
    memoryDraft.value = hf?.memoryMarkdown ?? "";
  },
  { immediate: true }
);

const visibleItems = computed(() => {
  const base = showGlobalInbox.value
    ? botsStore.items.filter((i) => i.status === "needs_you")
    : botsStore.items.filter((i) => i.botId === botsStore.activeBotId);
  if (showGlobalInbox.value || statusFilter.value === "all") return base;
  return base.filter((i) => i.status === statusFilter.value);
});

function countNeedsYouForBot(botId: string): number {
  return botsStore.items.filter(
    (i) => i.botId === botId && i.status === "needs_you"
  ).length;
}

function botNameById(botId: string): string {
  return botsStore.bots.find((b) => b.id === botId)?.name ?? "Bot";
}

function applyTemplate(tpl: (typeof BOT_TEMPLATES)[number]) {
  newBotName.value = tpl.name;
  newBotAvatar.value = tpl.avatar;
  newBotRole.value = tpl.role;
  newBotSoul.value = tpl.soul;
}

async function handleCreateBot() {
  if (!newBotName.value.trim()) return;
  try {
    await botsStore.createBot({
      name: newBotName.value.trim(),
      avatar: newBotAvatar.value.trim() || "B",
      roleTag: newBotRole.value.trim(),
      projectId: newBotProjectId.value || null,
      modelId: newBotModelId.value || null,
      permissionMode: newBotPerm.value,
      soulMarkdown: newBotSoul.value.trim() || undefined,
    });
    showCreatePanel.value = false;
    showGlobalInbox.value = false;
    newBotName.value = "";
    newBotSoul.value = "";
    appStore.showToast("已创建智能 Bot", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "创建失败", "error");
  }
}

async function handleCreateItem() {
  if (!botsStore.activeBot || !newItemTitle.value.trim()) return;
  try {
    await botsStore.createItem(botsStore.activeBot.id, {
      title: newItemTitle.value.trim(),
      description: newItemDesc.value.trim(),
      doneMeans: newItemDone.value.trim(),
      status: wakeOnCreate.value ? "working" : "planned",
      wakeImmediately: wakeOnCreate.value,
    });
    newItemTitle.value = "";
    newItemDesc.value = "";
    newItemDone.value = "";
    appStore.showToast(
      wakeOnCreate.value ? "任务已派发并唤醒 Bot 执行" : "任务已加入待办队列",
      "success"
    );
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "派发失败", "error");
  }
}

async function handleRespond(item: BotItem, text: string) {
  if (!text.trim()) return;
  try {
    await botsStore.respondItem(item.id, text.trim());
    replyDrafts.value[item.id] = "";
    appStore.showToast("已回复并继续唤醒 Bot", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "回复失败", "error");
  }
}

async function openItemSession(sessionId?: string | null) {
  if (!sessionId) return;
  await sessionsStore.fetchSessions();
  sessionsStore.activeSessionId = sessionId;
  await chatStore.loadSession(sessionId);
  appStore.setActiveModule("chat");
}

async function handleSaveHome() {
  if (!botsStore.activeBot || !botsStore.homeFiles) return;
  savingHome.value = true;
  try {
    await botsStore.saveHomeFiles(botsStore.activeBot.id, {
      soulMarkdown: soulDraft.value,
      memoryMarkdown: memoryDraft.value,
      homeDir: botsStore.homeFiles.homeDir,
    });
    appStore.showToast("SOUL.md 与 MEMORY.md 已保存", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "保存失败", "error");
  } finally {
    savingHome.value = false;
  }
}

async function handleAppendMemory() {
  if (!botsStore.activeBot || !quickMemLine.value.trim()) return;
  try {
    await botsStore.appendMemory(botsStore.activeBot.id, quickMemLine.value.trim());
    quickMemLine.value = "";
    appStore.showToast("已追加至长期记忆", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "写入失败", "error");
  }
}

async function handleCreateTrigger() {
  if (!botsStore.activeBot) return;
  try {
    await botsStore.createTrigger(botsStore.activeBot.id, {
      kind: trigKind.value,
      label: trigLabel.value.trim() || "定时巡检",
      scheduleExpr: trigKind.value === "webhook" ? "" : trigExpr.value.trim(),
      promptTemplate: trigPrompt.value.trim(),
      targetWorkflowId: trigWorkflowId.value || null,
      enabled: true,
    });
    trigLabel.value = "";
    trigPrompt.value = "";
    trigWorkflowId.value = "";
    appStore.showToast("触发器已创建", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "创建触发器失败", "error");
  }
}

async function handleFireTrigger(triggerId: string) {
  if (!botsStore.activeBot) return;
  try {
    const run = await botsStore.wakeBot(botsStore.activeBot.id, { triggerId });
    appStore.showToast(run.summary || "已触发执行", "success");
  } catch (err) {
    appStore.showToast(err instanceof Error ? err.message : "触发失败", "error");
  }
}

function workflowName(id?: string | null): string {
  if (!id) return "";
  return workflowsStore.workflows.find((w) => w.id === id)?.name ?? id;
}

onMounted(() => {
  void botsStore.fetchOverview();
  void workflowsStore.fetchWorkflows();
});
</script>

<template>
  <div class="flex-1 flex min-w-0 h-full overflow-hidden">
    <!-- Left Bot Rail -->
    <aside
      class="w-[252px] shrink-0 h-full border-r flex flex-col"
      style="
        background: var(--ds-bg-sidebar);
        border-color: var(--ds-border-default);
      "
    >
      <div
        class="h-11 px-3 border-b flex items-center justify-between gap-2 shrink-0"
        style="border-color: var(--ds-border-default)"
      >
        <span class="text-xs font-semibold">智能 Bot</span>
        <button
          type="button"
          class="gda-btn gda-btn-primary gda-btn-sm"
          @click="showCreatePanel = true"
        >
          <Plus class="w-3.5 h-3.5 shrink-0" />
          <span>新建</span>
        </button>
      </div>

      <div class="p-2 space-y-1.5 flex-1 overflow-y-auto">
        <!-- Global Needs-You Inbox -->
        <button
          type="button"
          class="bot-list-row"
          :class="{ 'is-active': showGlobalInbox }"
          @click="showGlobalInbox = true; showCreatePanel = false"
        >
          <Inbox class="w-4 h-4 shrink-0" style="color: var(--ds-warning)" />
          <span class="flex-1 truncate text-left font-medium">需你处理收件箱</span>
          <span
            v-if="botsStore.needsYouCount > 0"
            class="gda-badge tabular-nums"
            style="
              background: color-mix(in oklab, var(--ds-warning) 18%, transparent);
              color: var(--ds-warning);
            "
          >
            {{ botsStore.needsYouCount }}
          </span>
        </button>

        <div
          class="px-2 pt-2 pb-1 text-[11px] font-medium"
          style="color: var(--ds-text-muted)"
        >
          已配置 Bot（{{ botsStore.bots.length }}）
        </div>

        <div
          v-if="botsStore.bots.length === 0"
          class="px-2.5 py-6 text-center text-xs leading-relaxed"
          style="color: var(--ds-text-muted)"
        >
          暂无 Bot，点击右上角「新建」挑选游戏研发模板或自定义创建。
        </div>

        <button
          v-for="b in botsStore.bots"
          :key="b.id"
          type="button"
          class="bot-list-row"
          :class="{
            'is-active': !showGlobalInbox && !showCreatePanel && botsStore.activeBotId === b.id,
          }"
          @click="
            showGlobalInbox = false;
            showCreatePanel = false;
            botsStore.loadBotDetails(b.id);
          "
        >
          <span class="bot-avatar">{{ b.avatar }}</span>
          <span class="flex-1 min-w-0 text-left">
            <span class="block text-xs font-medium truncate">{{ b.name }}</span>
            <span
              class="block text-[11px] truncate"
              style="color: var(--ds-text-muted)"
            >
              {{ b.roleTag || "常驻助手" }}
            </span>
          </span>
          <span
            v-if="countNeedsYouForBot(b.id) > 0"
            class="gda-badge tabular-nums"
            style="
              background: color-mix(in oklab, var(--ds-warning) 18%, transparent);
              color: var(--ds-warning);
            "
          >
            {{ countNeedsYouForBot(b.id) }}
          </span>
          <span
            v-else
            class="w-1.5 h-1.5 rounded-full shrink-0"
            :style="{
              background: b.enabled ? 'var(--ds-success)' : 'var(--ds-text-muted)',
            }"
          />
        </button>
      </div>
    </aside>

    <!-- Right Main Panel -->
    <main class="flex-1 min-w-0 h-full overflow-y-auto p-6">
      <!-- Create Bot View -->
      <div v-if="showCreatePanel" class="max-w-2xl mx-auto gda-settings-page">
        <div class="gda-settings-header">
          <div>
            <h2 class="gda-settings-title">新建智能 Bot</h2>
            <p class="gda-settings-desc">
              每个 Bot 拥有独立人格（SOUL.md）、长期记忆（MEMORY.md）、六态待办队列以及定时/工作流触发器。
            </p>
          </div>
          <button
            type="button"
            class="gda-btn gda-btn-ghost"
            @click="showCreatePanel = false"
          >
            取消
          </button>
        </div>

        <section class="gda-settings-section">
          <div class="gda-settings-section-title">快速游戏研发模板</div>
          <div class="grid grid-cols-2 gap-2.5">
            <button
              v-for="tpl in BOT_TEMPLATES"
              :key="tpl.name"
              type="button"
              class="p-3 rounded-xl border text-left flex items-center gap-3 transition-colors hover:bg-white/[0.04]"
              style="
                background: var(--ds-bg-secondary);
                border-color: var(--ds-border-default);
              "
              @click="applyTemplate(tpl)"
            >
              <span class="bot-avatar">{{ tpl.avatar }}</span>
              <span class="min-w-0">
                <span class="block text-xs font-semibold truncate">{{ tpl.name }}</span>
                <span class="block text-[11px] truncate" style="color: var(--ds-text-muted)">
                  {{ tpl.role }}
                </span>
              </span>
            </button>
          </div>
        </section>

        <div class="gda-settings-panel space-y-4">
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
            <div class="sm:col-span-2">
              <label class="gda-label">Bot 名称</label>
              <input
                v-model="newBotName"
                class="gda-input"
                placeholder="例如：Unity 构建守护 Bot"
              />
            </div>
            <div>
              <label class="gda-label">徽标单字</label>
              <input v-model="newBotAvatar" maxlength="2" class="gda-input" />
            </div>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
            <div>
              <label class="gda-label">职责标签</label>
              <input
                v-model="newBotRole"
                class="gda-input"
                placeholder="如：编译巡检"
              />
            </div>
            <div>
              <label class="gda-label">绑定游戏工程</label>
              <select v-model="newBotProjectId" class="gda-select">
                <option value="">不绑定特定工程</option>
                <option
                  v-for="p in projectsStore.projects"
                  :key="p.id"
                  :value="p.id"
                >
                  {{ p.name }}
                </option>
              </select>
            </div>
            <div>
              <label class="gda-label">使用模型</label>
              <select v-model="newBotModelId" class="gda-select">
                <option value="">跟随默认可用模型</option>
                <option
                  v-for="m in providersStore.enabledModels"
                  :key="m.id"
                  :value="m.id"
                >
                  {{ m.displayName }}
                </option>
              </select>
            </div>
          </div>

          <div>
            <label class="gda-label">初始人格与边界（SOUL.md，可留空自动生成）</label>
            <textarea
              v-model="newBotSoul"
              rows="5"
              class="gda-textarea font-mono selectable"
              placeholder="描述它的职责、沟通风格与绝对禁区..."
            />
          </div>

          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="gda-btn gda-btn-ghost"
              @click="showCreatePanel = false"
            >
              取消
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              :disabled="!newBotName.trim()"
              @click="handleCreateBot"
            >
              创建 Bot
            </button>
          </div>
        </div>
      </div>

      <!-- Global Inbox View -->
      <div v-else-if="showGlobalInbox" class="max-w-3xl mx-auto gda-settings-page">
        <div class="gda-settings-header">
          <div>
            <h2 class="gda-settings-title">需你处理收件箱</h2>
            <p class="gda-settings-desc">
              聚合所有常驻 Bot 等待你拍板、确认或补充上下文的任务卡片。
            </p>
          </div>
        </div>

        <div
          v-if="visibleItems.length === 0"
          class="gda-settings-panel py-12 text-center text-xs"
          style="color: var(--ds-text-muted)"
        >
          目前没有待你拍板的 Bot 任务，一切运转正常。
        </div>

        <div v-else class="space-y-3">
          <div
            v-for="item in visibleItems"
            :key="item.id"
            class="gda-settings-panel space-y-3"
          >
            <div class="flex items-center justify-between gap-3">
              <div class="flex items-center gap-2 min-w-0">
                <span class="gda-badge">{{ botNameById(item.botId) }}</span>
                <span class="text-sm font-semibold truncate">{{ item.title }}</span>
              </div>
              <button
                v-if="item.sessionId"
                type="button"
                class="gda-btn gda-btn-ghost gda-btn-sm"
                @click="openItemSession(item.sessionId)"
              >
                <ExternalLink class="w-3.5 h-3.5 shrink-0" />
                <span>查看会话</span>
              </button>
            </div>
            <p
              v-if="item.description"
              class="text-xs leading-relaxed m-0"
              style="color: var(--ds-text-secondary)"
            >
              {{ item.description }}
            </p>
            <div v-if="item.choices.length > 0" class="flex flex-wrap gap-2">
              <button
                v-for="ch in item.choices"
                :key="ch"
                type="button"
                class="gda-btn gda-btn-secondary gda-btn-sm"
                @click="handleRespond(item, ch)"
              >
                {{ ch }}
              </button>
            </div>
            <div class="flex items-center gap-2">
              <input
                v-model="replyDrafts[item.id]"
                class="gda-input flex-1"
                placeholder="输入指示或决策回复，直接继续唤醒该 Bot..."
                @keydown.enter="handleRespond(item, replyDrafts[item.id] ?? '')"
              />
              <button
                type="button"
                class="gda-btn gda-btn-primary gda-btn-sm"
                @click="handleRespond(item, replyDrafts[item.id] ?? '')"
              >
                <Send class="w-3.5 h-3.5 shrink-0" />
                <span>回复</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Empty Workspace when 0 Bots -->
      <div
        v-else-if="!botsStore.activeBot"
        class="h-full flex items-center justify-center"
      >
        <div
          class="max-w-md w-full gda-settings-panel py-10 px-6 text-center space-y-4"
        >
          <div
            class="w-11 h-11 rounded-2xl border mx-auto flex items-center justify-center"
            style="
              background: var(--ds-bg-primary);
              border-color: var(--ds-border-strong);
            "
          >
            <Bot class="w-5 h-5" />
          </div>
          <div class="space-y-1">
            <div class="text-sm font-semibold">创建你的第一个游戏开发常驻 Bot</div>
            <p class="text-xs leading-relaxed m-0" style="color: var(--ds-text-muted)">
              赋予它独立人格（SOUL.md）、长期记忆（MEMORY.md）与定时/工作流触发器，自动看护编译构建、资产规范与数值配置。
            </p>
          </div>
          <button
            type="button"
            class="gda-btn gda-btn-primary"
            @click="showCreatePanel = true"
          >
            <Plus class="w-4 h-4 shrink-0" />
            <span>新建智能 Bot</span>
          </button>
        </div>
      </div>

      <!-- Active Bot Workspace -->
      <div v-else class="max-w-4xl mx-auto gda-settings-page">
        <!-- Bot Header -->
        <div class="gda-settings-header items-center">
          <div class="flex items-center gap-3 min-w-0">
            <span class="bot-avatar !w-10 !h-10 !text-sm">
              {{ botsStore.activeBot.avatar }}
            </span>
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <h2 class="gda-settings-title truncate">
                  {{ botsStore.activeBot.name }}
                </h2>
                <span class="gda-badge">
                  {{ botsStore.activeBot.roleTag || "常驻助手" }}
                </span>
              </div>
              <p class="gda-settings-desc !mt-0.5 truncate">
                家目录：{{ botsStore.activeBot.homeDir }}
              </p>
            </div>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <button
              type="button"
              class="gda-btn gda-btn-secondary"
              @click="
                botsStore.wakeBot(botsStore.activeBot.id).then(() =>
                  appStore.showToast('已唤醒 Bot 开始巡检', 'success')
                )
              "
            >
              <Play class="w-3.5 h-3.5 shrink-0" />
              <span>立即唤醒</span>
            </button>
          </div>
        </div>

        <!-- 4 Sub-tabs -->
        <div class="gda-segmented">
          <button
            type="button"
            class="gda-segmented-item"
            :class="{ 'is-active': activeSubTab === 'items' }"
            @click="activeSubTab = 'items'"
          >
            <CheckCircle2 class="w-3.5 h-3.5 shrink-0" />
            <span>待办与执行</span>
          </button>
          <button
            type="button"
            class="gda-segmented-item"
            :class="{ 'is-active': activeSubTab === 'home' }"
            @click="activeSubTab = 'home'"
          >
            <FileText class="w-3.5 h-3.5 shrink-0" />
            <span>人格与记忆</span>
          </button>
          <button
            type="button"
            class="gda-segmented-item"
            :class="{ 'is-active': activeSubTab === 'triggers' }"
            @click="activeSubTab = 'triggers'"
          >
            <Zap class="w-3.5 h-3.5 shrink-0" />
            <span>触发与工作流联动</span>
          </button>
          <button
            type="button"
            class="gda-segmented-item"
            :class="{ 'is-active': activeSubTab === 'settings' }"
            @click="activeSubTab = 'settings'"
          >
            <Settings2 class="w-3.5 h-3.5 shrink-0" />
            <span>配置与权限</span>
          </button>
        </div>

        <!-- Tab 1: Items & Runs -->
        <div v-if="activeSubTab === 'items'" class="space-y-5">
          <!-- Dispatch bar -->
          <div class="gda-settings-panel space-y-3">
            <div class="text-xs font-semibold">派发新任务给 {{ botsStore.activeBot.name }}</div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <input
                v-model="newItemTitle"
                class="gda-input"
                placeholder="任务标题（如：检查 Assets/Scripts 编译警告）"
              />
              <input
                v-model="newItemDone"
                class="gda-input"
                placeholder="验收标准（可选，如：零 CS 报错并给出补丁）"
              />
            </div>
            <textarea
              v-model="newItemDesc"
              rows="2"
              class="gda-textarea"
              placeholder="补充上下文、复现步骤或期望输出（可选）..."
            />
            <div class="flex items-center justify-between gap-3">
              <label class="flex items-center gap-2 text-xs cursor-pointer">
                <input
                  v-model="wakeOnCreate"
                  type="checkbox"
                  style="accent-color: var(--ds-purple)"
                />
                <span style="color: var(--ds-text-secondary)">创建后立即唤醒执行</span>
              </label>
              <button
                type="button"
                class="gda-btn gda-btn-primary gda-btn-sm"
                :disabled="!newItemTitle.trim()"
                @click="handleCreateItem"
              >
                <Send class="w-3.5 h-3.5 shrink-0" />
                <span>{{ wakeOnCreate ? "派发并唤醒" : "加入待办" }}</span>
              </button>
            </div>
          </div>

          <!-- Status filter -->
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              v-for="st in (['all', 'needs_you', 'working', 'planned', 'waiting', 'done'] as const)"
              :key="st"
              type="button"
              class="gda-btn gda-btn-sm"
              :class="statusFilter === st ? 'gda-btn-secondary' : 'gda-btn-ghost'"
              @click="statusFilter = st"
            >
              {{ st === "all" ? "全部" : STATUS_META[st].label }}
            </button>
          </div>

          <!-- Item cards -->
          <div
            v-if="visibleItems.length === 0"
            class="gda-settings-panel py-8 text-center text-xs"
            style="color: var(--ds-text-muted)"
          >
            当前筛选条件下暂无任务卡片。
          </div>

          <div v-else class="space-y-2.5">
            <div
              v-for="item in visibleItems"
              :key="item.id"
              class="gda-settings-panel space-y-2.5"
            >
              <div class="flex items-start justify-between gap-3">
                <div class="min-w-0">
                  <div class="flex items-center gap-2 flex-wrap">
                    <span
                      class="w-2 h-2 rounded-full shrink-0"
                      :style="{ background: STATUS_META[item.status].color }"
                    />
                    <span class="text-sm font-medium">{{ item.title }}</span>
                    <span class="gda-badge">{{ STATUS_META[item.status].label }}</span>
                  </div>
                  <p
                    v-if="item.description"
                    class="text-xs mt-1 mb-0 leading-relaxed"
                    style="color: var(--ds-text-secondary)"
                  >
                    {{ item.description }}
                  </p>
                  <div
                    v-if="item.doneMeans"
                    class="text-[11px] mt-1"
                    style="color: var(--ds-text-muted)"
                  >
                    验收标准：{{ item.doneMeans }}
                  </div>
                </div>

                <div class="flex items-center gap-1.5 shrink-0">
                  <select
                    class="gda-select !h-7 !text-xs w-24"
                    :value="item.status"
                    @change="
                      botsStore.updateItem(item.id, {
                        status: ($event.target as HTMLSelectElement)
                          .value as BotItemStatus,
                      })
                    "
                  >
                    <option value="planned">待规划</option>
                    <option value="working">执行中</option>
                    <option value="waiting">等待中</option>
                    <option value="needs_you">需你处理</option>
                    <option value="done">已完成</option>
                    <option value="canceled">已取消</option>
                  </select>
                  <button
                    v-if="item.sessionId"
                    type="button"
                    class="gda-btn gda-btn-ghost gda-btn-sm"
                    title="跳转查看执行会话"
                    @click="openItemSession(item.sessionId)"
                  >
                    <ExternalLink class="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    class="gda-btn gda-btn-subtle gda-btn-icon"
                    title="删除任务"
                    @click="botsStore.deleteItem(item.id)"
                  >
                    <Trash2 class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              <!-- Interactive reply for needs_you -->
              <div
                v-if="item.status === 'needs_you'"
                class="pt-2 border-t space-y-2"
                style="border-color: var(--ds-border-default)"
              >
                <div v-if="item.choices.length > 0" class="flex flex-wrap gap-1.5">
                  <button
                    v-for="ch in item.choices"
                    :key="ch"
                    type="button"
                    class="gda-btn gda-btn-secondary gda-btn-sm"
                    @click="handleRespond(item, ch)"
                  >
                    {{ ch }}
                  </button>
                </div>
                <div class="flex items-center gap-2">
                  <input
                    v-model="replyDrafts[item.id]"
                    class="gda-input flex-1 !h-8"
                    placeholder="回复决策意见，驱动 Bot 继续执行..."
                    @keydown.enter="handleRespond(item, replyDrafts[item.id] ?? '')"
                  />
                  <button
                    type="button"
                    class="gda-btn gda-btn-primary gda-btn-sm"
                    @click="handleRespond(item, replyDrafts[item.id] ?? '')"
                  >
                    回复并继续
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- Recent Runs -->
          <section v-if="botsStore.runs.length > 0" class="gda-settings-section">
            <div class="gda-settings-section-title">最近唤醒记录</div>
            <div class="gda-settings-group">
              <div
                v-for="run in botsStore.runs.slice(0, 8)"
                :key="run.id"
                class="gda-settings-row"
              >
                <div class="gda-settings-row-info">
                  <div class="flex items-center gap-2">
                    <span class="gda-badge">{{ run.status }}</span>
                    <span class="text-xs truncate">{{ run.summary }}</span>
                  </div>
                  <div class="gda-settings-row-sub font-mono">
                    {{ new Date(run.startedAt).toLocaleString() }}
                  </div>
                </div>
                <button
                  v-if="run.sessionId"
                  type="button"
                  class="gda-btn gda-btn-ghost gda-btn-sm"
                  @click="openItemSession(run.sessionId)"
                >
                  打开会话
                </button>
              </div>
            </div>
          </section>
        </div>

        <!-- Tab 2: SOUL.md & MEMORY.md -->
        <div v-else-if="activeSubTab === 'home'" class="space-y-4">
          <div class="flex items-center gap-2">
            <input
              v-model="quickMemLine"
              class="gda-input flex-1"
              placeholder="快速追加一条长期记忆到 MEMORY.md（如：本项目使用 Unity 6000 URP 管线）..."
              @keydown.enter="handleAppendMemory"
            />
            <button
              type="button"
              class="gda-btn gda-btn-secondary"
              :disabled="!quickMemLine.trim()"
              @click="handleAppendMemory"
            >
              追加记忆
            </button>
          </div>

          <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div class="gda-settings-panel space-y-2">
              <div class="text-xs font-semibold">人格与禁区（SOUL.md）</div>
              <textarea
                v-model="soulDraft"
                rows="14"
                class="gda-textarea font-mono selectable"
              />
            </div>
            <div class="gda-settings-panel space-y-2">
              <div class="text-xs font-semibold">长期记忆（MEMORY.md）</div>
              <textarea
                v-model="memoryDraft"
                rows="14"
                class="gda-textarea font-mono selectable"
              />
            </div>
          </div>

          <div class="flex justify-end">
            <button
              type="button"
              class="gda-btn gda-btn-primary"
              :disabled="savingHome"
              @click="handleSaveHome"
            >
              {{ savingHome ? "保存中..." : "保存人格与记忆文件" }}
            </button>
          </div>
        </div>

        <!-- Tab 3: Triggers & Workflow Linkage -->
        <div v-else-if="activeSubTab === 'triggers'" class="space-y-4">
          <div class="gda-settings-panel space-y-3.5">
            <div class="text-xs font-semibold">新增唤醒触发器（支持直接联动可视化工作流）</div>
            <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <div>
                <label class="gda-label">触发类型</label>
                <select v-model="trigKind" class="gda-select">
                  <option value="cron">周期定时（Cron / 间隔）</option>
                  <option value="once">一次性定时</option>
                  <option value="webhook">本地 Webhook</option>
                </select>
              </div>
              <div>
                <label class="gda-label">名称</label>
                <input
                  v-model="trigLabel"
                  class="gda-input"
                  placeholder="如：每小时构建巡检"
                />
              </div>
              <div v-if="trigKind !== 'webhook'">
                <label class="gda-label">时间表达式</label>
                <input
                  v-model="trigExpr"
                  class="gda-input font-mono"
                  placeholder="every:60m 或 0 9 * * *"
                />
              </div>
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label class="gda-label flex items-center gap-1.5">
                  <Workflow class="w-3.5 h-3.5 shrink-0" />
                  <span>联动工作流画布（可选）</span>
                </label>
                <select v-model="trigWorkflowId" class="gda-select">
                  <option value="">不联动（直接唤醒 Bot 对话执行）</option>
                  <option
                    v-for="wf in workflowsStore.workflows"
                    :key="wf.id"
                    :value="wf.id"
                  >
                    {{ wf.name }}
                  </option>
                </select>
              </div>
              <div>
                <label class="gda-label">唤醒指令模板</label>
                <input
                  v-model="trigPrompt"
                  class="gda-input"
                  placeholder="检查当前工程最新报错并汇总"
                />
              </div>
            </div>

            <div class="flex justify-end">
              <button
                type="button"
                class="gda-btn gda-btn-primary gda-btn-sm"
                @click="handleCreateTrigger"
              >
                <Plus class="w-3.5 h-3.5 shrink-0" />
                <span>添加触发器</span>
              </button>
            </div>
          </div>

          <div class="gda-settings-group">
            <div
              v-if="botsStore.triggers.length === 0"
              class="px-4 py-8 text-center text-xs"
              style="color: var(--ds-text-muted)"
            >
              尚未配置触发器，添加后会在后台定时巡检或执行绑定的工作流。
            </div>
            <div
              v-for="t in botsStore.triggers"
              :key="t.id"
              class="gda-settings-row"
            >
              <div class="gda-settings-row-info">
                <div class="flex items-center gap-2 flex-wrap">
                  <Clock class="w-3.5 h-3.5 shrink-0" style="color: var(--ds-purple)" />
                  <span class="text-sm font-medium">{{ t.label }}</span>
                  <span class="gda-badge gda-badge-mono">
                    {{ t.kind === "webhook" ? "Webhook" : t.scheduleExpr || t.kind }}
                  </span>
                  <span
                    v-if="t.targetWorkflowId"
                    class="gda-badge"
                    style="color: var(--ds-success)"
                  >
                    工作流 · {{ workflowName(t.targetWorkflowId) }}
                  </span>
                </div>
                <div class="gda-settings-row-sub truncate">
                  {{ t.promptTemplate || "使用默认巡检提示词" }}
                </div>
              </div>
              <div class="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  class="gda-btn gda-btn-secondary gda-btn-sm"
                  @click="handleFireTrigger(t.id)"
                >
                  <Play class="w-3 h-3 shrink-0" />
                  <span>立即执行</span>
                </button>
                <ToggleSwitch
                  :model-value="t.enabled"
                  :aria-label="`启用 ${t.label}`"
                  @update:model-value="botsStore.updateTrigger(t.id, { enabled: $event })"
                />
                <button
                  type="button"
                  class="gda-btn gda-btn-subtle gda-btn-icon"
                  @click="botsStore.deleteTrigger(t.id)"
                >
                  <Trash2 class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          </div>
        </div>

        <!-- Tab 4: Settings & Permissions -->
        <div v-else class="gda-settings-group">
          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="gda-settings-row-title">绑定游戏工程</div>
              <div class="gda-settings-row-sub">
                Bot 默认直连该工程目录运行，不额外复制庞大的游戏引擎缓存目录
              </div>
            </div>
            <select
              class="gda-select w-52 shrink-0"
              :value="botsStore.activeBot.projectId ?? ''"
              @change="
                botsStore.updateBot(botsStore.activeBot.id, {
                  projectId: ($event.target as HTMLSelectElement).value || null,
                })
              "
            >
              <option value="">不绑定特定工程</option>
              <option
                v-for="p in projectsStore.projects"
                :key="p.id"
                :value="p.id"
              >
                {{ p.name }}
              </option>
            </select>
          </div>

          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="gda-settings-row-title">默认执行模型</div>
              <div class="gda-settings-row-sub">留空时使用已启用的首个模型</div>
            </div>
            <select
              class="gda-select w-52 shrink-0"
              :value="botsStore.activeBot.modelId ?? ''"
              @change="
                botsStore.updateBot(botsStore.activeBot.id, {
                  modelId: ($event.target as HTMLSelectElement).value || null,
                })
              "
            >
              <option value="">跟随默认可用模型</option>
              <option
                v-for="m in providersStore.enabledModels"
                :key="m.id"
                :value="m.id"
              >
                {{ m.displayName }}
              </option>
            </select>
          </div>

          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="gda-settings-row-title">同步人格与记忆到当前工程</div>
              <div class="gda-settings-row-sub">
                保存 SOUL.md 与 MEMORY.md 时同步写入工程内 .agents/bots/ 目录，方便团队共享
              </div>
            </div>
            <ToggleSwitch
              :model-value="botsStore.activeBot.projectSyncEnabled"
              aria-label="同步到当前工程"
              @update:model-value="
                botsStore.updateBot(botsStore.activeBot.id, {
                  projectSyncEnabled: $event,
                })
              "
            />
          </div>

          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="gda-settings-row-title flex items-center gap-1.5">
                <BellOff v-if="botsStore.activeBot.muted" class="w-3.5 h-3.5" />
                <Bell v-else class="w-3.5 h-3.5" />
                <span>静音提醒</span>
              </div>
              <div class="gda-settings-row-sub">
                开启后该 Bot 的待办不再计入左侧导航栏红色未读角标
              </div>
            </div>
            <ToggleSwitch
              :model-value="botsStore.activeBot.muted"
              aria-label="静音提醒"
              @update:model-value="
                botsStore.updateBot(botsStore.activeBot.id, { muted: $event })
              "
            />
          </div>

          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="gda-settings-row-title">启用该 Bot</div>
              <div class="gda-settings-row-sub">暂停后后台定时触发器不会唤醒它</div>
            </div>
            <ToggleSwitch
              :model-value="botsStore.activeBot.enabled"
              aria-label="启用 Bot"
              @update:model-value="
                botsStore.updateBot(botsStore.activeBot.id, { enabled: $event })
              "
            />
          </div>

          <div class="gda-settings-row">
            <div class="gda-settings-row-info">
              <div class="gda-settings-row-title" style="color: var(--ds-error)">
                删除此 Bot
              </div>
              <div class="gda-settings-row-sub">
                移除该 Bot 的配置、待办队列、触发器与本地家目录文件
              </div>
            </div>
            <button
              type="button"
              class="gda-btn gda-btn-danger gda-btn-sm"
              @click="botsStore.deleteBot(botsStore.activeBot.id)"
            >
              <Trash2 class="w-3.5 h-3.5 shrink-0" />
              <span>删除 Bot</span>
            </button>
          </div>
        </div>
      </div>
    </main>
  </div>
</template>

<style scoped>
.bot-list-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 9px;
  border-radius: var(--radius-xs);
  border: 1px solid transparent;
  background: transparent;
  color: var(--ds-text-secondary);
  font-size: var(--text-xs);
  transition:
    background-color 140ms var(--ease-out-expo),
    color 140ms var(--ease-out-expo),
    border-color 140ms var(--ease-out-expo);
}

.bot-list-row:hover {
  background: var(--ds-bg-hover);
  color: var(--ds-text-primary);
}

.bot-list-row.is-active {
  background: var(--ds-bg-active);
  border-color: var(--ds-border-default);
  color: var(--ds-text-primary);
}

.bot-avatar {
  width: 28px;
  height: 28px;
  border-radius: 9999px;
  border: 1px solid var(--ds-border-strong);
  background: var(--ds-bg-tertiary);
  color: var(--ds-text-primary);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  font-weight: 600;
  flex-shrink: 0;
}
</style>
