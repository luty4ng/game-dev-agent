<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import {
  ArrowUp,
  ChevronDown,
  FileCode2,
  Minimize2,
  Paperclip,
  Shield,
  Sparkles,
  Square,
  X,
} from "lucide-vue-next";
import { useProvidersStore } from "@/stores/providers";
import { useSettingsStore } from "@/stores/settings";
import { useAppStore } from "@/stores/app";
import { pickFilesNative } from "@/api/bootstrap";
import type { AttachmentRef, PermissionMode, SkillInfo } from "@/types/api";

const props = defineProps<{
  running: boolean;
  modelId?: string | null;
  permissionMode: PermissionMode;
  contextUsed: number;
  contextMax: number;
  skills?: SkillInfo[];
  workspaceFiles?: string[];
}>();

const emit = defineEmits<{
  send: [
    payload: {
      prompt: string;
      attachments: AttachmentRef[];
      activatedSkills: string[];
    }
  ];
  stop: [];
  compact: [];
  "update:modelId": [id: string];
  "update:permissionMode": [mode: PermissionMode];
}>();

const providersStore = useProvidersStore();
const settingsStore = useSettingsStore();
const appStore = useAppStore();

const draft = ref("");
const attachments = ref<AttachmentRef[]>([]);
const activatedSkills = ref<string[]>([]);
const modelMenuOpen = ref(false);
const modelFilter = ref("");
const permMenuOpen = ref(false);
const textareaRef = ref<HTMLTextAreaElement | null>(null);
const rootRef = ref<HTMLElement | null>(null);

const currentModel = computed(
  () =>
    providersStore.enabledModels.find((m) => m.id === props.modelId) ??
    providersStore.enabledModels[0] ??
    null
);

const groupedModels = computed(() => {
  const q = modelFilter.value.trim().toLowerCase();
  const map = new Map<
    string,
    { providerName: string; models: typeof providersStore.enabledModels }
  >();
  for (const m of providersStore.enabledModels) {
    if (
      q &&
      !m.displayName.toLowerCase().includes(q) &&
      !m.modelSlug.toLowerCase().includes(q)
    ) {
      continue;
    }
    const prov = providersStore.providers.find((p) => p.id === m.providerId);
    const key = m.providerId;
    if (!map.has(key)) {
      map.set(key, {
        providerName: prov?.name ?? m.providerId,
        models: [],
      });
    }
    map.get(key)!.models.push(m);
  }
  return Array.from(map.values());
});

const slashQuery = computed(() => {
  const val = draft.value;
  if (!val.startsWith("/")) return null;
  const firstSpace = val.indexOf(" ");
  if (firstSpace !== -1) return null;
  return val.slice(1).toLowerCase();
});

const slashSuggestions = computed(() => {
  if (slashQuery.value === null) return [];
  const q = slashQuery.value;
  const builtins = [
    {
      key: "compact",
      label: "/compact",
      desc: "手动压缩较早的历史上下文消息",
      kind: "command" as const,
    },
    {
      key: "clear",
      label: "/clear",
      desc: "清空当前输入框与附件",
      kind: "command" as const,
    },
  ];
  const skillItems = (props.skills ?? [])
    .filter((s) => s.enabled)
    .map((s) => ({
      key: s.name,
      label: `/${s.name}`,
      desc: s.description || "激活此 Skill 注入本轮上下文",
      kind: "skill" as const,
    }));

  return [...builtins, ...skillItems]
    .filter(
      (item) =>
        !q ||
        item.key.toLowerCase().includes(q) ||
        item.desc.toLowerCase().includes(q)
    )
    .slice(0, 10);
});

const atQuery = computed(() => {
  const m = draft.value.match(/(?:^|\s)@([^\s]*)$/);
  return m ? m[1].toLowerCase() : null;
});

const atSuggestions = computed(() => {
  if (atQuery.value === null || !props.workspaceFiles?.length) return [];
  const q = atQuery.value;
  return props.workspaceFiles
    .filter((f) => !q || f.toLowerCase().includes(q))
    .slice(0, 8);
});

