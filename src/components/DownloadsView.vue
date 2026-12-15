<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Cookie,
  Download,
  FileAudio,
  FolderOpen,
  ListMusic,
  Loader2,
  RefreshCw,
  RotateCcw,
  Trash2,
  Wrench,
  X,
  XCircle,
} from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import Progress from '@/components/ui/Progress.vue';
import CookieGuideModal from '@/components/CookieGuideModal.vue';
import { useAuthStore } from '@/stores/authStore.ts';
import { useDownloadStore } from '@/stores/downloadStore.ts';
import {
  isDesktopHostRef,
  revealDownloadFolder,
  type DownloadBatchSnapshot,
  type DownloadBatchStatus,
  type DownloadTrackState,
  type DownloadTrackStatus,
} from '@/services/platform.ts';
import { isPoordooytifyPlugin } from '@/utils/clientContext.ts';
import { formatCategoryLabel } from '@/utils/categories.ts';
import { useConfirmAction } from '@/utils/useTransientFlag.ts';

const emit = defineEmits<{
  (e: 'navigateGenerator'): void;
}>();

const authStore = useAuthStore();
const downloadStore = useDownloadStore();
const expandedBatches = ref<Record<string, boolean>>({});
const batchFilter = ref<Record<string, 'all' | 'active' | 'failed' | 'done'>>({});
const cookieModalOpen = ref(false);
const cookieModalBatchId = ref<string | null>(null);
const nowMs = ref(Date.now());
let nowTimer: ReturnType<typeof setInterval> | null = null;
const { confirmingKey, requestOrConfirm } = useConfirmAction(3000);

onMounted(() => {
  nowTimer = setInterval(() => {
    nowMs.value = Date.now();
  }, 30_000);
});

onBeforeUnmount(() => {
  if (nowTimer !== null) {
    clearInterval(nowTimer);
    nowTimer = null;
  }
});

function isBatchActive(batch: DownloadBatchSnapshot): boolean {
  return batch.status === 'preparingTools' || batch.status === 'running';
}

function isWaitingAutoResume(batch: DownloadBatchSnapshot): boolean {
  return !isBatchActive(batch) && Boolean(batch.autoResumeAt) && batch.failedCount > 0;
}

function formatAutoResumeText(iso: string): string {
  const targetMs = Date.parse(iso);
  if (!Number.isFinite(targetMs)) return 'Auto-resuming soon';
  const timeStr = new Date(targetMs).toLocaleTimeString([], {
    hour: 'numeric',
    minute: '2-digit',
  });
  const diffMs = targetMs - nowMs.value;
  if (diffMs <= 0) {
    return `Auto-resuming at ${timeStr} · any moment now`;
  }
  const mins = Math.ceil(diffMs / 60_000);
  if (mins <= 1) {
    return `Auto-resuming at ${timeStr} · in <1 min`;
  }
  return `Auto-resuming at ${timeStr} · in ${mins} min`;
}

function handleRemoveBatch(batch: DownloadBatchSnapshot) {
  if (batch.status === 'completed') {
    void downloadStore.removeBatch(batch.id);
    return;
  }
  requestOrConfirm(`remove-${batch.id}`, () => {
    void downloadStore.removeBatch(batch.id);
  });
}

const currentConcurrency = computed(() => authStore.settingsView?.settings.downloadConcurrency ?? 2);

const RATE_LIMIT_RE =
  /rate-limited by youtube|this content isn't available, try again later|too many requests|http error 429|sign in to confirm you['\u2019]re not a bot|youtube rate limit reached/i;

function isRateLimitedBatch(batch: DownloadBatchSnapshot): boolean {
  if (batch.rateLimited) return true;
  if (batch.error && RATE_LIMIT_RE.test(batch.error)) return true;
  return batch.tracks.some((tr) => tr.error && RATE_LIMIT_RE.test(tr.error));
}

function openChangeCookieModal(batchId: string) {
  cookieModalBatchId.value = batchId;
  cookieModalOpen.value = true;
}

