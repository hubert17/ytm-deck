<script setup lang="ts">
import { computed } from 'vue';
import { cn } from '@/lib/utils';

const props = withDefaults(
  defineProps<{
    tone?: 'neutral' | 'info' | 'success' | 'warning' | 'danger' | 'accent';
  }>(),
  {
    tone: 'neutral',
  }
);

const toneClass = computed(() => {
  switch (props.tone) {
    case 'info':
      return 'bg-[var(--info-bg)] text-[var(--info-fg)] border-[var(--info-border)]';
    case 'success':
      return 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400 border-emerald-500/30';
    case 'warning':
      return 'bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30';
    case 'danger':
      return 'bg-red-500/15 text-red-600 dark:text-red-400 border-red-500/30';
    case 'accent':
      return 'bg-[var(--accent-bg)] text-[var(--accent-fg)] border-[var(--accent-border)]';
    default:
      return 'bg-[var(--muted)] text-[var(--muted-foreground)] border-[var(--border)]';
  }
});
</script>

<template>
  <span :class="cn('inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-xs font-medium', toneClass)">
    <slot />
  </span>
</template>
