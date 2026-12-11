<script setup lang="ts">
import { computed, ref } from 'vue';
import {
  Check,
  Copy,
  ExternalLink,
  Music2,
  RefreshCw,
  Rocket,
  ShieldCheck,
  XCircle,
} from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import Progress from '@/components/ui/Progress.vue';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { openExternalUrl, type ResolvedTrackRow } from '@/services/platform.ts';
import { estimatePublishQuota, formatDuration } from '@/utils/parserPreview.ts';

const gen = useGeneratorStore();
const playlistStore = usePlaylistStore();
const authStore = useAuthStore();

const filterTab = ref<'all' | 'matched' | 'skipped' | 'duplicates'>('all');
const editingLine = ref<number | null>(null);
const editText = ref('');
const retryingLine = ref<number | null>(null);
const copiedSkipped = ref(false);

const filteredRows = computed(() => {
  if (filterTab.value === 'matched') {
    return gen.resolvedRows.filter((r) => r.status === 'matched');
  }
  if (filterTab.value === 'skipped') {
    return gen.resolvedRows.filter((r) => r.status === 'skipped');
  }
  if (filterTab.value === 'duplicates') {
    return gen.resolvedRows.filter((r) => r.status === 'duplicateInPlaylist');
  }
  return gen.resolvedRows;
});

const estimatedPublishUnits = computed(() =>
  estimatePublishQuota(
    gen.mode === 'new',
    gen.includedMatchedRows.length,
    false,
    gen.appendPlaylistItemCount
  )
);

const exceedsQuota = computed(
  () => estimatedPublishUnits.value > playlistStore.quota.remainingUnits
);

function startEditRow(row: ResolvedTrackRow) {
  editingLine.value = row.lineNumber;
  editText.value = row.raw;
}

async function submitRetry(row: ResolvedTrackRow) {
  if (!editText.value.trim()) return;
  retryingLine.value = row.lineNumber;
  try {
    await gen.retrySingleLine(row.lineNumber, editText.value.trim());
    editingLine.value = null;
  } finally {
    retryingLine.value = null;
  }
}

async function copySkippedList() {
  const text = gen.skippedRows.map((r) => r.raw).join('\n');
  if (!text) return;
  await navigator.clipboard.writeText(text);
  copiedSkipped.value = true;
  setTimeout(() => {
    copiedSkipped.value = false;
  }, 1800);
}
</script>

