<script setup lang="ts">
import { ref, watch } from "vue";
import { Brain, ChevronRight, Loader2 } from "lucide-vue-next";
import { useSettingsStore } from "@/stores/settings";

const props = defineProps<{
  text: string;
  streaming?: boolean;
}>();

const settingsStore = useSettingsStore();
const expanded = ref(
  Boolean(props.streaming) || !settingsStore.settings.autoCollapseThinking
);

watch(
  () => props.streaming,
  (isStreaming, wasStreaming) => {
    if (isStreaming) {
      expanded.value = true;
    } else if (wasStreaming && settingsStore.settings.autoCollapseThinking) {
      expanded.value = false;
    }
  }
);
</script>

<template>
  <div
    v-if="text.trim()"
    class="rounded-lg border overflow-hidden mb-2.5"
    style="
      background: var(--ds-bg-secondary);
      border-color: var(--ds-border-default);
    "
  >
    <button
      type="button"
      class="w-full px-3 py-2 flex items-center gap-2 text-left text-xs transition-colors hover:bg-white/[0.03]"
      style="color: var(--ds-text-secondary)"
      @click="expanded = !expanded"
    >
      <ChevronRight
        class="w-3.5 h-3.5 shrink-0 transition-transform duration-150"
        :class="{ 'rotate-90': expanded }"
      />
      <Loader2
        v-if="streaming"
        class="w-3.5 h-3.5 animate-spin shrink-0"
        style="color: var(--ds-purple)"
      />
      <Brain
        v-else
        class="w-3.5 h-3.5 shrink-0"
        style="color: var(--ds-purple)"
      />
      <span class="font-medium">
        {{ streaming ? "正在思考..." : "思考过程" }}
      </span>
      <span
        class="ml-auto font-mono text-[11px] tabular-nums"
        style="color: var(--ds-text-muted)"
      >
        {{ text.length }} chars
      </span>
    </button>

    <div class="gda-collapse" :class="{ 'is-open': expanded }">
      <div class="gda-collapse-inner">
        <div
          class="px-3.5 py-2.5 border-t text-xs whitespace-pre-wrap selectable leading-relaxed max-h-64 overflow-y-auto"
          style="
            border-color: var(--ds-border-default);
            color: var(--ds-text-secondary);
          "
        >
          {{ text }}
        </div>
      </div>
    </div>
  </div>
</template>
