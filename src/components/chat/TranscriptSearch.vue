<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { Search, X } from "lucide-vue-next";

const props = defineProps<{
  open: boolean;
  modelValue: string;
  matchCount: number;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: string];
  close: [];
}>();

const inputRef = ref<HTMLInputElement | null>(null);

watch(
  () => props.open,
  async (v) => {
    if (v) {
      await nextTick();
      inputRef.value?.focus();
      inputRef.value?.select();
    }
  }
);
</script>

<template>
  <div class="gda-collapse shrink-0" :class="{ 'is-open': open }">
    <div class="gda-collapse-inner">
      <div
        class="px-4 py-2 border-b flex items-center gap-2.5"
        style="
          background: var(--ds-bg-secondary);
          border-color: var(--ds-border-default);
        "
      >
        <Search
          class="w-3.5 h-3.5 shrink-0"
          style="color: var(--ds-text-muted)"
        />
        <input
          ref="inputRef"
          :value="modelValue"
          type="text"
          placeholder="在当前会话中搜索消息..."
          class="flex-1 bg-transparent border-0 outline-none text-xs min-w-0"
          style="color: var(--ds-text-primary)"
          @input="
            emit('update:modelValue', ($event.target as HTMLInputElement).value)
          "
          @keydown.esc="emit('close')"
        />
        <span
          v-if="modelValue.trim()"
          class="text-[11px] font-mono tabular-nums shrink-0"
          style="color: var(--ds-text-muted)"
        >
          {{ matchCount }} 条命中
        </span>
        <button
          type="button"
          class="gda-btn gda-btn-subtle gda-btn-icon !w-6 !h-6"
          aria-label="关闭搜索"
          @click="emit('close')"
        >
          <X class="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  </div>
</template>