<template>
  <section
    v-if="gen.resolving || gen.resolvedRows.length > 0"
    class="rounded-2xl border border-[var(--border)] bg-[var(--card)] p-5 shadow-xs space-y-4"
  >
    <!-- Header & Progress -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-base font-semibold">Resolve & Review Workbench</h2>
        <p class="text-xs text-[var(--muted-foreground)]">
          {{ gen.resolveStatusMessage || 'Inspect strict ATV matches before publishing.' }}
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <Badge tone="success">Matched: {{ gen.includedMatchedRows.length }}</Badge>
        <Badge tone="danger">Skipped: {{ gen.skippedRows.length }}</Badge>
        <Badge v-if="gen.duplicateInPlaylistRows.length > 0" tone="warning">
          Already in Playlist: {{ gen.duplicateInPlaylistRows.length }}
        </Badge>
        <Button
          v-if="gen.skippedRows.length > 0"
          variant="outline"
          size="sm"
          @click="copySkippedList"
        >
          <Check v-if="copiedSkipped" class="h-3.5 w-3.5 text-emerald-500" />
          <Copy v-else class="h-3.5 w-3.5" />
          {{ copiedSkipped ? 'Copied!' : 'Copy Skipped' }}
        </Button>
      </div>
    </div>

    <Progress
      v-if="gen.resolving"
      :value="gen.resolveProgressCompleted"
      :max="Math.max(1, gen.resolveProgressTotal)"
    />

    <!-- Filter Chips -->
    <div class="flex flex-wrap items-center gap-1.5 border-b border-[var(--border)] pb-3">
      <button
        v-for="tab in [
          { key: 'all', label: `All (${gen.resolvedRows.length})` },
          { key: 'matched', label: `Matched (${gen.resolvedRows.filter((r) => r.status === 'matched').length})` },
          { key: 'skipped', label: `Skipped (${gen.skippedRows.length})` },
          { key: 'duplicates', label: `Duplicates (${gen.duplicateInPlaylistRows.length})` },
        ] as const"
        :key="tab.key"
        type="button"
        :class="[
          'rounded-lg px-3 py-1 text-xs font-medium transition-colors cursor-pointer',
          filterTab === tab.key
            ? 'bg-[var(--primary)] text-white'
            : 'bg-[var(--muted)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
        ]"
        @click="filterTab = tab.key"
      >
        {{ tab.label }}
      </button>
    </div>

    <!-- Track Rows -->
    <div class="divide-y divide-[var(--border)] max-h-[480px] overflow-y-auto">
      <div
        v-for="row in filteredRows"
        :key="`${row.lineNumber}-${row.raw}`"
        class="flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:justify-between"
      >
        <div class="flex items-start gap-3 min-w-0">
          <input
            v-if="row.status === 'matched'"
            type="checkbox"
            :checked="row.included"
            class="mt-1.5 h-4 w-4 accent-rose-600 cursor-pointer"
            @change="gen.toggleRowIncluded(row.lineNumber)"
          />
          <XCircle v-else class="mt-1 h-4 w-4 shrink-0 text-red-500" />

          <img
            v-if="row.selected?.thumbnailUrl"
            :src="row.selected.thumbnailUrl"
            alt="Album art"
            class="h-11 w-11 shrink-0 rounded-lg object-cover border border-[var(--border)]"
          />
          <div
            v-else
            class="flex h-11 w-11 shrink-0 items-center justify-center rounded-lg bg-[var(--muted)] text-[var(--muted-foreground)]"
          >
            <Music2 class="h-5 w-5" />
          </div>

          <div class="min-w-0 space-y-1">
            <div class="text-xs text-[var(--muted-foreground)] truncate">
              #{{ row.lineNumber }} · Input: <span class="font-mono">{{ row.raw }}</span>
            </div>

            <template v-if="row.selected">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-medium text-sm truncate">{{ row.selected.title }}</span>
                <span class="text-xs text-[var(--muted-foreground)]">
                  by {{ row.selected.artists.join(', ') }}
                </span>
                <span v-if="row.selected.album" class="text-xs text-[var(--muted-foreground)]">
                  · {{ row.selected.album }}
                </span>
                <span class="text-xs font-mono text-[var(--muted-foreground)]">
                  {{ formatDuration(row.selected.durationSec) }}
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-1.5">
                <Badge tone="accent">ATV Studio</Badge>
                <Badge v-if="row.selected.isTopicChannel" tone="neutral">Topic Channel</Badge>
                <Badge v-if="row.selected.autoGeneratedVerified === true" tone="success">
                  <ShieldCheck class="h-3 w-3" />
                  Verified Auto-Generated
                </Badge>
                <Badge v-if="row.fromCache" tone="neutral">Cached</Badge>
                <span class="text-[11px] text-[var(--muted-foreground)]">
                  {{ Math.round(row.selected.confidence * 100) }}% match
                </span>
              </div>
            </template>

            <template v-else>
              <div class="text-xs font-medium text-red-600 dark:text-red-400">
                {{ row.skipMessage || 'Skipped' }}
              </div>
              <div v-if="row.topRejected" class="text-[11px] text-[var(--muted-foreground)]">
                Top candidate rejected: "{{ row.topRejected.title }}" ({{ row.topRejected.musicVideoType }})
              </div>
            </template>

            <!-- Inline edit form for skipped lines -->
            <div v-if="editingLine === row.lineNumber" class="mt-2 flex items-center gap-2">
              <input
                v-model="editText"
                type="text"
                class="w-72 rounded-lg border border-[var(--input)] bg-[var(--background)] px-2.5 py-1 text-xs"
                placeholder="Artist - Title"
                @keyup.enter="submitRetry(row)"
              />
              <Button
                size="sm"
                :disabled="retryingLine === row.lineNumber"
                @click="submitRetry(row)"
              >
                <RefreshCw class="h-3 w-3" />
                Retry
              </Button>
              <Button variant="ghost" size="sm" @click="editingLine = null">Cancel</Button>
            </div>
          </div>
        </div>

        <!-- Right-hand actions -->
        <div class="flex items-center gap-2 shrink-0 pl-7 sm:pl-0">
          <select
            v-if="row.selected && row.alternatives.length > 0"
            :value="row.selected.videoId"
            class="max-w-52 rounded-lg border border-[var(--input)] bg-[var(--background)] px-2 py-1 text-xs"
            @change="gen.swapCandidate(row.lineNumber, ($event.target as HTMLSelectElement).value)"
          >
            <option :value="row.selected.videoId">
              {{ row.selected.title }} ({{ row.selected.album || 'Primary' }})
            </option>
            <option
              v-for="alt in row.alternatives"
              :key="alt.videoId"
              :value="alt.videoId"
            >
              Swap: {{ alt.title }} ({{ alt.album || formatDuration(alt.durationSec) }})
            </option>
          </select>

          <Button
            v-if="row.status === 'skipped' && editingLine !== row.lineNumber"
            variant="outline"
            size="sm"
            @click="startEditRow(row)"
          >
            Fix & Retry
          </Button>
        </div>
      </div>
    </div>

    <!-- Publish Bar -->
    <div
      v-if="!gen.resolving && gen.resolvedRows.length > 0"
      class="flex flex-col gap-3 rounded-xl border border-[var(--border)] bg-[var(--muted)]/60 p-4 sm:flex-row sm:items-center sm:justify-between"
    >
      <div class="space-y-1 text-xs">
        <div>
          Ready to publish
          <span class="font-semibold">{{ gen.includedMatchedRows.length }}</span> tracks ·
          Estimated API cost:
          <span class="font-semibold">{{ estimatedPublishUnits.toLocaleString() }} units</span>
        </div>
        <div v-if="exceedsQuota" class="font-medium text-amber-600 dark:text-amber-400">
          Warning: Exceeds remaining daily quota ({{ playlistStore.quota.remainingUnits.toLocaleString() }} units). Remaining tracks will be saved in History for resume.
        </div>
        <div v-if="!authStore.status.connected" class="font-medium text-rose-600 dark:text-rose-400">
          Connect your Google account in Settings to publish to YouTube Music.
        </div>
      </div>

      <Button
        size="lg"
        :disabled="gen.publishing || gen.includedMatchedRows.length === 0 || !authStore.status.connected"
        @click="gen.publishNow"
      >
        <Rocket class="h-4 w-4" />
        {{
          gen.publishing
            ? `Publishing (${gen.publishProgressCompleted}/${gen.publishProgressTotal})...`
            : gen.mode === 'new'
              ? 'Publish Playlist to YouTube Music'
              : 'Append Tracks to Playlist'
        }}
      </Button>
    </div>

    <!-- Live Publish Progress / Completion Card -->
    <div v-if="gen.publishing" class="space-y-2">
      <Progress
        :value="gen.publishProgressCompleted"
        :max="Math.max(1, gen.publishProgressTotal)"
        tone="success"
      />
      <p class="text-xs text-[var(--muted-foreground)]">{{ gen.publishStatusMessage }}</p>
    </div>

    <div
      v-if="gen.publishResult"
      class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4"
    >
      <div class="space-y-1">
        <div class="text-sm font-semibold text-emerald-700 dark:text-emerald-300">
          {{
            gen.publishResult.quotaExhausted
              ? `Partially Published (${gen.publishResult.addedCount} added, ${gen.publishResult.pendingCount} saved for resume)`
              : `Published "${gen.publishResult.playlistTitle}" (${gen.publishResult.addedCount} tracks added)`
          }}
        </div>
        <div class="text-xs text-[var(--muted-foreground)]">
          Duplicates skipped: {{ gen.publishResult.duplicateSkippedCount }} · Quota used:
          {{ gen.publishResult.quotaUsed.toLocaleString() }} units
        </div>
      </div>

      <Button variant="primary" size="sm" @click="openExternalUrl(gen.publishResult.playlistUrl)">
        <ExternalLink class="h-3.5 w-3.5" />
        Open in YouTube Music
      </Button>
    </div>
  </section>
</template>
