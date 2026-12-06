<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import {
  Download,
  Eye,
  FolderInput,
  Pin,
  RefreshCw,
  Search,
  Sparkles,
  X,
} from "lucide-vue-next";
import { useCapabilitiesStore } from "@/stores/capabilities";
import { useProjectsStore } from "@/stores/projects";
import { useAppStore } from "@/stores/app";
import { pickDirectoryNative } from "@/api/bootstrap";
import ToggleSwitch from "@/components/common/ToggleSwitch.vue";
import type { SkillInfo, SkillScope } from "@/types/api";

const capStore = useCapabilitiesStore();
const projectsStore = useProjectsStore();
const appStore = useAppStore();

const scopeFilter = ref<"all" | SkillScope>("all");
const searchQuery = ref("");
const viewingSkill = ref<{ name: string; path: string; content: string } | null>(
  null
);
const showImporter = ref(false);
const importTargetScope = ref<SkillScope>("global");

const filteredSkills = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  return capStore.skills.filter((s) => {
    if (scopeFilter.value !== "all" && s.scope !== scopeFilter.value) {
      return false;
    }
    if (
      q &&
      !s.name.toLowerCase().includes(q) &&
      !s.description.toLowerCase().includes(q)
    ) {
      return false;
    }
    return true;
  });
});

function scopeLabel(scope: SkillScope): string {
  if (scope === "project") return "项目级";
  if (scope === "global") return "全局";
  return "内置";
}

async function handleReload() {
  await capStore.reloadSkills(projectsStore.activeProjectId);
  appStore.showToast(`已扫描 ${capStore.skills.length} 项技能`, "success");
}

async function handleInspect(skill: SkillInfo) {
  try {
    const content = await capStore.readSkillContent(skill.path);
    viewingSkill.value = { name: skill.name, path: skill.path, content };
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "读取技能说明文件失败",
      "error"
    );
  }
}

async function openImporter() {
  showImporter.value = !showImporter.value;
  if (showImporter.value) {
    await capStore.scanExternalSkills();
  }
}

async function importOneExternal(sourceDir: string) {
  try {
    const imported = await capStore.importSkills(
      [sourceDir],
      importTargetScope.value,
      projectsStore.activeProjectId
    );
    appStore.showToast(`已导入技能：${imported.join("、")}`, "success");
  } catch (err) {
    appStore.showToast(
      err instanceof Error ? err.message : "导入失败",
      "error"
    );
  }
}

async function importLocalFolder() {
  const picked = await pickDirectoryNative();
  if (!picked) return;
  await importOneExternal(picked);
}

onMounted(() => {
  void capStore.fetchSkills(projectsStore.activeProjectId);
});
</script>

