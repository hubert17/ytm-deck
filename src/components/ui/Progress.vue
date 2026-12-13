<script setup lang="ts">
import { computed } from 'vue';

const props = withDefaults(
  defineProps<{
    value: number;
    max?: number;
    tone?: 'primary' | 'info' | 'success' | 'warning' | 'danger';
  }>(),
  {
    max: 100,
    tone: 'info',
  }
);

const pct = computed(() => {
  if (props.max <= 0) return 0;
  return Math.max(0, Math.min(100, (props.value / props.max) * 100));
});

const fillClass = computed(() => {
  switch (props.tone) {
    case 'info':
      return 'bg-[var(--info)]';
    case 'success':
      return 'bg-emerald-500';
    case 'warning':
      return 'bg-amber-500';
    case 'danger':
      return 'bg-red-500';
    default:
      return 'bg-[var(--primary)]';
  }
});
</script>

<template>
  <div class="h-2 w-full overflow-hidden rounded-full bg-[var(--muted)]">
    <div
      :class="['h-full transition-all duration-300', fillClass]"
      :style="{ width: `${pct}%` }"
    />
  </div>
</template>
