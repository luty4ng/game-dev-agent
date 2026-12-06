<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import TitlebarWin32 from "@/components/layout/TitlebarWin32.vue";
import ActivityRail from "@/components/layout/ActivityRail.vue";
import AppShell from "@/components/layout/AppShell.vue";
import BotsWorkspace from "@/components/bots/BotsWorkspace.vue";
import WorkflowWorkspace from "@/components/workflow/WorkflowWorkspace.vue";
import LeftSidebar from "@/components/sidebar/LeftSidebar.vue";
import ChatSurface from "@/components/chat/ChatSurface.vue";
import WorkPanel from "@/components/workpanel/WorkPanel.vue";
import SettingsDialog from "@/components/settings/SettingsDialog.vue";
import { getWorkspaceModule, WORKSPACE_MODULES } from "@/modules/registry";
import { useAppStore } from "@/stores/app";
import { useSettingsStore } from "@/stores/settings";
import { useProvidersStore } from "@/stores/providers";
import { useProjectsStore } from "@/stores/projects";
import { useSessionsStore } from "@/stores/sessions";
import { useChatStore } from "@/stores/chat";
import { useWorkPanelStore } from "@/stores/workPanel";
import { useCapabilitiesStore } from "@/stores/capabilities";
import { useBotsStore } from "@/stores/bots";
import { useWorkflowsStore } from "@/stores/workflows";

const appStore = useAppStore();
const settingsStore = useSettingsStore();
const providersStore = useProvidersStore();
const projectsStore = useProjectsStore();
const sessionsStore = useSessionsStore();
const chatStore = useChatStore();
const workPanelStore = useWorkPanelStore();
const capStore = useCapabilitiesStore();
const botsStore = useBotsStore();
const workflowsStore = useWorkflowsStore();

const currentModule = computed(() => getWorkspaceModule(appStore.activeModule));
const windowTitle = computed(() =>
  appStore.activeModule === "chat"
    ? (sessionsStore.activeSession?.title ?? "对话工作台")
    : currentModule.value.label
);

async function handleGlobalKeydown(e: KeyboardEvent) {
  if (e.ctrlKey || e.metaKey) {
    const key = e.key.toLowerCase();
    const numIdx = Number(key) - 1;
    if (key >= "1" && key <= "9" && numIdx < WORKSPACE_MODULES.length) {
      e.preventDefault();
      appStore.setActiveModule(WORKSPACE_MODULES[numIdx].id);
      return;
    }
    if (key === "b" && appStore.activeModule === "chat") {
      e.preventDefault();
      appStore.sidebarOpen = !appStore.sidebarOpen;
    } else if (key === "j" && appStore.activeModule === "chat") {
      e.preventDefault();
      appStore.workPanelOpen = !appStore.workPanelOpen;
    } else if (key === ",") {
      e.preventDefault();
      appStore.openSettings("appearance");
    } else if (key === "n" && appStore.activeModule === "chat") {
      e.preventDefault();
      const created = await sessionsStore.createSession({
        projectId: projectsStore.activeProjectId,
      });
      await chatStore.loadSession(created.id);
    } else if (key === "f" && appStore.activeModule === "chat") {
      e.preventDefault();
      chatStore.searchOpen = true;
    }
  } else if (e.key === "Escape") {
    if (chatStore.activeRunId && !appStore.settingsOpen) {
      void chatStore.cancelActiveRun();
    }
  }
}

onMounted(async () => {
  window.addEventListener("keydown", handleGlobalKeydown);
  await appStore.init();
  if (appStore.ready) {
    await Promise.all([
      settingsStore.load(),
      providersStore.fetchAll(),
      projectsStore.fetchProjects(),
      sessionsStore.fetchSessions(),
      capStore.fetchSkills(),
      capStore.fetchMcpServers(),
      botsStore.fetchOverview(),
      workflowsStore.fetchWorkflows(),
    ]);
    if (sessionsStore.sessions.length > 0 && !sessionsStore.activeSessionId) {
      const first = sessionsStore.sessions[0];
      sessionsStore.activeSessionId = first.id;
      if (first.projectId) {
        projectsStore.activeProjectId = first.projectId;
      }
      await chatStore.loadSession(first.id);
    }
  }
});

watch(
  () => projectsStore.activeProjectId,
  (pid) => {
    if (!appStore.ready) return;
    void capStore.fetchSkills(pid);
    void capStore.fetchMcpServers(pid);
    if (pid) {
      void workPanelStore.loadFlatFiles(pid);
    }
  }
);

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleGlobalKeydown);
  chatStore.detachStream();
});
</script>

<template>
  <div
    class="flex flex-col w-full h-full relative"
    style="background: var(--ds-bg-primary); color: var(--ds-text-primary)"
  >
    <TitlebarWin32
      :title="windowTitle"
      :sidebar-open="appStore.sidebarOpen"
      :work-panel-open="appStore.workPanelOpen"
      :show-pane-controls="Boolean(currentModule.hasChatPanes)"
      @toggle-sidebar="appStore.sidebarOpen = !appStore.sidebarOpen"
      @toggle-work-panel="appStore.workPanelOpen = !appStore.workPanelOpen"
      @open-settings="appStore.openSettings('appearance')"
    />

    <div
      v-if="appStore.bootError"
      class="flex-1 flex items-center justify-center p-6"
    >
      <div
        class="max-w-md w-full rounded-xl border p-5 space-y-2"
        style="
          background: var(--ds-bg-secondary);
          border-color: var(--ds-error);
        "
      >
        <div class="text-sm font-semibold" style="color: var(--ds-error)">
          后端服务初始化失败
        </div>
        <div class="text-xs font-mono selectable">
          {{ appStore.bootError }}
        </div>
      </div>
    </div>

    <div v-else class="flex-1 flex min-h-0 overflow-hidden">
      <ActivityRail
        :active-module="appStore.activeModule"
        :mcp-active-count="capStore.activeMcpCount"
        :bot-needs-you-count="botsStore.needsYouCount"
        @select-module="appStore.setActiveModule"
        @open-settings="appStore.openSettings"
      />

      <!-- Keep chat workbench mounted so live SSE runs and ConPTY terminals survive module switches -->
      <AppShell v-show="appStore.activeModule === 'chat'">
        <template #sidebar>
          <LeftSidebar :mcp-active-count="capStore.activeMcpCount" />
        </template>
        <template #main>
          <ChatSurface
            :skills="capStore.skills"
            :workspace-files="workPanelStore.flatFiles"
          />
        </template>
        <template #workpanel>
          <WorkPanel />
        </template>
      </AppShell>

      <BotsWorkspace v-if="appStore.activeModule === 'bots'" />
      <WorkflowWorkspace v-else-if="appStore.activeModule === 'workflow'" />
    </div>

    <SettingsDialog />

    <!-- Toast overlay -->
    <Transition name="gda-toast">
      <div
        v-if="appStore.toastMessage"
        class="fixed bottom-5 right-5 z-50 px-4 py-2.5 rounded-xl border text-xs font-medium whitespace-nowrap"
        :style="{
          background: 'var(--ds-bg-elevated)',
          borderColor:
            appStore.toastMessage.kind === 'error'
              ? 'var(--ds-error)'
              : appStore.toastMessage.kind === 'success'
                ? 'var(--ds-success)'
                : 'var(--ds-border-strong)',
          color: 'var(--ds-text-primary)',
          boxShadow: 'var(--ds-shadow-elevated)',
        }"
      >
        {{ appStore.toastMessage.text }}
      </div>
    </Transition>
  </div>
</template>