<template>
  <div class="gda-settings-page">
    <div class="gda-settings-header">
      <div>
        <h2 class="gda-settings-title">技能库</h2>
        <p class="gda-settings-desc">
          自动发现全局目录 <code>~/.agents/skills</code> 与当前工程目录 <code>.agents/skills</code>（项目级覆盖全局），可在输入框输入 <code>/</code> 显式调用。
        </p>
      </div>
      <div class="flex items-center gap-2 shrink-0">
        <button type="button" class="gda-btn gda-btn-ghost" @click="openImporter">
          <Download class="w-3.5 h-3.5 shrink-0" />
          <span>外部导入</span>
        </button>
        <button type="button" class="gda-btn gda-btn-secondary" @click="handleReload">
          <RefreshCw
            class="w-3.5 h-3.5 shrink-0"
            :class="{ 'animate-spin': capStore.loadingSkills }"
          />
          <span>重新扫描</span>
        </button>
      </div>
    </div>

    <!-- Collapsible external importer -->
    <div class="gda-collapse" :class="{ 'is-open': showImporter }">
      <div class="gda-collapse-inner">
        <div
          class="gda-settings-panel space-y-3 mb-1"
          style="border-color: var(--ds-border-strong)"
        >
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="text-sm font-semibold">
              从其他桌面端助手目录导入技能
            </div>
            <div class="flex items-center gap-2 shrink-0">
              <select v-model="importTargetScope" class="gda-select w-36">
                <option value="global">导入到全局目录</option>
                <option v-if="projectsStore.activeProjectId" value="project">
                  导入到当前工程
                </option>
              </select>
              <button
                type="button"
                class="gda-btn gda-btn-ghost"
                @click="importLocalFolder"
              >
                <FolderInput class="w-3.5 h-3.5 shrink-0" />
                <span>本地目录</span>
              </button>
            </div>
          </div>

          <div
            v-if="capStore.externalSkills.length === 0"
            class="text-xs py-2"
            style="color: var(--ds-text-muted)"
          >
            未在外部工具默认目录中发现额外技能，可点击「本地目录」手动选择包含技能说明文件的文件夹。
          </div>

          <div
            v-else
            class="max-h-52 overflow-y-auto divide-y rounded-lg border"
            style="
              border-color: var(--ds-border-default);
              background: var(--ds-bg-primary);
            "
          >
            <div
              v-for="cand in capStore.externalSkills"
              :key="cand.sourceDir"
              class="px-3.5 py-2.5 flex items-center justify-between gap-3"
              style="border-color: var(--ds-border-default)"
            >
              <div class="min-w-0">
                <div class="flex items-center gap-2">
                  <span class="text-xs font-medium truncate">{{ cand.name }}</span>
                  <span class="gda-badge">{{ cand.sourceTool }}</span>
                </div>
                <div
                  class="text-xs truncate mt-0.5"
                  style="color: var(--ds-text-muted)"
                >
                  {{ cand.description }}
                </div>
              </div>
              <button
                type="button"
                class="gda-btn gda-btn-primary gda-btn-sm"
                @click="importOneExternal(cand.sourceDir)"
              >
                导入
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Filter & Search bar -->
    <div class="flex flex-wrap items-center gap-3">
      <div class="gda-segmented">
        <button
          v-for="sc in (['all', 'project', 'global', 'builtin'] as const)"
          :key="sc"
          type="button"
          class="gda-segmented-item"
          :class="{ 'is-active': scopeFilter === sc }"
          @click="scopeFilter = sc"
        >
          {{ sc === "all" ? "全部" : scopeLabel(sc) }}
        </button>
      </div>

      <div class="relative flex-1 min-w-[200px]">
        <Search
          class="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
          style="color: var(--ds-text-muted)"
        />
        <input
          v-model="searchQuery"
          type="text"
          placeholder="按名称或用途筛选技能..."
          class="gda-input !pl-8"
        />
      </div>
    </div>

    <!-- Skill viewer drawer (collapsible) -->
    <div class="gda-collapse" :class="{ 'is-open': Boolean(viewingSkill) }">
      <div class="gda-collapse-inner">
        <div
          v-if="viewingSkill"
          class="gda-settings-panel space-y-2.5 mb-1"
          style="
            background: var(--ds-code-bg);
            border-color: var(--ds-border-strong);
          "
        >
          <div class="flex items-center justify-between gap-3">
            <div class="min-w-0">
              <div class="text-xs font-mono font-semibold truncate">
                {{ viewingSkill.name }} · 技能说明
              </div>
              <div
                class="text-[11px] font-mono truncate mt-0.5"
                style="color: var(--ds-text-muted)"
              >
                {{ viewingSkill.path }}
              </div>
            </div>
            <button
              type="button"
              class="gda-btn gda-btn-subtle gda-btn-icon"
              aria-label="关闭预览"
              @click="viewingSkill = null"
            >
              <X class="w-3.5 h-3.5" />
            </button>
          </div>
          <pre
            class="text-xs font-mono whitespace-pre-wrap max-h-64 overflow-y-auto selectable leading-relaxed"
            style="color: var(--ds-text-secondary)"
          >{{ viewingSkill.content }}</pre>
        </div>
      </div>
    </div>

    <!-- Skill rows -->
    <section class="gda-settings-section">
      <div class="gda-settings-section-title">
        已发现技能（{{ filteredSkills.length }}）
      </div>
      <div class="gda-settings-group">
        <div
          v-if="filteredSkills.length === 0"
          class="px-4 py-8 text-center text-xs"
          style="color: var(--ds-text-muted)"
        >
          当前筛选条件下未找到匹配的技能。
        </div>

        <div
          v-for="sk in filteredSkills"
          :key="sk.skillKey"
          class="gda-settings-row"
        >
          <div class="gda-settings-row-info" :title="sk.path">
            <div class="flex items-center gap-2">
              <Sparkles
                class="w-3.5 h-3.5 shrink-0"
                style="color: var(--ds-purple)"
              />
              <span class="text-sm font-medium font-mono truncate">
                {{ sk.name }}
              </span>
              <span class="gda-badge">{{ scopeLabel(sk.scope) }}</span>
            </div>
            <div class="gda-settings-row-sub line-clamp-2">
              {{ sk.description }}
            </div>
          </div>

          <div class="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              class="gda-btn gda-btn-subtle gda-btn-icon"
              :title="sk.pinned ? '取消置顶' : '置顶'"
              :style="{ color: sk.pinned ? 'var(--ds-purple)' : undefined }"
              @click="capStore.toggleSkill(sk, sk.enabled, !sk.pinned)"
            >
              <Pin class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              class="gda-btn gda-btn-subtle gda-btn-icon"
              title="查看技能说明原文"
              @click="handleInspect(sk)"
            >
              <Eye class="w-3.5 h-3.5" />
            </button>
            <div class="pl-1">
              <ToggleSwitch
                :model-value="sk.enabled"
                :aria-label="`启用 ${sk.name}`"
                @update:model-value="capStore.toggleSkill(sk, $event)"
              />
            </div>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
