<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  Check,
  CheckCircle2,
  Copy,
  CopyCheck,
  Download,
  ExternalLink,
  Film,
  FolderOpen,
  Loader2,
  Music2,
  Rocket,
  RotateCcw,
  ShieldCheck,
  Trash2,
  X,
  XCircle,
} from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import Progress from '@/components/ui/Progress.vue';
import CandidatePicker from '@/components/CandidatePicker.vue';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { useDownloadStore } from '@/stores/downloadStore.ts';
import { isDesktopHostRef, openExternalUrl, revealDownloadFolder, type ResolvedTrackRow } from '@/services/platform.ts';
import { isPoordooytifyPlugin, pluginUsername, stripOwnerSuffix } from '@/utils/clientContext.ts';
import { CATEGORY_OPTION_GROUPS, formatCategoryLabel } from '@/utils/categories.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { estimatePublishQuota, formatDuration } from '@/utils/parserPreview.ts';
import { useTransientFlag } from '@/utils/useTransientFlag.ts';

const props = withDefaults(
  defineProps<{
    variant?: 'full' | 'skipped';
  }>(),
  {
    variant: 'full',
  }
);

const emit = defineEmits<{
  (e: 'navigateDownloads'): void;
  (e: 'close'): void;
}>();

const isSkippedVariant = computed(() => props.variant === 'skipped');

const gen = useGeneratorStore();
const playlistStore = usePlaylistStore();
const authStore = useAuthStore();
const downloadStore = useDownloadStore();

type FilterTabKey = 'all' | 'matched' | 'skipped' | 'duplicates';

const filterTab = ref<FilterTabKey>('all');
const selectedFallbackByLine = ref<Record<number, string>>({});
const { active: copiedSkipped, trigger: triggerCopiedSkipped } = useTransientFlag(1800);

function getSelectedFallbackId(row: ResolvedTrackRow): string {
  const saved = selectedFallbackByLine.value[row.lineNumber];
  const alts = row.videoAlternatives ?? [];
  if (saved && alts.some((a) => a.videoId === saved)) {
    return saved;
  }
  return alts[0]?.videoId ?? '';
}

function setSelectedFallbackId(lineNumber: number, videoId: string) {
  selectedFallbackByLine.value = { ...selectedFallbackByLine.value, [lineNumber]: videoId };
}

function candidateTypeLabel(cand: ResolvedTrackRow['selected']): string {
  if (!cand) return '';
  if (cand.musicVideoType === 'MUSIC_VIDEO_TYPE_ATV') {
    return isPoordooytifyPlugin ? 'Studio Master' : 'ATV Studio';
  }
  const kind = cand.musicVideoType === 'MUSIC_VIDEO_TYPE_OMV' ? 'Music Video' : 'Lyrics / Video';
  return cand.viewCountText ? `${kind} · ${cand.viewCountText}` : kind;
}

const reviewSkippedRows = computed(() => {
  const lineSet = new Set(gen.reviewSkippedLines);
  return gen.resolvedRows.filter((r) => lineSet.has(r.lineNumber));
});

const skippedInReviewCount = computed(
  () => reviewSkippedRows.value.filter((r) => r.status === 'skipped').length
);

const acceptedInReviewCount = computed(
  () => reviewSkippedRows.value.filter((r) => r.status === 'matched').length
);

const pendingSkippedAddCount = computed(() =>
  gen.canSilentAppend ? gen.pendingAppendRows.length : gen.rowCounts.includedMatched
);

const filterTabs = computed(() => {
  const tabs: Array<{ key: FilterTabKey; label: string }> = [];
  if (gen.rowCounts.total > 0) {
    tabs.push({ key: 'all', label: `All (${gen.rowCounts.total})` });
  }
  if (gen.rowCounts.matched > 0) {
    tabs.push({ key: 'matched', label: `Matched (${gen.rowCounts.matched})` });
  }
  if (gen.rowCounts.skipped > 0) {
    tabs.push({ key: 'skipped', label: `Skipped (${gen.rowCounts.skipped})` });
  }
  if (gen.rowCounts.duplicate > 0) {
    tabs.push({ key: 'duplicates', label: `Duplicates (${gen.rowCounts.duplicate})` });
  }
  return tabs;
});