async function handleConcurrencyChange(e: Event) {
  const nextVal = Math.min(8, Math.max(1, Number((e.target as HTMLSelectElement).value) || 4));
  const current = authStore.settingsView?.settings;
  if (!current) return;
  try {
    await authStore.saveSettings({
      settings: {
        ...current,
        downloadConcurrency: nextVal,
      },
    });
  } catch (err) {
    downloadStore.actionError = err instanceof Error ? err.message : String(err);
  }
}

function activeTrackCount(batch: DownloadBatchSnapshot): number {
  return batch.tracks.filter(
    (t) => t.status === 'downloading' || t.status === 'postProcessing'
  ).length;
}

function trackSortRank(status: DownloadTrackStatus): number {
  switch (status) {
    case 'downloading':
    case 'postProcessing':
      return 0;
    case 'failed':
      return 1;
    case 'queued':
      return 2;
    case 'completed':
    case 'skippedExisting':
    case 'canceled':
      return 3;
  }
}

function getBatchFilter(batchId: string): 'all' | 'active' | 'failed' | 'done' {
  return batchFilter.value[batchId] ?? 'all';
}

function setBatchFilter(batchId: string, tab: 'all' | 'active' | 'failed' | 'done') {
  batchFilter.value[batchId] = tab;
}

function visibleTracks(batch: DownloadBatchSnapshot): DownloadTrackState[] {
  const filter = getBatchFilter(batch.id);
  const filtered = batch.tracks.filter((tr) => {
    if (filter === 'active') {
      return tr.status === 'downloading' || tr.status === 'postProcessing' || tr.status === 'queued';
    }
    if (filter === 'failed') {
      return tr.status === 'failed' || tr.status === 'canceled';
    }
    if (filter === 'done') {
      return tr.status === 'completed' || tr.status === 'skippedExisting';
    }
    return true;
  });
  return [...filtered].sort((a, b) => trackSortRank(a.status) - trackSortRank(b.status));
}

const missingTools = computed(() => {
  const st = downloadStore.toolsStatus;
  if (!st) return [];
  const missing: string[] = [];
  if (!st.ytdlp.installed) missing.push('yt-dlp');
  if (!st.ffmpeg.installed) missing.push('ffmpeg');
  if (!st.deno.installed) missing.push('deno');
  return missing;
});

function isExpanded(batch: DownloadBatchSnapshot): boolean {
  if (batch.id in expandedBatches.value) {
    return expandedBatches.value[batch.id];
  }
  return (
    batch.status === 'preparingTools' ||
    batch.status === 'running' ||
    batch.failedCount > 0
  );
}

function toggleExpand(batch: DownloadBatchSnapshot) {
  expandedBatches.value[batch.id] = !isExpanded(batch);
}

function batchProgressCount(batch: DownloadBatchSnapshot): number {
  return batch.completedCount + batch.skippedCount + batch.failedCount;
}

function batchStatusLabel(status: DownloadBatchStatus): string {
  switch (status) {
    case 'preparingTools':
      return 'Preparing Tools...';
    case 'running':
      return 'Syncing to Poordooytify';
    case 'completed':
      return 'Completed';
    case 'completedWithErrors':
      return 'Completed with Errors';
    case 'canceled':
      return 'Canceled';
    case 'failed':
      return 'Failed';
  }
}

function batchBadgeTone(status: DownloadBatchStatus): 'neutral' | 'info' | 'accent' | 'success' | 'warning' | 'danger' {
  switch (status) {
    case 'preparingTools':
    case 'running':
      return 'info';
    case 'completed':
      return 'success';
    case 'completedWithErrors':
    case 'canceled':
      return 'warning';
    case 'failed':
      return 'danger';
  }
}

function trackStatusLabel(status: DownloadTrackStatus): string {
  switch (status) {
    case 'queued':
      return 'Queued';
    case 'downloading':
      return 'Downloading';
    case 'postProcessing':
      return 'Remux & Tagging';
    case 'completed':
      return 'Done';
    case 'skippedExisting':
      return 'Skipped (Exists)';
    case 'failed':
      return 'Failed';
    case 'canceled':
      return 'Canceled';
  }
}