const contextPercent = computed(() => {
  if (!props.contextMax || props.contextMax <= 0) return 0;
  return Math.min(100, Math.round((props.contextUsed / props.contextMax) * 100));
});

const contextLabel = computed(() => {
  if (settingsStore.settings.contextDisplayMode === "remaining") {
    const rem = Math.max(0, props.contextMax - props.contextUsed);
    return `余 ${Math.round(rem / 1000)}k`;
  }
  return `${contextPercent.value}%`;
});

const permissionLabels: Record<PermissionMode, string> = {
  ask: "每次询问",
  accept_edits: "自动编辑",
  auto: "全自动",
};

function handleOutsideClick(e: MouseEvent) {
  if (!rootRef.value?.contains(e.target as Node)) {
    modelMenuOpen.value = false;
    permMenuOpen.value = false;
  }
}

onMounted(() => document.addEventListener("mousedown", handleOutsideClick));
onBeforeUnmount(() =>
  document.removeEventListener("mousedown", handleOutsideClick)
);

function autoResize() {
  const el = textareaRef.value;
  if (!el) return;
  el.style.height = "auto";
  el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    modelMenuOpen.value = false;
    permMenuOpen.value = false;
    return;
  }
  if (e.key === "Enter") {
    const shouldSend = settingsStore.settings.sendOnEnter
      ? !e.shiftKey && !e.isComposing
      : (e.ctrlKey || e.metaKey) && !e.isComposing;
    if (shouldSend) {
      e.preventDefault();
      handleSend();
    }
  }
}

function pickSlash(item: (typeof slashSuggestions.value)[number]) {
  if (item.kind === "command") {
    if (item.key === "compact") {
      draft.value = "";
      emit("compact");
    } else if (item.key === "clear") {
      draft.value = "";
      attachments.value = [];
      activatedSkills.value = [];
    }
  } else {
    if (!activatedSkills.value.includes(item.key)) {
      activatedSkills.value.push(item.key);
    }
    draft.value = "";
  }
  textareaRef.value?.focus();
}

function pickAtFile(relPath: string) {
  draft.value = draft.value.replace(/@([^\s]*)$/, `@${relPath} `);
  if (!attachments.value.some((a) => a.path === relPath)) {
    const name = relPath.split(/[\\/]/).pop() ?? relPath;
    attachments.value.push({ kind: "file", name, path: relPath });
  }
  textareaRef.value?.focus();
}

async function addAttachment() {
  const picked = await pickFilesNative();
  for (const p of picked) {
    const name = p.split(/[\\/]/).pop() ?? p;
    attachments.value.push({ kind: "file", name, path: p });
  }
}

function removeAttachment(idx: number) {
  attachments.value.splice(idx, 1);
}

function removeSkill(name: string) {
  activatedSkills.value = activatedSkills.value.filter((s) => s !== name);
}

function handleSend() {
  if (props.running) return;
  const text = draft.value.trim();
  if (!text && attachments.value.length === 0) return;
  if (text === "/compact") {
    draft.value = "";
    emit("compact");
    return;
  }
  emit("send", {
    prompt: text,
    attachments: [...attachments.value],
    activatedSkills: [...activatedSkills.value],
  });
  draft.value = "";
  attachments.value = [];
  activatedSkills.value = [];
  if (textareaRef.value) {
    textareaRef.value.style.height = "auto";
  }
}

function setPromptText(text: string) {
  draft.value = text;
  textareaRef.value?.focus();
  autoResize();
}

defineExpose({ setPromptText });
</script>

