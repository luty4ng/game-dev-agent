<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { EditorState } from "@codemirror/state";
import { EditorView, lineNumbers } from "@codemirror/view";
import { oneDark } from "@codemirror/theme-one-dark";
import { cpp } from "@codemirror/lang-cpp";
import { rust } from "@codemirror/lang-rust";
import { javascript } from "@codemirror/lang-javascript";
import { python } from "@codemirror/lang-python";
import { json } from "@codemirror/lang-json";
import { markdown } from "@codemirror/lang-markdown";
import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { ExternalLink, FileWarning } from "lucide-vue-next";
import { openInExplorerNative } from "@/api/bootstrap";
import { useSettingsStore } from "@/stores/settings";
import type { FileContentResponse } from "@/stores/workPanel";

const props = defineProps<{
  file: FileContentResponse | null;
}>();

const settingsStore = useSettingsStore();
const hostRef = ref<HTMLElement | null>(null);
let view: EditorView | null = null;

function languageExtension(lang: string) {
  switch (lang) {
    case "cpp":
    case "csharp":
      return cpp();
    case "rust":
      return rust();
    case "typescript":
      return javascript({ typescript: true, jsx: true });
    case "javascript":
      return javascript({ jsx: true });
    case "python":
      return python();
    case "json":
      return json();
    case "markdown":
      return markdown();
    case "css":
      return css();
    case "html":
      return html();
    default:
      return [];
  }
}

function mountEditor() {
  if (view) {
    view.destroy();
    view = null;
  }
  if (!hostRef.value || !props.file || props.file.isBinary || props.file.tooLarge) {
    return;
  }

  const isDark =
    document.documentElement.getAttribute("data-theme") !== "light";
  const extensions = [
    lineNumbers(),
    EditorState.readOnly.of(true),
    EditorView.editable.of(false),
    languageExtension(props.file.language),
    EditorView.theme({
      "&": {
        height: "100%",
        fontSize: "12px",
        fontFamily: "var(--font-mono)",
        backgroundColor: "var(--ds-code-bg)",
      },
      ".cm-scroller": { overflow: "auto" },
    }),
  ];
  if (isDark) {
    extensions.push(oneDark);
  }

  view = new EditorView({
    state: EditorState.create({
      doc: props.file.content,
      extensions,
    }),
    parent: hostRef.value,
  });
}

watch(
  () => [props.file, settingsStore.settings.theme],
  () => mountEditor(),
  { flush: "post" }
);

onMounted(() => mountEditor());
onBeforeUnmount(() => {
  view?.destroy();
  view = null;
});
</script>

<template>
  <div class="flex-1 flex flex-col min-h-0">
    <div
      v-if="file"
      class="px-3 py-1.5 border-b flex items-center justify-between gap-2 text-xs shrink-0"
      style="
        background: var(--ds-bg-secondary);
        border-color: var(--ds-border-default);
      "
    >
      <span class="font-mono truncate">{{ file.path }}</span>
      <div class="flex items-center gap-2 shrink-0">
        <span class="text-[11px] font-mono" style="color: var(--ds-text-muted)">
          {{ (file.size / 1024).toFixed(1) }} KB
        </span>
        <button
          type="button"
          class="p-1 rounded hover:bg-white/10"
          title="在资源管理器中定位"
          @click="openInExplorerNative(file.absolutePath)"
        >
          <ExternalLink class="w-3.5 h-3.5" />
        </button>
      </div>
    </div>

    <div
      v-if="!file"
      class="flex-1 flex items-center justify-center text-xs p-4"
      style="color: var(--ds-text-muted)"
    >
      在上方文件树中选择文件进行只读预览
    </div>

    <div
      v-else-if="file.isBinary || file.tooLarge"
      class="flex-1 flex flex-col items-center justify-center gap-2 p-6 text-center text-xs"
      style="color: var(--ds-text-muted)"
    >
      <FileWarning class="w-6 h-6" style="color: var(--ds-warning)" />
      <div>
        {{
          file.isBinary
            ? "二进制游戏资产或可执行文件，已跳过文本渲染"
            : "文件体积超过 512KB，为保持流畅已跳过预览"
        }}
      </div>
      <div class="font-mono">{{ (file.size / 1024).toFixed(1) }} KB</div>
    </div>

    <div v-else ref="hostRef" class="flex-1 min-h-0 overflow-hidden selectable" />
  </div>
</template>