function trackBadgeTone(status: DownloadTrackStatus): 'neutral' | 'info' | 'accent' | 'success' | 'warning' | 'danger' {
  switch (status) {
    case 'queued':
      return 'neutral';
    case 'downloading':
    case 'postProcessing':
      return 'info';
    case 'completed':
      return 'success';
    case 'skippedExisting':
    case 'canceled':
      return 'warning';
    case 'failed':
      return 'danger';
  }
}

function m3u8Filename(m3u8Path: string | null): string {
  if (!m3u8Path) return '';
  const parts = m3u8Path.split(/[\\/]/);
  return parts[parts.length - 1] || m3u8Path;
}

async function openFolder(path: string) {
  try {
    await revealDownloadFolder(path);
  } catch (e) {
    downloadStore.actionError = e instanceof Error ? e.message : String(e);
  }
}

const preparingZip = ref<Record<string, boolean>>({});

function canDownloadBatchZip(batch: DownloadBatchSnapshot): boolean {
  return (
    !isPoordooytifyPlugin &&
    !isDesktopHostRef.value &&
    (batch.status === 'completed' || batch.status === 'completedWithErrors') &&
    batch.completedCount + batch.skippedCount > 0
  );
}

function handleDownloadZip(batch: DownloadBatchSnapshot) {
  if (preparingZip.value[batch.id]) return;
  preparingZip.value[batch.id] = true;
  const url = `/api/downloads/${encodeURIComponent(batch.id)}/archive`;
  const link = document.createElement('a');
  link.href = url;
  link.download = '';
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => {
    preparingZip.value[batch.id] = false;
  }, 2500);
}
</script>