watch(filterTabs, (tabs) => {
  if (!tabs.some((t) => t.key === filterTab.value)) {
    filterTab.value = 'all';
  }
});

const allMatchedSelected = computed(
  () => gen.rowCounts.matched > 0 && gen.rowCounts.includedMatched === gen.rowCounts.matched
);

const filteredRows = computed(() => {
  if (isSkippedVariant.value) {
    return reviewSkippedRows.value;
  }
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

function filterChipClass(
  key: 'all' | 'matched' | 'skipped' | 'duplicates',
  active: boolean
): string {
  switch (key) {
    case 'matched':
      return active
        ? 'border-emerald-600 bg-emerald-600 text-white'
        : 'border-emerald-500/35 bg-emerald-500/10 text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300';
    case 'skipped':
      return active
        ? 'border-red-600 bg-red-600 text-white'
        : 'border-red-500/35 bg-red-500/10 text-red-600 hover:bg-red-500/20 dark:text-red-400';
    case 'duplicates':
      return active
        ? 'border-amber-500 bg-amber-500 text-white'
        : 'border-amber-500/35 bg-amber-500/10 text-amber-700 hover:bg-amber-500/20 dark:text-amber-300';
    default:
      return active
        ? 'border-[var(--primary)] bg-[var(--primary)] text-[var(--primary-foreground)]'
        : 'border-[var(--border)] bg-[var(--muted)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]';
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

const isDownloadBatchActive = computed(() =>
  Boolean(
    activeDownloadBatch.value &&
      (activeDownloadBatch.value.status === 'preparingTools' ||
        activeDownloadBatch.value.status === 'running')
  )
);

const downloadDoneCount = computed(() => {
  const b = activeDownloadBatch.value;
  if (!b) return 0;
  return b.completedCount + b.skippedCount + b.failedCount;
});

const isSelectionAlreadyPublished = computed(() =>
  Boolean(
    activeDownloadBatch.value &&
      gen.lastPublishedDownloadSignature === gen.currentDownloadSignature &&
      (activeDownloadBatch.value.status === 'completed' ||
        activeDownloadBatch.value.status === 'completedWithErrors')
  )
);

async function handleDownloadOpus() {
  const batch = await gen.requestDownloadResolved();
  if (batch) {
    emit('navigateDownloads');
  }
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
    class="border-t border-[var(--border)] pt-5 sm:rounded-2xl sm:border sm:border-[var(--border)] sm:bg-[var(--card)] sm:p-5 sm:shadow-xs space-y-4"
  >
    <!-- Header & Progress -->
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-base font-semibold">
          {{
            isSkippedVariant
              ? 'Skipped Track Review'
              : isPoordooytifyPlugin
                ? 'Track Review'
                : 'Resolve & Review Workbench'
          }}
        </h2>
        <p class="text-xs text-[var(--muted-foreground)]">
          <template v-if="isSkippedVariant">
            {{ skippedInReviewCount }} skipped · {{ acceptedInReviewCount }} accepted
          </template>
          <template v-else>
            {{
              gen.resolving
                ? gen.resolveStatusMessage
                : gen.resolvedRows.length > 0
                  ? `Matched ${gen.rowCounts.includedMatched} of ${gen.rowCounts.total} tracks.`
                  : isPoordooytifyPlugin
                    ? 'Inspect matched studio tracks before publishing.'
                    : 'Inspect strict ATV matches before publishing.'
            }}
          </template>
        </p>
      </div>

      <Button
        v-if="isSkippedVariant"
        variant="ghost"
        size="icon"
        class="h-8 w-8 shrink-0"
        aria-label="Close skipped track review"
        title="Close"
        @click="emit('close')"
      >
        <X class="h-4 w-4" />
      </Button>

      <div
        v-else-if="!isPoordooytifyPlugin && gen.rowCounts.skipped > 0"
        class="flex flex-wrap items-center gap-2"
      >
        <Button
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
    <div v-if="!isSkippedVariant" class="border-b border-[var(--border)] pb-3">
      <div class="flex w-full flex-wrap items-center gap-1.5">
        <button
          v-for="tab in filterTabs"
          :key="tab.key"
          type="button"
          :class="[
            'whitespace-nowrap shrink-0 rounded-full border px-3 py-1 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)] cursor-pointer',
            filterChipClass(tab.key, filterTab === tab.key),
          ]"
          @click="filterTab = tab.key"
        >
          {{ tab.label }}
        </button>

        <button
          v-if="gen.rowCounts.matched > 0"
          type="button"
          class="whitespace-nowrap shrink-0 rounded-full border border-[var(--border)] bg-[var(--card)] sm:bg-[var(--background)] px-3 py-1 text-xs font-medium text-[var(--muted-foreground)] hover:bg-[var(--muted)] hover:text-[var(--foreground)] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)] cursor-pointer"
          @click="gen.setAllMatchedIncluded(!allMatchedSelected)"
        >
          {{ allMatchedSelected ? 'Deselect All' : 'Select All' }}
        </button>
      </div>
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
          <CheckCircle2
            v-if="isSkippedVariant && row.status === 'matched'"
            class="mt-1 h-4 w-4 shrink-0 text-emerald-500"
          />
          <input
            v-else-if="row.status === 'matched'"
            type="checkbox"
            :checked="row.included"
            :aria-label="`Include ${row.selected?.title || row.raw}`"
            class="mt-1.5 h-4 w-4 accent-[var(--primary)] cursor-pointer"
            @change="gen.toggleRowIncluded(row.lineNumber)"
          />
          <CopyCheck
            v-else-if="row.status === 'duplicateInPlaylist'"
            class="mt-1 h-4 w-4 shrink-0 text-amber-500"
          />
          <XCircle v-else class="mt-1 h-4 w-4 shrink-0 text-red-500" />

          <img
            v-if="row.selected?.thumbnailUrl || row.topRejected?.thumbnailUrl"
            :src="row.selected?.thumbnailUrl || row.topRejected?.thumbnailUrl || undefined"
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

            <div v-if="row.status === 'skipped'" class="text-xs font-medium text-red-600 dark:text-red-400">
              {{ row.skipMessage || 'Skipped' }}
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
              <div v-if="row.status !== 'skipped'" class="flex flex-wrap items-center gap-1.5">
                <Badge v-if="row.status === 'duplicateInPlaylist'" tone="warning">
                  Already in Playlist
                </Badge>
                <Badge
                  v-else
                  :tone="row.selected.musicVideoType === 'MUSIC_VIDEO_TYPE_ATV' ? 'accent' : 'warning'"
                >
                  {{ candidateTypeLabel(row.selected) }}
                </Badge>
                <Badge tone="neutral">
                  {{ formatCategoryLabel(gen.getEffectiveRowCategory(row)) }}
                </Badge>
                <Badge v-if="!isPoordooytifyPlugin && row.selected.isTopicChannel" tone="neutral">
                  Topic Channel
                </Badge>
                <Badge v-if="row.selected.autoGeneratedVerified === true" tone="success">
                  <ShieldCheck class="h-3 w-3" />
                  {{ isPoordooytifyPlugin ? 'Verified' : 'Verified Auto-Generated' }}
                </Badge>
                <Badge v-if="row.fromCache" tone="neutral">Cached</Badge>
                <span class="text-[11px] text-[var(--muted-foreground)]">
                  {{ Math.round(row.selected.confidence * 100) }}% match
                </span>
              </div>
            </template>

            <div v-else-if="row.topRejected" class="text-[11px] text-[var(--muted-foreground)]">
              <template v-if="isPoordooytifyPlugin">
                Closest match: "{{ row.topRejected.title }}"<template v-if="row.topRejected.artists.length > 0"> by {{ row.topRejected.artists.join(', ') }}</template>
              </template>
              <template v-else>
                Top candidate rejected: "{{ row.topRejected.title }}"<template v-if="row.topRejected.artists.length > 0"> by {{ row.topRejected.artists.join(', ') }}</template> ({{ row.topRejected.musicVideoType }})
              </template>
            </div>
          </div>
        </div>

        <!-- Right-hand actions -->
        <div class="flex flex-wrap items-center justify-end gap-2 w-full sm:w-auto sm:shrink-0 pl-0">
          <template v-if="isSkippedVariant && row.status === 'matched'">
            <Badge
              v-if="row.selected && gen.queuedVideoIdSet.has(row.selected.videoId)"
              tone="neutral"
            >
              Queued ✓
            </Badge>
            <template v-else>
              <Badge tone="success">Accepted ✓</Badge>
              <Button
                variant="ghost"
                size="sm"
                @click="gen.undoAcceptSkippedRow(row.lineNumber)"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                Undo
              </Button>
            </template>
          </template>

          <template v-else-if="row.status !== 'skipped'">
            <select
              v-if="row.status === 'matched' && !isPoordooytifyPlugin"
              :value="gen.getEffectiveRowCategory(row)"
              aria-label="Track category"
              class="w-full sm:w-auto sm:max-w-48 min-w-0 rounded-lg border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-2 py-1 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
              @change="gen.setRowCategory(row.lineNumber, ($event.target as HTMLSelectElement).value)"
            >
              <optgroup v-for="grp in CATEGORY_OPTION_GROUPS" :key="grp.group" :label="grp.group">
                <option v-for="opt in grp.options" :key="opt.value" :value="opt.value">
                  {{ opt.label }}
                </option>
              </optgroup>
            </select>

            <CandidatePicker
              v-if="row.selected && row.alternatives.length > 0"
              :candidates="[row.selected, ...row.alternatives]"
              :selected-id="row.selected.videoId"
              aria-label="Select alternative match"
              @update:selected-id="gen.swapCandidate(row.lineNumber, $event)"
            />

            <Button
              v-else-if="row.selected && row.selected.musicVideoType !== 'MUSIC_VIDEO_TYPE_ATV'"
              variant="ghost"
              size="icon"
              class="h-8 w-8"
              title="Preview on YouTube"
              @click="openExternalUrl(`https://www.youtube.com/watch?v=${row.selected.videoId}`)"
            >
              <ExternalLink class="h-3.5 w-3.5" />
            </Button>

            <Button
              v-if="row.status === 'matched' && !row.videoAlternatives?.length"
              variant="ghost"
              size="sm"
              :disabled="Boolean(gen.loadingVideoAlts[row.lineNumber])"
              title="Search high-view Music Video or Lyrics alternatives"
              @click="gen.loadVideoAlternativesForRow(row.lineNumber)"
            >
              <Loader2 v-if="gen.loadingVideoAlts[row.lineNumber]" class="h-3.5 w-3.5 animate-spin" />
              <Film v-else class="h-3.5 w-3.5" />
              Find MV / Lyrics
            </Button>
          </template>

          <template v-if="row.status === 'skipped'">
            <div
              v-if="row.videoAlternatives && row.videoAlternatives.length > 0"
              class="flex flex-col items-end gap-2 w-full sm:w-auto"
            >
              <CandidatePicker
                :candidates="row.videoAlternatives"
                :selected-id="getSelectedFallbackId(row)"
                aria-label="Select Music Video or Lyrics alternative"
                @update:selected-id="setSelectedFallbackId(row.lineNumber, $event)"
              />
              <div class="flex items-center justify-end gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  class="border-emerald-500/40 text-emerald-700 hover:bg-emerald-500/10 dark:text-emerald-300"
                  @click="gen.acceptSkippedRow(row.lineNumber, getSelectedFallbackId(row))"
                >
                  <Check class="h-3.5 w-3.5" />
                  Accept
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  class="text-red-600 hover:bg-red-500/10 hover:text-red-600 dark:text-red-400"
                  @click="gen.removeResolvedRow(row.lineNumber)"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                  Remove
                </Button>
              </div>
            </div>
            <template v-else>
              <Button
                v-if="row.selected || row.topRejected"
                variant="outline"
                size="sm"
                class="border-emerald-500/40 text-emerald-700 hover:bg-emerald-500/10 dark:text-emerald-300"
                @click="gen.acceptSkippedRow(row.lineNumber)"
              >
                <Check class="h-3.5 w-3.5" />
                Accept
              </Button>
              <Button
                variant="ghost"
                size="sm"
                class="text-red-600 hover:bg-red-500/10 hover:text-red-600 dark:text-red-400"
                @click="gen.removeResolvedRow(row.lineNumber)"
              >
                <Trash2 class="h-3.5 w-3.5" />
                Remove
              </Button>
            </template>
          </template>
        </div>
      </div>
    </div>

    <!-- Publish Bar -->
    <div
      v-if="!gen.resolving && gen.resolvedRows.length > 0"
      :class="[
        'sticky z-20 flex flex-col gap-3 rounded-xl border border-[var(--border)] bg-[var(--card)]/95 backdrop-blur-md p-3.5 sm:p-4 shadow-md sm:flex-row sm:items-center sm:justify-between',
        isPoordooytifyPlugin ? 'bottom-3' : 'bottom-[calc(4.5rem+env(safe-area-inset-bottom))] md:bottom-3',
      ]"
    >
      <div class="space-y-1.5 text-xs min-w-0 flex-1">
        <template v-if="isSkippedVariant">
          <div v-if="pendingSkippedAddCount === 0" class="text-[var(--muted-foreground)]">
            Accept songs above to add them to your queue.
          </div>
          <div v-else>
            Ready to add <span class="font-semibold">{{ pendingSkippedAddCount }}</span> to
            “{{ gen.effectivePlaylistTitle }}”
          </div>
        </template>
        <template v-else-if="gen.queueAction === 'append'">
          <div>
            Ready to add <span class="font-semibold">{{ gen.pendingAppendRows.length }}</span> more tracks to
            “{{ gen.effectivePlaylistTitle }}”
          </div>
        </template>
        <template v-else-if="isDownloadBatchActive && activeDownloadBatch">
          <div class="font-medium">
            Syncing “{{ stripOwnerSuffix(activeDownloadBatch.playlistName, pluginUsername) }}” ·
            <span class="font-semibold">{{ downloadDoneCount }} / {{ activeDownloadBatch.totalTracks }}</span>
            tracks
          </div>
          <Progress
            :value="downloadDoneCount"
            :max="Math.max(1, activeDownloadBatch.totalTracks)"
          />
        </template>
        <template v-else-if="(gen.queueAction === 'none' || isSelectionAlreadyPublished) && activeDownloadBatch">
          <div class="font-medium text-emerald-700 dark:text-emerald-300">
            ✓ Published {{ activeDownloadBatch.completedCount + activeDownloadBatch.skippedCount }} tracks to Poordooytify
          </div>
          <div class="text-[11px] text-[var(--muted-foreground)]">
            Change playlist name or track selection to publish again.
          </div>
        </template>
        <template v-else>
          <div>
            Ready to publish
            <span class="font-semibold">{{ gen.rowCounts.includedMatched }}</span> tracks
            <template v-if="!isPoordooytifyPlugin">
              · Estimated API cost:
              <span class="font-semibold">{{ estimatedPublishUnits.toLocaleString() }} units</span>
            </template>
          </div>
          <div v-if="!isPoordooytifyPlugin && exceedsQuota" class="font-medium text-amber-700 dark:text-amber-300">
            Warning: Exceeds remaining daily quota ({{ playlistStore.quota.remainingUnits.toLocaleString() }} units). Remaining tracks will be saved in History for resume.
          </div>
          <div v-if="!isPoordooytifyPlugin && !authStore.status.connected" class="text-[var(--muted-foreground)]">
            Google account disconnected — you can still <strong>Publish to Poordooytify</strong> locally with 0 quota.
          </div>
        </template>
      </div>

      <div class="grid grid-cols-1 gap-2 sm:flex sm:flex-wrap sm:items-center shrink-0">
        <Button
          v-if="isSkippedVariant"
          variant="primary"
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.startingDownload || pendingSkippedAddCount === 0"
          @click="handleDownloadOpus"
        >
          <Loader2 v-if="gen.startingDownload" class="h-4 w-4 animate-spin" />
          <Download v-else class="h-4 w-4" />
          Add {{ pendingSkippedAddCount }} to Queue
        </Button>

        <Button
          v-else-if="gen.queueAction === 'append'"
          variant="primary"
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.startingDownload"
          @click="handleDownloadOpus"
        >
          <Loader2 v-if="gen.startingDownload" class="h-4 w-4 animate-spin" />
          <Download v-else class="h-4 w-4" />
          Add {{ gen.pendingAppendRows.length }} to Queue
        </Button>

        <Button
          v-else-if="isDownloadBatchActive && activeDownloadBatch"
          variant="secondary"
          size="lg"
          class="w-full sm:w-auto"
          @click="emit('navigateDownloads')"
        >
          <Loader2 class="h-4 w-4 animate-spin" />
          Syncing ({{ downloadDoneCount }}/{{ activeDownloadBatch.totalTracks }}) — View Queue
        </Button>

        <Button
          v-else-if="gen.queueAction === 'none' || isSelectionAlreadyPublished"
          variant="secondary"
          size="lg"
          class="w-full sm:w-auto"
          @click="emit('navigateDownloads')"
        >
          <CheckCircle2 class="h-4 w-4 text-emerald-500" />
          Published — View Queue
        </Button>

        <Button
          v-else
          :variant="isPoordooytifyPlugin ? 'primary' : 'outline'"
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
          v-if="!isSkippedVariant && !isPoordooytifyPlugin"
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
          v-if="!isSkippedVariant && !isPoordooytifyPlugin && authStore.status.connected"
          variant="secondary"
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.publishing || gen.startingDownload || isDownloadBatchActive || gen.rowCounts.includedMatched === 0"
          @click="handlePublishAndDownload"
        >
          <Download class="h-4 w-4" />
          Publish to Both
        </Button>
      </div>
    </div>

    <!-- Live Publish Progress / Completion Card -->
    <div v-if="!isSkippedVariant && !isPoordooytifyPlugin && gen.publishing" class="space-y-2">
      <Progress
        :value="gen.publishProgressCompleted"
        :max="Math.max(1, gen.publishProgressTotal)"
        tone="success"
      />
      <p class="text-xs text-[var(--muted-foreground)]">{{ gen.publishStatusMessage }}</p>
    </div>

    <!-- Inline Active Download Banner -->
    <div
      v-if="!isSkippedVariant && activeDownloadBatch"
      :class="[
        'flex flex-wrap items-center justify-between gap-3 rounded-xl border p-3.5',
        isPoordooytifyPlugin &&
        (activeDownloadBatch.status === 'completed' ||
          activeDownloadBatch.status === 'completedWithErrors')
          ? 'border-emerald-500/35 bg-emerald-500/10'
          : 'border-[var(--border)] bg-[var(--muted)]/50',
      ]"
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
          :tone="activeDownloadBatch.status === 'completed' ? 'success' : 'info'"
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
          {{ isPoordooytifyPlugin ? 'View Queue' : 'View in Poordooytify' }}
        </Button>
      </div>
    </div>

    <div
      v-if="!isPoordooytifyPlugin && gen.publishResult"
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
