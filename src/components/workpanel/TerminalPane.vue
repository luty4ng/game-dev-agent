<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import { Plus, X } from "lucide-vue-next";
import {
  connectTerminalWs,
  type TerminalConnection,
} from "@/api/terminalWs";

const props = defineProps<{
  projectId: string | null;
}>();

interface TermTab {
  id: string;
  label: string;
  term?: Terminal;
  fit?: FitAddon;
  conn?: TerminalConnection;
}

const tabs = ref<TermTab[]>([]);
const activeTabId = ref<string>("");
const containers = new Map<string, HTMLElement>();
let resizeObserver: ResizeObserver | null = null;
let tabCounter = 1;

function setContainerRef(id: string, el: unknown) {
  if (el instanceof HTMLElement) {
    containers.set(id, el);
  } else {
    containers.delete(id);
  }
}

async function createTab() {
  const id = `term-${tabCounter}`;
  const label = `PowerShell ${tabCounter++}`;
  const tab: TermTab = { id, label };
  tabs.value.push(tab);
  activeTabId.value = id;

  await nextTick();
  const host = containers.get(id);
  if (!host) return;

  const isLight =
    document.documentElement.getAttribute("data-theme") === "light";
  const term = new Terminal({
    fontFamily: "var(--font-mono)",
    fontSize: 12,
    cursorBlink: true,
    convertEol: false,
    theme: isLight
      ? {
          background: "#f6f6f7",
          foreground: "#181818",
          cursor: "#181818",
        }
      : {
          background: "#111111",
          foreground: "#e5e7eb",
          cursor: "#34d399",
        },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.loadAddon(new WebLinksAddon());
  term.open(host);
  fit.fit();

  tab.term = term;
  tab.fit = fit;

  const conn = await connectTerminalWs({
    projectId: props.projectId,
    cols: Math.max(40, term.cols),
    rows: Math.max(10, term.rows),
    onData: (chunk) => term.write(chunk),
    onClose: () => term.writeln("\r\n\x1b[90m[终端会话已断开]\x1b[0m"),
  });
  tab.conn = conn;

  term.onData((data) => conn.sendInput(data));
  term.onResize(({ cols, rows }) => conn.resize(cols, rows));
  term.focus();
}

function closeTab(id: string) {
  const idx = tabs.value.findIndex((t) => t.id === id);
  if (idx === -1) return;
  const tab = tabs.value[idx];
  tab.conn?.close();
  tab.term?.dispose();
  tabs.value.splice(idx, 1);
  if (activeTabId.value === id) {
    activeTabId.value = tabs.value[0]?.id ?? "";
  }
}

function fitActive() {
  const active = tabs.value.find((t) => t.id === activeTabId.value);
  active?.fit?.fit();
}

onMounted(async () => {
  await createTab();
  resizeObserver = new ResizeObserver(() => fitActive());
  const firstEl = containers.get(activeTabId.value);
  if (firstEl?.parentElement) {
    resizeObserver.observe(firstEl.parentElement);
  }
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  for (const t of tabs.value) {
    t.conn?.close();
    t.term?.dispose();
  }
});
</script>

<template>
  <div class="flex-1 flex flex-col min-h-0">
    <!-- Multi-tab bar -->
    <div
      class="px-2 py-1 border-b flex items-center gap-1 overflow-x-auto shrink-0"
      style="
        background: var(--ds-bg-secondary);
        border-color: var(--ds-border-default);
      "
    >
      <div
        v-for="tab in tabs"
        :key="tab.id"
        class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded text-xs cursor-pointer"
        :style="{
          background:
            activeTabId === tab.id ? 'var(--ds-bg-active)' : 'transparent',
          color:
            activeTabId === tab.id
              ? 'var(--ds-text-primary)'
              : 'var(--ds-text-secondary)',
        }"
        @click="
          activeTabId = tab.id;
          nextTick(() => fitActive());
        "
      >
        <span class="font-mono">{{ tab.label }}</span>
        <button
          v-if="tabs.length > 1"
          type="button"
          class="hover:opacity-75"
          @click.stop="closeTab(tab.id)"
        >
          <X class="w-3 h-3" />
        </button>
      </div>
      <button
        type="button"
        class="p-1 rounded hover:bg-white/10"
        title="新建 PowerShell 终端标签"
        @click="createTab"
      >
        <Plus class="w-3.5 h-3.5" />
      </button>
    </div>

    <!-- Terminal hosts -->
    <div
      class="flex-1 relative min-h-0 p-1.5"
      style="background: var(--ds-code-bg)"
    >
      <div
        v-for="tab in tabs"
        v-show="activeTabId === tab.id"
        :key="tab.id"
        :ref="(el) => setContainerRef(tab.id, el)"
        class="w-full h-full"
      />
    </div>
  </div>
</template>