<template>
  <div class="space-y-5">
    <section class="sm:rounded-2xl sm:border sm:border-[var(--border)] sm:bg-[var(--card)] sm:p-5 sm:shadow-xs space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 class="text-base font-semibold">
            {{ isPoordooytifyPlugin ? 'Sync Queue' : 'Poordooytify Library Sync' }}
          </h2>
          <p class="text-xs text-[var(--muted-foreground)]">
            <template v-if="isPoordooytifyPlugin">
              Tracks are downloaded as studio-master audio with embedded metadata, cover art, and library playlists.
            </template>
            <template v-else>
              Publishes studio-master OPUS audio with embedded metadata, square cover art, and relative-path <code class="font-mono">.m3u8</code> playlists to your Poordooytify library.
            </template>
          </p>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <label
            v-if="isDesktopHostRef"
            class="inline-flex items-center gap-1.5 text-xs text-[var(--muted-foreground)]"
          >
            <span>Concurrency:</span>
            <select
              :value="currentConcurrency"
              aria-label="Concurrent downloads"
              class="rounded-lg border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-2 py-1 text-xs font-medium text-[var(--foreground)] focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
              @change="handleConcurrencyChange"
            >
              <option :value="1">1</option>
              <option :value="2">2 (Default)</option>
              <option :value="3">3</option>
              <option :value="4">4</option>
              <option :value="6">6</option>
              <option :value="8">8 (Fast)</option>
            </select>
          </label>
          <Button variant="outline" size="sm" @click="downloadStore.refreshBatches">
            <RefreshCw class="h-3.5 w-3.5" />
            Refresh
          </Button>
          <Button
            v-if="downloadStore.finishedBatchCount > 0"
            variant="ghost"
            size="sm"
            @click="downloadStore.clearFinished"
          >
            <Trash2 class="h-3.5 w-3.5" />
            Clear Finished
          </Button>
        </div>
      </div>

      <!-- Tools Readiness Banner -->
      <div
        v-if="downloadStore.toolsStatus && !downloadStore.toolsStatus.ready"
        class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/30 bg-amber-500/10 p-4 text-xs"
      >
        <div class="flex items-start gap-2.5">
          <Wrench class="mt-0.5 h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
          <div class="space-y-0.5">
            <div class="font-semibold text-amber-800 dark:text-amber-200">
              Download tools missing: {{ missingTools.join(', ') }}
            </div>
            <div class="text-[var(--muted-foreground)]">
              <template v-if="isPoordooytifyPlugin">
                Required media tools (<code class="font-mono">yt-dlp</code>, <code class="font-mono">ffmpeg</code>, <code class="font-mono">deno</code>) are not installed on the host yet.
              </template>
              <template v-else>
                YTM-Deck auto-installs SHA-256 verified <code class="font-mono">yt-dlp</code>, <code class="font-mono">ffmpeg</code>, and <code class="font-mono">deno</code> on your first download, or you can install them now.
              </template>
            </div>
          </div>
        </div>

        <Button
          v-if="isDesktopHostRef"
          size="sm"
          :disabled="downloadStore.installingTools"
          @click="downloadStore.installTools(null)"
        >
          <Loader2 v-if="downloadStore.installingTools" class="h-3.5 w-3.5 animate-spin" />
          <Download v-else class="h-3.5 w-3.5" />
          {{ downloadStore.installingTools ? 'Installing Tools...' : 'Install Required Tools' }}
        </Button>
      </div>

      <!-- Error Banner -->
      <div
        v-if="downloadStore.actionError"
        class="flex items-start justify-between gap-3 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-600 dark:text-red-400"
      >
        <span>{{ downloadStore.actionError }}</span>
        <button
          type="button"
          aria-label="Dismiss error"
          class="shrink-0 rounded p-0.5 hover:bg-red-500/20 cursor-pointer"
          @click="downloadStore.actionError = null"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>

      <!-- Empty State -->
      <div
        v-if="downloadStore.batches.length === 0"
        class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/40 p-8 text-center space-y-3"
      >
        <FileAudio class="mx-auto h-8 w-8 text-[var(--muted-foreground)]" />
        <div class="space-y-1">
          <div class="text-sm font-medium">
            {{ isPoordooytifyPlugin ? 'Nothing in your queue yet' : 'Nothing published to Poordooytify yet' }}
          </div>
          <p class="text-xs text-[var(--muted-foreground)]">
            <template v-if="isPoordooytifyPlugin">
              Create a playlist in the <strong>Create</strong> tab and tap <strong>Find Songs</strong>.
            </template>
            <template v-else>
              Resolve songs in Generator (no Google sign-in needed!) and click <strong>Publish to Poordooytify</strong>, or publish any playlist from <strong>My Playlists</strong>.
            </template>
          </p>
        </div>
        <Button variant="outline" size="sm" @click="emit('navigateGenerator')">
          {{ isPoordooytifyPlugin ? 'Go to Create' : 'Go to Generator' }}
        </Button>
      </div>

      <!-- Batch Cards -->
      <div v-else class="space-y-3">
        <div
          v-for="batch in downloadStore.batches"
          :key="batch.id"
          class="rounded-xl border border-[var(--border)] bg-[var(--card)] sm:bg-[var(--background)] p-3.5 sm:p-4 space-y-2.5"
        >
          <!-- Row 1: Title + Desktop Actions -->
          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0 flex-1 space-y-0.5">
              <div class="font-semibold text-sm leading-snug break-words">
                {{ batch.playlistName }}
              </div>
              <div
                v-if="isDesktopHostRef"
                class="text-[11px] font-mono text-[var(--muted-foreground)] truncate"
                :title="batch.targetDir"
              >
                {{ batch.targetDir }}
              </div>
            </div>

            <div class="flex items-start gap-2 shrink-0">
              <div class="hidden sm:flex items-center gap-2">
                <Button
                  v-if="isDesktopHostRef"
                  variant="outline"
                  size="sm"
                  @click="openFolder(batch.targetDir)"
                >
                  <FolderOpen class="h-3.5 w-3.5" />
                  Open Folder
                </Button>
                <Button
                  v-if="batch.status === 'preparingTools' || batch.status === 'running'"
                  variant="danger"
                  size="sm"
                  @click="downloadStore.cancelBatch(batch.id)"
                >
                  <X class="h-3.5 w-3.5" />
                  Cancel
                </Button>
                <Button
                  v-else-if="batch.failedCount > 0 || batch.status === 'canceled'"
                  variant="secondary"
                  size="sm"
                  @click="downloadStore.retryFailed(batch.id)"
                >
                  <RotateCcw class="h-3.5 w-3.5" />
                  Retry Failed
                </Button>
                <Button variant="ghost" size="sm" @click="toggleExpand(batch)">
                  <ChevronDown v-if="isExpanded(batch)" class="h-3.5 w-3.5" />
                  <ChevronRight v-else class="h-3.5 w-3.5" />
                  Tracks ({{ batch.tracks.length }})
                </Button>
              </div>

              <Button
                v-if="confirmingKey === `remove-${batch.id}`"
                variant="danger"
                size="sm"
                class="h-7 px-2 text-xs"
                @click="handleRemoveBatch(batch)"
              >
                Remove?
              </Button>
              <Button
                v-else
                variant="ghost"
                size="icon"
                class="h-7 w-7 text-[var(--muted-foreground)] hover:text-red-600 dark:hover:text-red-400"
                aria-label="Remove from queue"
                title="Remove from queue"
                @click="handleRemoveBatch(batch)"
              >
                <X class="h-4 w-4" />
              </Button>
            </div>
          </div>

          <!-- Row 2: Fixed Status + Counts -->
          <div class="flex flex-wrap items-center justify-between gap-2">
            <Badge
              :tone="isWaitingAutoResume(batch) ? 'warning' : batchBadgeTone(batch.status)"
              class="shrink-0"
            >
              <Loader2
                v-if="batch.status === 'preparingTools' || batch.status === 'running'"
                class="h-3 w-3 animate-spin"
              />
              <CheckCircle2 v-else-if="batch.status === 'completed'" class="h-3 w-3" />
              <AlertTriangle
                v-else-if="isWaitingAutoResume(batch) || batch.status === 'completedWithErrors' || batch.status === 'canceled'"
                class="h-3 w-3"
              />
              <XCircle v-else class="h-3 w-3" />
              <span>
                {{ isWaitingAutoResume(batch) ? 'Paused · auto-resume' : batchStatusLabel(batch.status) }}<template v-if="activeTrackCount(batch) > 0"> ({{ activeTrackCount(batch) }})</template>
              </span>
            </Badge>

            <span class="text-xs tabular-nums text-[var(--muted-foreground)] shrink-0">
              {{ batch.completedCount }} new · {{ batch.skippedCount }} skipped<template v-if="batch.failedCount > 0"> · {{ batch.failedCount }} failed</template> / {{ batch.totalTracks }}
            </span>
          </div>

          <!-- Row 3: Secondary Metadata Chips -->
          <div
            v-if="
              batch.m3u8Path ||
              batch.navidromeScanStatus === 'triggered' ||
              batch.navidromeScanStatus === 'failed' ||
              (isDesktopHostRef && batch.ownerUsername)
            "
            class="flex flex-wrap items-center gap-1.5"
          >
            <Badge v-if="batch.m3u8Path" tone="success" class="max-w-full">
              <ListMusic class="h-3 w-3 shrink-0" />
              <span class="max-w-[200px] sm:max-w-xs truncate">{{ m3u8Filename(batch.m3u8Path) }}</span>
            </Badge>
            <Badge v-if="batch.navidromeScanStatus === 'triggered'" tone="success">
              Library scanned
            </Badge>
            <Badge
              v-else-if="batch.navidromeScanStatus === 'failed'"
              tone="warning"
              :title="batch.navidromeScanError || 'Navidrome scan failed'"
            >
              Scan failed
            </Badge>
            <Badge v-if="isDesktopHostRef && batch.ownerUsername" tone="neutral">
              @{{ batch.ownerUsername }}
            </Badge>
          </div>

          <div v-if="batch.error" class="text-xs text-red-600 dark:text-red-400">
            {{ batch.error }}
          </div>

          <!-- Row 4: Batch Progress -->
          <Progress
            :value="batchProgressCount(batch)"
            :max="Math.max(1, batch.totalTracks)"
            :tone="batch.status === 'completed' ? 'success' : 'info'"
          />

          <!-- Row 5: Mobile Actions -->
          <div class="flex sm:hidden items-center justify-between gap-2 pt-0.5">
            <div>
              <Button
                v-if="batch.status === 'preparingTools' || batch.status === 'running'"
                variant="danger"
                size="sm"
                @click="downloadStore.cancelBatch(batch.id)"
              >
                <X class="h-3.5 w-3.5" />
                Cancel
              </Button>
              <Button
                v-else-if="batch.failedCount > 0 || batch.status === 'canceled'"
                variant="secondary"
                size="sm"
                @click="downloadStore.retryFailed(batch.id)"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                Retry Failed
              </Button>
            </div>
            <Button variant="ghost" size="sm" @click="toggleExpand(batch)">
              <ChevronDown v-if="isExpanded(batch)" class="h-3.5 w-3.5" />
              <ChevronRight v-else class="h-3.5 w-3.5" />
              Tracks ({{ batch.tracks.length }})
            </Button>
          </div>

          <div
            v-if="isRateLimitedBatch(batch) && batch.failedCount > 0"
            class="flex flex-col gap-2.5 rounded-xl border border-amber-500/35 bg-amber-500/10 p-3 text-xs sm:flex-row sm:items-center sm:justify-between"
          >
            <div class="flex items-start gap-2.5 min-w-0">
              <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-500" />
              <div class="space-y-0.5 min-w-0">
                <div class="font-semibold text-amber-800 dark:text-amber-200">
                  YouTube temporarily paused downloads
                </div>
                <p
                  v-if="batch.autoResumeAt"
                  class="font-medium text-amber-800 dark:text-amber-200"
                >
                  {{ formatAutoResumeText(batch.autoResumeAt) }}
                </p>
                <p class="text-[var(--muted-foreground)] leading-relaxed">
                  {{
                    batch.autoResumeAt
                      ? 'Add a fresh YouTube cookie to continue immediately, or let it resume automatically.'
                      : 'Add a fresh YouTube cookie to continue right away, or tap Resume Now.'
                  }}
                </p>
              </div>
            </div>
            <div class="flex flex-wrap items-center gap-2 shrink-0">
              <Button
                variant="secondary"
                size="sm"
                @click="downloadStore.retryFailed(batch.id)"
              >
                <RotateCcw class="h-3.5 w-3.5" />
                Resume Now
              </Button>
              <Button
                v-if="batch.autoResumeAt"
                variant="ghost"
                size="sm"
                @click="downloadStore.cancelAutoResume(batch.id)"
              >
                Cancel Auto-resume
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="border-amber-500/40 bg-[var(--card)] text-amber-800 hover:bg-amber-500/15 dark:text-amber-200"
                @click="openChangeCookieModal(batch.id)"
              >
                <Cookie class="h-3.5 w-3.5" />
                Change Cookie
              </Button>
            </div>
          </div>

          <div
            v-if="canDownloadBatchZip(batch)"
            class="flex justify-end pt-0.5"
          >
            <Button
              variant="primary"
              size="sm"
              class="w-full sm:w-auto"
              :disabled="preparingZip[batch.id]"
              @click="handleDownloadZip(batch)"
            >
              <Loader2 v-if="preparingZip[batch.id]" class="h-3.5 w-3.5 animate-spin" />
              <Download v-else class="h-3.5 w-3.5" />
              {{ preparingZip[batch.id] ? 'Preparing ZIP...' : 'Download ZIP' }}
            </Button>
          </div>

          <!-- Per-track List -->
          <div v-if="isExpanded(batch)" class="space-y-2">
            <div v-if="batch.tracks.length > 10" class="flex flex-wrap items-center gap-1.5">
              <button
                v-for="tab in (['all', 'active', 'failed', 'done'] as const)"
                :key="tab"
                type="button"
                :class="[
                  'rounded-md px-2.5 py-1 text-[11px] font-medium capitalize cursor-pointer transition-colors',
                  getBatchFilter(batch.id) === tab
                    ? 'bg-[var(--primary)] text-[var(--primary-foreground)]'
                    : 'bg-[var(--muted)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
                ]"
                @click="setBatchFilter(batch.id, tab)"
              >
                {{ tab }}
              </button>
            </div>

            <div class="divide-y divide-[var(--border)] rounded-lg border border-[var(--border)] bg-[var(--background)] sm:bg-[var(--card)] max-h-96 overflow-y-auto">
              <div
                v-for="tr in visibleTracks(batch)"
                :key="tr.videoId"
                class="px-3 py-2 text-xs space-y-1.5"
              >
                <!-- Track Line 1: Title/Artist + Fixed Top-Right Status -->
                <div class="flex items-start justify-between gap-2">
                  <div class="min-w-0 flex-1 leading-snug">
                    <span class="font-medium text-[var(--foreground)]">{{ tr.title }}</span>
                    <span class="text-[var(--muted-foreground)]"> by {{ tr.artist }}</span>
                  </div>
                  <div class="shrink-0 flex items-center gap-1.5">
                    <span
                      v-if="tr.status === 'downloading'"
                      class="font-mono text-[11px] tabular-nums text-[var(--muted-foreground)] min-w-[2.25rem] text-right"
                    >
                      {{ Math.round(tr.percent) }}%
                    </span>
                    <Badge :tone="trackBadgeTone(tr.status)" class="shrink-0">
                      <Loader2
                        v-if="tr.status === 'downloading' || tr.status === 'postProcessing'"
                        class="h-3 w-3 animate-spin"
                      />
                      {{ trackStatusLabel(tr.status) }}
                    </Badge>
                  </div>
                </div>

                <!-- Track Line 2: Category + Filename -->
                <div
                  v-if="tr.category || tr.promotedFrom || tr.filename"
                  class="flex items-center gap-1.5 min-w-0"
                >
                  <Badge v-if="tr.category" tone="neutral" class="shrink-0">
                    {{ formatCategoryLabel(tr.category) }}
                  </Badge>
                  <Badge v-if="tr.promotedFrom" tone="accent" class="shrink-0" :title="`Moved from ${tr.promotedFrom}`">
                    Moved from Uncategorized
                  </Badge>
                  <span
                    v-if="tr.filename"
                    class="min-w-0 flex-1 font-mono text-[11px] text-[var(--muted-foreground)] truncate"
                  >
                    {{ tr.filename }}
                  </span>
                </div>

                <!-- Track Line 3: Progress + Speed/ETA -->
                <div
                  v-if="tr.status === 'downloading' || tr.status === 'postProcessing'"
                  class="space-y-1"
                >
                  <Progress
                    :value="tr.status === 'postProcessing' ? 100 : tr.percent"
                    :max="100"
                    class="w-full"
                  />
                  <div
                    v-if="tr.status === 'downloading' && (tr.speed || tr.eta)"
                    class="flex items-center justify-end gap-1.5 font-mono text-[10px] tabular-nums text-[var(--muted-foreground)]"
                  >
                    <span v-if="tr.speed">{{ tr.speed }}</span>
                    <span v-if="tr.speed && tr.eta">·</span>
                    <span v-if="tr.eta">ETA {{ tr.eta }}</span>
                  </div>
                </div>

                <div v-if="tr.error" class="text-[11px] text-red-600 dark:text-red-400 break-words">
                  {{ tr.error }}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>

    <CookieGuideModal
      v-model:open="cookieModalOpen"
      :batch-id="cookieModalBatchId"
    />
  </div>
</template>
