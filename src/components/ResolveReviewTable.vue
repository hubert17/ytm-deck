<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import {
  Check,
  Copy,
  CopyCheck,
  Download,
  ExternalLink,
  FolderOpen,
  Loader2,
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
import { useDownloadStore } from '@/stores/downloadStore.ts';
import { isDesktopHostRef, openExternalUrl, revealDownloadFolder, type ResolvedTrackRow } from '@/services/platform.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { estimatePublishQuota, formatDuration } from '@/utils/parserPreview.ts';
import { useTransientFlag } from '@/utils/useTransientFlag.ts';

const emit = defineEmits<{
  (e: 'navigateDownloads'): void;
}>();

const gen = useGeneratorStore();
const playlistStore = usePlaylistStore();
const authStore = useAuthStore();
const downloadStore = useDownloadStore();

const filterTab = ref<'all' | 'matched' | 'skipped' | 'duplicates'>('all');
const editingLine = ref<number | null>(null);
const editText = ref('');
const editInputRef = ref<HTMLInputElement | null>(null);
const retryingLine = ref<number | null>(null);
const { active: copiedSkipped, trigger: triggerCopiedSkipped } = useTransientFlag(1800);

const filterTabs = computed(
  () =>
    [
      { key: 'all', label: `All (${gen.rowCounts.total})` },
      { key: 'matched', label: `Matched (${gen.rowCounts.matched})` },
      { key: 'skipped', label: `Skipped (${gen.rowCounts.skipped})` },
      { key: 'duplicates', label: `Duplicates (${gen.rowCounts.duplicate})` },
    ] as const
);

const allMatchedSelected = computed(
  () => gen.rowCounts.matched > 0 && gen.rowCounts.includedMatched === gen.rowCounts.matched
);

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
    gen.rowCounts.includedMatched,
    false,
    gen.appendPlaylistItemCount
  )
);

const exceedsQuota = computed(
  () => estimatedPublishUnits.value > playlistStore.quota.remainingUnits
);

async function startEditRow(row: ResolvedTrackRow) {
  editingLine.value = row.lineNumber;
  editText.value = row.raw;
  await nextTick();
  editInputRef.value?.focus();
}

async function submitRetry(row: ResolvedTrackRow) {
  if (!editText.value.trim()) return;
  retryingLine.value = row.lineNumber;
  try {
    await gen.retrySingleLine(row.lineNumber, editText.value.trim());
    editingLine.value = null;
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  } finally {
    retryingLine.value = null;
  }
}

async function copySkippedList() {
  const text = gen.skippedRows.map((r) => r.raw).join('\n');
  if (!text) return;
  try {
    await copyTextToClipboard(text);
    triggerCopiedSkipped();
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  }
}

const activeDownloadBatch = computed(() => {
  if (!gen.activeDownloadBatchId) return null;
  return downloadStore.batches.find((b) => b.id === gen.activeDownloadBatchId) ?? null;
});

async function handleDownloadOpus() {
  await gen.downloadResolvedNow();
}

async function handlePublishAndDownload() {
  await gen.publishAndDownloadNow();
}

