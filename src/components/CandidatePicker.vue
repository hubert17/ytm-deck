<script setup lang="ts">
import { computed } from 'vue';
import { ExternalLink } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import { openExternalUrl, type TrackCandidate } from '@/services/platform.ts';
import { buildCandidateOptions } from '@/utils/candidateLabels.ts';

const props = defineProps<{
  candidates: TrackCandidate[];
  selectedId: string;
  ariaLabel?: string;
}>();

const emit = defineEmits<{
  (e: 'update:selectedId', videoId: string): void;
}>();

const options = computed(() => buildCandidateOptions(props.candidates));

const selectedCandidate = computed(() => {
  return (
    props.candidates.find((c) => c.videoId === props.selectedId) ??
    props.candidates[0] ??
    null
  );
});
</script>

<template>
  <div class="w-full sm:w-72 min-w-0 space-y-1">
    <div class="flex items-center gap-1.5">
      <select
        :value="selectedCandidate?.videoId ?? ''"
        :aria-label="ariaLabel || 'Select video version'"
        class="min-w-0 flex-1 h-8 rounded-lg border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-2 py-1 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
        @change="emit('update:selectedId', ($event.target as HTMLSelectElement).value)"
      >
        <option v-for="opt in options" :key="opt.videoId" :value="opt.videoId">
          {{ opt.label }}
        </option>
      </select>
      <Button
        v-if="selectedCandidate"
        variant="ghost"
        size="icon"
        class="h-8 w-8 shrink-0"
        title="Open on YouTube"
        aria-label="Open on YouTube"
        @click="openExternalUrl(`https://www.youtube.com/watch?v=${selectedCandidate.videoId}`)"
      >
        <ExternalLink class="h-3.5 w-3.5" />
      </Button>
    </div>
    <p
      class="h-8 leading-4 text-[11px] text-[var(--muted-foreground)] line-clamp-2 break-words text-left"
      :title="selectedCandidate?.title ?? ''"
    >
      {{ selectedCandidate?.title ?? '' }}
    </p>
  </div>
</template>
