<script setup lang="ts">
defineProps<{
  modelValue: boolean;
  disabled?: boolean;
  ariaLabel?: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
}>();
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-checked="modelValue"
    :aria-label="ariaLabel"
    :disabled="disabled"
    class="gda-switch"
    :class="{ 'is-on': modelValue }"
    @click="emit('update:modelValue', !modelValue)"
  >
    <span class="gda-switch-thumb" />
  </button>
</template>

<style scoped>
.gda-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 34px;
  height: 20px;
  padding: 2px;
  border-radius: var(--radius-full);
  border: 1px solid var(--ds-border-strong);
  background: var(--ds-bg-tertiary);
  flex-shrink: 0;
  transition:
    background-color 160ms var(--ease-out-expo),
    border-color 160ms var(--ease-out-expo);
}

.gda-switch.is-on {
  background: var(--ds-purple);
  border-color: var(--ds-purple);
}

.gda-switch-thumb {
  width: 14px;
  height: 14px;
  border-radius: var(--radius-full);
  background: #ffffff;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.28);
  transform: translateX(0);
  transition: transform 180ms var(--ease-out-expo);
}

.gda-switch.is-on .gda-switch-thumb {
  transform: translateX(14px);
}
</style>