async function openDownloadedFolder(path: string) {
  try {
    await revealDownloadFolder(path);
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <section
    v-if="gen.resolving || gen.resolvedRows.length > 0"
    class="rounded-2xl border border-[var(--border)] bg-[var(--card)] p-3.5 sm:p-5 shadow-xs space-y-4"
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
        <Badge tone="success">Matched: {{ gen.rowCounts.includedMatched }}</Badge>
        <Badge tone="danger">Skipped: {{ gen.rowCounts.skipped }}</Badge>
        <Badge v-if="gen.rowCounts.duplicate > 0" tone="warning">
          Already in Playlist: {{ gen.rowCounts.duplicate }}
        </Badge>
        <Button
          v-if="gen.rowCounts.skipped > 0"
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

    <!-- Filter Chips & Bulk Selection -->
    <div class="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border)] pb-3">
      <div class="flex w-full sm:w-auto items-center gap-1.5 overflow-x-auto pb-0.5">
        <button
          v-for="tab in filterTabs"
          :key="tab.key"
          type="button"
          :class="[
            'whitespace-nowrap shrink-0 rounded-lg px-3 py-1 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/50 cursor-pointer',
            filterTab === tab.key
              ? 'bg-[var(--primary)] text-white'
              : 'bg-[var(--muted)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
          @click="filterTab = tab.key"
        >
          {{ tab.label }}
        </button>
      </div>

      <Button
        v-if="gen.rowCounts.matched > 0"
        variant="ghost"
        size="sm"
        @click="gen.setAllMatchedIncluded(!allMatchedSelected)"
      >
        {{ allMatchedSelected ? 'Deselect All' : 'Select All' }}
      </Button>
    </div>

    <!-- Track Rows -->
    <div
      v-if="filteredRows.length === 0"
      class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/40 p-5 text-center text-xs text-[var(--muted-foreground)]"
    >
      No tracks in this filter category.
    </div>

    <div v-else class="divide-y divide-[var(--border)] max-h-[480px] overflow-y-auto">
      <div
        v-for="row in filteredRows"
        :key="row.lineNumber"
        :class="[
          'flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:justify-between transition-opacity',
          row.status === 'matched' && !row.included && 'opacity-60',
        ]"
      >
        <div class="flex items-start gap-3 min-w-0">
          <input
            v-if="row.status === 'matched'"
            type="checkbox"
            :checked="row.included"
            :aria-label="`Include ${row.selected?.title || row.raw}`"
            class="mt-1.5 h-4 w-4 accent-rose-600 cursor-pointer"
            @change="gen.toggleRowIncluded(row.lineNumber)"
          />
          <CopyCheck
            v-else-if="row.status === 'duplicateInPlaylist'"
            class="mt-1 h-4 w-4 shrink-0 text-amber-500"
          />
          <XCircle v-else class="mt-1 h-4 w-4 shrink-0 text-red-500" />

          <img
            v-if="row.selected?.thumbnailUrl"
            :src="row.selected.thumbnailUrl"
            alt="Album art"
            loading="lazy"
            decoding="async"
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
                <Badge v-if="row.status === 'duplicateInPlaylist'" tone="warning">
                  Already in Playlist
                </Badge>
                <Badge v-else tone="accent">ATV Studio</Badge>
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
            <div v-if="editingLine === row.lineNumber" class="mt-2 flex flex-wrap items-center gap-2">
              <input
                ref="editInputRef"
                v-model="editText"
                type="text"
                aria-label="Edit track line"
                class="w-full min-w-0 flex-1 sm:w-72 sm:flex-none rounded-lg border border-[var(--input)] bg-[var(--background)] px-2.5 py-1 text-sm sm:text-xs focus:outline-none focus:ring-2 focus:ring-rose-500/50"
                placeholder="Artist - Title"
                @keyup.enter="submitRetry(row)"
                @keyup.escape="editingLine = null"
              />
              <Button
                size="sm"
                :disabled="retryingLine === row.lineNumber"
                @click="submitRetry(row)"
              >
                <RefreshCw :class="['h-3 w-3', retryingLine === row.lineNumber && 'animate-spin']" />
                {{ retryingLine === row.lineNumber ? 'Retrying...' : 'Retry' }}
              </Button>
              <Button variant="ghost" size="sm" @click="editingLine = null">Cancel</Button>
            </div>
          </div>
        </div>

        <!-- Right-hand actions -->
        <div class="flex flex-wrap items-center gap-2 w-full sm:w-auto sm:shrink-0 pl-0">
          <select
            v-if="row.selected && row.alternatives.length > 0"
            :value="row.selected.videoId"
            aria-label="Select alternative match"
            class="w-full sm:w-auto sm:max-w-52 min-w-0 rounded-lg border border-[var(--input)] bg-[var(--background)] px-2 py-1 text-sm sm:text-xs focus:outline-none focus:ring-2 focus:ring-rose-500/50"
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
      class="sticky bottom-[calc(4.5rem+env(safe-area-inset-bottom))] md:bottom-3 z-20 flex flex-col gap-3 rounded-xl border border-[var(--border)] bg-[var(--card)]/95 backdrop-blur-md p-3.5 sm:p-4 shadow-md sm:flex-row sm:items-center sm:justify-between"
    >
      <div class="space-y-1 text-xs">
        <div>
          Ready to publish
          <span class="font-semibold">{{ gen.rowCounts.includedMatched }}</span> tracks ·
          Estimated API cost:
          <span class="font-semibold">{{ estimatedPublishUnits.toLocaleString() }} units</span>
        </div>
        <div v-if="exceedsQuota" class="font-medium text-amber-700 dark:text-amber-300">
          Warning: Exceeds remaining daily quota ({{ playlistStore.quota.remainingUnits.toLocaleString() }} units). Remaining tracks will be saved in History for resume.
        </div>
        <div v-if="!authStore.status.connected" class="text-[var(--muted-foreground)]">
          Google account disconnected — you can still <strong>Publish to Poordooytify</strong> locally with 0 quota.
        </div>
      </div>

      <div class="grid grid-cols-1 gap-2 sm:flex sm:flex-wrap sm:items-center">
        <Button
          variant="outline"
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.startingDownload || gen.rowCounts.includedMatched === 0"
          @click="handleDownloadOpus"
        >
          <Loader2 v-if="gen.startingDownload" class="h-4 w-4 animate-spin" />
          <Download v-else class="h-4 w-4" />
          Publish to Poordooytify ({{ gen.rowCounts.includedMatched }})
        </Button>

        <Button
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.publishing || gen.rowCounts.includedMatched === 0 || !authStore.status.connected"
          @click="gen.publishNow"
        >
          <Loader2 v-if="gen.publishing" class="h-4 w-4 animate-spin" />
          <Rocket v-else class="h-4 w-4" />
          {{
            gen.publishing
              ? `Publishing (${gen.publishProgressCompleted}/${gen.publishProgressTotal})...`
              : gen.mode === 'new'
                ? 'Publish to YouTube Music'
                : 'Append to Playlist'
          }}
        </Button>

        <Button
          v-if="authStore.status.connected"
          variant="secondary"
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.publishing || gen.startingDownload || gen.rowCounts.includedMatched === 0"
          @click="handlePublishAndDownload"
        >
          <Download class="h-4 w-4" />
          Publish to Both
        </Button>
      </div>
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

    <!-- Inline Active Download Banner -->
    <div
      v-if="activeDownloadBatch"
      class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-3.5"
    >
      <div class="min-w-0 flex-1 space-y-1.5">
        <div class="flex flex-wrap items-center gap-2 text-xs">
          <span class="font-semibold">Poordooytify Sync: {{ activeDownloadBatch.playlistName }}</span>
          <Badge tone="neutral">
            {{ activeDownloadBatch.completedCount + activeDownloadBatch.skippedCount }} /
            {{ activeDownloadBatch.totalTracks }} ready
            <template v-if="activeDownloadBatch.failedCount > 0">
              · {{ activeDownloadBatch.failedCount }} failed
            </template>
          </Badge>
          <Badge v-if="activeDownloadBatch.m3u8Path" tone="success">.m3u8 saved</Badge>
        </div>
        <Progress
          :value="activeDownloadBatch.completedCount + activeDownloadBatch.skippedCount + activeDownloadBatch.failedCount"
          :max="Math.max(1, activeDownloadBatch.totalTracks)"
        />
      </div>

      <div class="flex flex-wrap items-center gap-2 shrink-0">
        <Button
          v-if="isDesktopHostRef && activeDownloadBatch.status !== 'preparingTools'"
          variant="outline"
          size="sm"
          @click="openDownloadedFolder(activeDownloadBatch.targetDir)"
        >
          <FolderOpen class="h-3.5 w-3.5" />
          Open Folder
        </Button>
        <Button variant="secondary" size="sm" @click="emit('navigateDownloads')">
          View in Poordooytify
        </Button>
      </div>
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

      <div class="flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" :disabled="gen.startingDownload" @click="handleDownloadOpus">
          <Download class="h-3.5 w-3.5" />
          Publish to Poordooytify
        </Button>
        <Button variant="primary" size="sm" @click="openExternalUrl(gen.publishResult.playlistUrl)">
          <ExternalLink class="h-3.5 w-3.5" />
          Open in YouTube Music
        </Button>
      </div>
    </div>
  </section>
</template>