<template>
  <div ref="rootRef" class="px-4 pb-3.5 pt-1 shrink-0 relative">
    <div class="max-w-3xl mx-auto relative">
      <!-- Slash command / Skill popup -->
      <Transition name="gda-popover">
        <div
          v-if="slashSuggestions.length > 0"
          class="absolute bottom-full left-0 right-0 mb-2 rounded-xl border overflow-hidden z-30"
          style="
            background: var(--ds-bg-elevated);
            border-color: var(--ds-border-strong);
            box-shadow: var(--ds-shadow-elevated);
          "
        >
          <div
            class="px-3 py-1.5 text-[11px] font-medium border-b"
            style="
              color: var(--ds-text-muted);
              border-color: var(--ds-border-default);
            "
          >
            斜杠命令与技能
          </div>
          <div class="max-h-56 overflow-y-auto py-1">
            <button
              v-for="item in slashSuggestions"
              :key="item.label"
              type="button"
              class="w-full px-3 py-2 flex items-center gap-2.5 text-left text-xs transition-colors hover:bg-white/[0.05]"
              @click="pickSlash(item)"
            >
              <Sparkles
                class="w-3.5 h-3.5 shrink-0"
                style="color: var(--ds-purple)"
              />
              <span class="font-mono font-medium shrink-0">{{
                item.label
              }}</span>
              <span
                class="truncate text-[11px]"
                style="color: var(--ds-text-muted)"
              >
                {{ item.desc }}
              </span>
            </button>
          </div>
        </div>
      </Transition>

      <!-- @ Workspace file popup -->
      <Transition name="gda-popover">
        <div
          v-if="slashSuggestions.length === 0 && atSuggestions.length > 0"
          class="absolute bottom-full left-0 right-0 mb-2 rounded-xl border overflow-hidden z-30"
          style="
            background: var(--ds-bg-elevated);
            border-color: var(--ds-border-strong);
            box-shadow: var(--ds-shadow-elevated);
          "
        >
          <div
            class="px-3 py-1.5 text-[11px] font-medium border-b"
            style="
              color: var(--ds-text-muted);
              border-color: var(--ds-border-default);
            "
          >
            引用工作区文件
          </div>
          <div class="max-h-48 overflow-y-auto py-1">
            <button
              v-for="f in atSuggestions"
              :key="f"
              type="button"
              class="w-full px-3 py-1.5 flex items-center gap-2 text-left text-xs font-mono transition-colors hover:bg-white/[0.05]"
              @click="pickAtFile(f)"
            >
              <FileCode2 class="w-3.5 h-3.5 shrink-0" />
              <span class="truncate">{{ f }}</span>
            </button>
          </div>
        </div>
      </Transition>

      <!-- Composer card -->
      <div class="composer-shell">
        <!-- Active skill chips + attachment bar -->
        <div
          v-if="activatedSkills.length > 0 || attachments.length > 0"
          class="px-3.5 pt-2.5 flex flex-wrap gap-1.5"
        >
          <span
            v-for="sk in activatedSkills"
            :key="sk"
            class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-mono border"
            style="
              background: color-mix(in oklab, var(--ds-purple) 14%, transparent);
              border-color: color-mix(
                in oklab,
                var(--ds-purple) 38%,
                transparent
              );
              color: var(--ds-purple);
            "
          >
            <Sparkles class="w-3 h-3 shrink-0" />
            <span>/{{ sk }}</span>
            <button
              type="button"
              class="ml-0.5 hover:opacity-75"
              @click="removeSkill(sk)"
            >
              <X class="w-3 h-3" />
            </button>
          </span>

          <span
            v-for="(att, idx) in attachments"
            :key="`${att.name}-${idx}`"
            class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] border"
            style="
              background: var(--ds-bg-tertiary);
              border-color: var(--ds-border-default);
              color: var(--ds-text-secondary);
            "
          >
            <FileCode2 class="w-3 h-3 shrink-0" />
            <span class="max-w-44 truncate">{{ att.name }}</span>
            <button
              type="button"
              class="ml-0.5 hover:opacity-75"
              @click="removeAttachment(idx)"
            >
              <X class="w-3 h-3" />
            </button>
          </span>
        </div>

        <!-- Textarea -->
        <textarea
          ref="textareaRef"
          v-model="draft"
          rows="2"
          placeholder="输入游戏开发问题、命令，或输入 / 激活 Skill、@ 引用工程文件..."
          class="w-full resize-none bg-transparent border-0 outline-none px-4 pt-3 pb-2 text-sm selectable leading-relaxed"
          style="color: var(--ds-text-primary); max-height: 200px"
          @input="autoResize"
          @keydown="handleKeydown"
        />

        <!-- Bottom toolbar -->
        <div
          class="px-3 pb-2.5 pt-1 flex items-center justify-between gap-2 relative"
        >
          <div class="flex items-center gap-1.5 min-w-0">
            <!-- Model picker -->
            <div class="relative">
              <button
                type="button"
                class="composer-pill max-w-[190px]"
                @click="
                  modelMenuOpen = !modelMenuOpen;
                  permMenuOpen = false;
                "
              >
                <span class="truncate">
                  {{ currentModel?.displayName ?? "选择模型..." }}
                </span>
                <ChevronDown
                  class="w-3 h-3 shrink-0 opacity-70 transition-transform duration-150"
                  :class="{ 'rotate-180': modelMenuOpen }"
                />
              </button>

              <Transition name="gda-popover">
                <div
                  v-if="modelMenuOpen"
                  class="absolute bottom-full left-0 mb-2 w-72 rounded-xl border p-2 z-40 space-y-2"
                  style="
                    background: var(--ds-bg-elevated);
                    border-color: var(--ds-border-strong);
                    box-shadow: var(--ds-shadow-elevated);
                  "
                >
                  <input
                    v-model="modelFilter"
                    type="text"
                    placeholder="搜索模型..."
                    class="gda-input !h-7"
                  />
                  <div class="max-h-60 overflow-y-auto space-y-2">
                    <div
                      v-for="group in groupedModels"
                      :key="group.providerName"
                    >
                      <div
                        class="px-2 py-0.5 text-[10px] uppercase tracking-wider font-semibold"
                        style="color: var(--ds-text-muted)"
                      >
                        {{ group.providerName }}
                      </div>
                      <button
                        v-for="m in group.models"
                        :key="m.id"
                        type="button"
                        class="w-full px-2 py-1.5 rounded-md text-left text-xs flex items-center justify-between gap-2 transition-colors hover:bg-white/[0.06]"
                        :style="{
                          background:
                            currentModel?.id === m.id
                              ? 'var(--ds-bg-active)'
                              : 'transparent',
                        }"
                        @click="
                          emit('update:modelId', m.id);
                          modelMenuOpen = false;
                        "
                      >
                        <span class="truncate">{{ m.displayName }}</span>
                        <span
                          class="text-[10px] font-mono tabular-nums shrink-0"
                          style="color: var(--ds-text-muted)"
                        >
                          {{ Math.round(m.contextWindow / 1000) }}k
                        </span>
                      </button>
                    </div>
                    <button
                      v-if="groupedModels.length === 0"
                      type="button"
                      class="w-full py-2 text-xs text-center"
                      style="color: var(--ds-purple)"
                      @click="
                        modelMenuOpen = false;
                        appStore.openSettings('providers');
                      "
                    >
                      前往设置添加 AI 服务与模型 →
                    </button>
                  </div>
                </div>
              </Transition>
            </div>

            <!-- Permission picker -->
            <div class="relative">
              <button
                type="button"
                class="composer-pill"
                @click="
                  permMenuOpen = !permMenuOpen;
                  modelMenuOpen = false;
                "
              >
                <Shield class="w-3 h-3 shrink-0" />
                <span>{{ permissionLabels[permissionMode] }}</span>
                <ChevronDown
                  class="w-3 h-3 shrink-0 opacity-70 transition-transform duration-150"
                  :class="{ 'rotate-180': permMenuOpen }"
                />
              </button>

              <Transition name="gda-popover">
                <div
                  v-if="permMenuOpen"
                  class="absolute bottom-full left-0 mb-2 w-60 rounded-xl border p-1.5 z-40 space-y-0.5"
                  style="
                    background: var(--ds-bg-elevated);
                    border-color: var(--ds-border-strong);
                    box-shadow: var(--ds-shadow-elevated);
                  "
                >
                  <button
                    v-for="mode in (['ask', 'accept_edits', 'auto'] as const)"
                    :key="mode"
                    type="button"
                    class="w-full px-2.5 py-2 rounded-lg text-left text-xs transition-colors hover:bg-white/[0.06] whitespace-normal"
                    :style="{
                      background:
                        permissionMode === mode
                          ? 'var(--ds-bg-active)'
                          : 'transparent',
                    }"
                    @click="
                      emit('update:permissionMode', mode);
                      permMenuOpen = false;
                    "
                  >
                    <div class="font-medium">{{ permissionLabels[mode] }}</div>
                    <div
                      class="text-[11px] mt-0.5"
                      style="color: var(--ds-text-muted)"
                    >
                      {{
                        mode === "ask"
                          ? "文件编辑与终端命令均需确认"
                          : mode === "accept_edits"
                            ? "自动编辑文件，终端命令需确认"
                            : "自动放行（除高危黑名单）"
                      }}
                    </div>
                  </button>
                </div>
              </Transition>
            </div>

            <!-- Attachment button -->
            <button
              type="button"
              class="composer-pill !px-2"
              title="附加文件"
              aria-label="附加文件"
              @click="addAttachment"
            >
              <Paperclip class="w-3.5 h-3.5" />
            </button>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <!-- Context usage pill (click to compact) -->
            <button
              type="button"
              class="composer-pill font-mono tabular-nums"
              :title="`上下文用量 ${contextUsed.toLocaleString()} / ${contextMax.toLocaleString()} tokens — 点击手动压缩`"
              @click="emit('compact')"
            >
              <Minimize2 class="w-3 h-3 shrink-0" />
              <span>{{ contextLabel }}</span>
            </button>

            <!-- Stop / Send button -->
            <button
              v-if="running"
              type="button"
              class="w-8 h-8 rounded-full inline-flex items-center justify-center border-0 transition-transform active:scale-95"
              style="background: var(--ds-error); color: #ffffff"
              title="停止生成 (Esc)"
              aria-label="停止生成"
              @click="emit('stop')"
            >
              <Square class="w-3.5 h-3.5 fill-current" />
            </button>
            <button
              v-else
              type="button"
              class="w-8 h-8 rounded-full inline-flex items-center justify-center border-0 transition-all active:scale-95"
              :disabled="!draft.trim() && attachments.length === 0"
              style="background: var(--ds-accent); color: var(--ds-accent-fg)"
              title="发送"
              aria-label="发送"
              @click="handleSend"
            >
              <ArrowUp class="w-4 h-4" />
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.composer-shell {
  border-radius: var(--radius-lg);
  border: 1px solid var(--ds-border-strong);
  background: var(--ds-bg-composer);
  transition:
    border-color 160ms var(--ease-out-expo),
    box-shadow 180ms var(--ease-out-expo);
}

.composer-shell:focus-within {
  border-color: color-mix(in oklab, var(--ds-purple) 55%, var(--ds-border-strong));
  box-shadow: 0 4px 20px rgba(0, 0, 0, 0.18);
}

.composer-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 10px;
  border-radius: var(--radius-full);
  border: 1px solid var(--ds-border-default);
  background: transparent;
  color: var(--ds-text-secondary);
  font-size: var(--text-xs);
  white-space: nowrap;
  flex-shrink: 0;
  transition:
    background-color 140ms var(--ease-out-expo),
    border-color 140ms var(--ease-out-expo),
    color 140ms var(--ease-out-expo);
}

.composer-pill:hover {
  background: var(--ds-bg-hover);
  border-color: var(--ds-border-strong);
  color: var(--ds-text-primary);
}
</style>
