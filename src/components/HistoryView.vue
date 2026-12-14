<script setup lang="ts">
import { computed, ref } from 'vue';
import {
  ArrowLeft,
  Bookmark,
  Check,
  Copy,
  ExternalLink,
  FolderOpen,
  Loader2,
  Play,
  Trash2,
  X,
} from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { isDesktopHostRef, openExternalUrl, type DraftPlaylist, type RunHistoryEntry } from '@/services/platform.ts';
import { isPoordooytifyPlugin } from '@/utils/clientContext.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { useConfirmAction, useTransientKey } from '@/utils/useTransientFlag.ts';

const emit = defineEmits<{
  (e: 'navigateGenerator'): void;
}>();

const playlistStore = usePlaylistStore();
const generatorStore = useGeneratorStore();

const { activeKey: copiedRunId, trigger: triggerCopiedRun } = useTransientKey(1800);
const { confirmingKey, requestOrConfirm } = useConfirmAction(3000);
const resumeFeedback = ref<{ tone: 'success' | 'error'; text: string } | null>(null);

const draftRows = computed(() =>
  playlistStore.drafts.map((draft) => ({
    draft,
    updatedLabel: new Date(draft.updatedAt).toLocaleString(),
    lineCount: draft.rawLines.split(/\r?\n/).filter((l) => l.trim()).length,
  }))
);

const historyRows = computed(() =>
  playlistStore.history.map((entry) => ({
    entry,
    createdLabel: new Date(entry.createdAt).toLocaleString(),
  }))
);

function loadDraftIntoGenerator(draft: DraftPlaylist) {
  generatorStore.loadDraft(draft);
  emit('navigateGenerator');
}

async function copySkipped(entry: RunHistoryEntry) {
  if (entry.skippedLines.length === 0) return;
  try {
    await copyTextToClipboard(entry.skippedLines.join('\n'));
    triggerCopiedRun(entry.id);
  } catch (e) {
    resumeFeedback.value = {
      tone: 'error',
      text: e instanceof Error ? e.message : String(e),
    };
  }
}

async function handleResume(entry: RunHistoryEntry) {
  resumeFeedback.value = null;
  try {
    const res = await playlistStore.resumeRun(entry.id);
    resumeFeedback.value = {
      tone: 'success',
      text: `Resumed "${res.playlistTitle}": added ${res.addedCount} tracks (${res.pendingCount} remaining).`,
    };
  } catch (e) {
    resumeFeedback.value = {
      tone: 'error',
      text: e instanceof Error ? e.message : String(e),
    };
  }
}
</script>

<template>
  <div class="space-y-6">
    <!-- Saved Drafts -->
    <section class="sm:rounded-2xl sm:border sm:border-[var(--border)] sm:bg-[var(--card)] sm:p-5 sm:shadow-xs space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 class="text-base font-semibold">Saved Drafts</h2>
          <p class="text-xs text-[var(--muted-foreground)]">
            Reopen unfinished song lists or drafts saved before publishing.
          </p>
        </div>
        <Button
          v-if="isPoordooytifyPlugin"
          variant="ghost"
          size="sm"
          @click="emit('navigateGenerator')"
        >
          <ArrowLeft class="h-3.5 w-3.5" />
          Back
        </Button>
      </div>

      <div
        v-if="playlistStore.drafts.length === 0"
        class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-5 text-center text-xs text-[var(--muted-foreground)]"
      >
        No saved drafts yet.
      </div>

      <div v-else class="divide-y divide-[var(--border)]">
        <div
          v-for="{ draft, updatedLabel, lineCount } in draftRows"
          :key="draft.id"
          class="flex flex-col gap-3 py-3 sm:flex-row sm:items-center sm:justify-between"
        >
          <div class="space-y-1 min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-2">
              <Bookmark class="h-4 w-4 shrink-0 text-[var(--primary)]" />
              <span class="font-medium text-sm truncate">{{ draft.name || 'Untitled Draft' }}</span>
              <Badge v-if="!isPoordooytifyPlugin" tone="neutral">{{ draft.privacy }}</Badge>
              <Badge v-if="!isPoordooytifyPlugin && draft.appendPlaylistId" tone="accent">Append</Badge>
              <Badge v-if="isDesktopHostRef && draft.ownerUsername" tone="neutral">
                @{{ draft.ownerUsername }}
              </Badge>
            </div>
            <div class="text-xs text-[var(--muted-foreground)]">
              Updated {{ updatedLabel }} · {{ lineCount }} lines
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2 shrink-0">
            <Button variant="secondary" size="sm" @click="loadDraftIntoGenerator(draft)">
              <FolderOpen class="h-3.5 w-3.5" />
              {{ isPoordooytifyPlugin ? 'Open in Create' : 'Open in Generator' }}
            </Button>
            <Button
              :variant="confirmingKey === `draft:${draft.id}` ? 'danger' : 'ghost'"
              :size="confirmingKey === `draft:${draft.id}` ? 'sm' : 'icon'"
              :aria-label="`Delete draft ${draft.name || 'Untitled Draft'}`"
              @click="requestOrConfirm(`draft:${draft.id}`, () => playlistStore.deleteDraft(draft.id))"
            >
              <Trash2 v-if="confirmingKey !== `draft:${draft.id}`" class="h-4 w-4 text-red-500" />
              <span v-else>Confirm?</span>
            </Button>
          </div>
        </div>
      </div>
    </section>

    <!-- Run History -->
    <section
      v-if="!isPoordooytifyPlugin"
      class="border-t border-[var(--border)] pt-5 sm:rounded-2xl sm:border sm:border-[var(--border)] sm:bg-[var(--card)] sm:p-5 sm:shadow-xs space-y-4"
    >
      <div>
        <h2 class="text-base font-semibold">Generation Run History</h2>
        <p class="text-xs text-[var(--muted-foreground)]">
          Published playlists, skipped track logs, and quota-interrupted runs ready to resume.
        </p>
      </div>

      <div
        v-if="resumeFeedback"
        :class="[
          'flex items-start justify-between gap-3 rounded-xl border px-4 py-2.5 text-xs',
          resumeFeedback.tone === 'error'
            ? 'border-red-500/30 bg-red-500/10 text-red-600 dark:text-red-400'
            : 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300',
        ]"
      >
        <span>{{ resumeFeedback.text }}</span>
        <button
          type="button"
          aria-label="Dismiss message"
          class="shrink-0 rounded p-0.5 hover:bg-black/10 dark:hover:bg-white/10 cursor-pointer"
          @click="resumeFeedback = null"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>

      <div
        v-if="playlistStore.history.length === 0"
        class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-5 text-center text-xs text-[var(--muted-foreground)]"
      >
        No playlist runs recorded yet.
      </div>

      <div v-else class="divide-y divide-[var(--border)]">
        <div
          v-for="{ entry, createdLabel } in historyRows"
          :key="entry.id"
          class="flex flex-col gap-3 py-3.5 sm:flex-row sm:items-center sm:justify-between"
        >
          <div class="space-y-1 min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <span class="font-semibold text-sm truncate">{{ entry.playlistTitle }}</span>
              <Badge :tone="entry.status === 'partial_quota' ? 'warning' : 'success'">
                {{ entry.status === 'partial_quota' ? 'Partial (Quota)' : 'Completed' }}
              </Badge>
              <Badge tone="neutral">{{ entry.mode }}</Badge>
              <Badge tone="neutral">{{ entry.privacy }}</Badge>
            </div>
            <div class="text-xs text-[var(--muted-foreground)] break-words">
              {{ createdLabel }} · Added
              <span class="font-medium text-[var(--foreground)]">{{ entry.addedCount }}</span> ·
              Duplicates skipped: {{ entry.duplicateSkippedCount }} ·
              Unmatched skipped: {{ entry.skippedLines.length }} ·
              Quota: {{ entry.quotaUsed.toLocaleString() }} units
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2 shrink-0">
            <Button
              v-if="entry.status === 'partial_quota' && entry.pendingTracks.length > 0"
              variant="primary"
              size="sm"
              :disabled="playlistStore.resumingRunId === entry.id"
              @click="handleResume(entry)"
            >
              <Loader2 v-if="playlistStore.resumingRunId === entry.id" class="h-3.5 w-3.5 animate-spin" />
              <Play v-else class="h-3.5 w-3.5" />
              {{
                playlistStore.resumingRunId === entry.id
                  ? 'Resuming...'
                  : `Resume (${entry.pendingTracks.length})`
              }}
            </Button>
            <Button
              v-if="entry.skippedLines.length > 0"
              variant="outline"
              size="sm"
              @click="copySkipped(entry)"
            >
              <Check v-if="copiedRunId === entry.id" class="h-3.5 w-3.5 text-emerald-500" />
              <Copy v-else class="h-3.5 w-3.5" />
              {{ copiedRunId === entry.id ? 'Copied!' : `Copy Skipped (${entry.skippedLines.length})` }}
            </Button>
            <Button variant="secondary" size="sm" @click="openExternalUrl(entry.playlistUrl)">
              <ExternalLink class="h-3.5 w-3.5" />
              Open
            </Button>
            <Button
              :variant="confirmingKey === `history:${entry.id}` ? 'danger' : 'ghost'"
              :size="confirmingKey === `history:${entry.id}` ? 'sm' : 'icon'"
              :aria-label="`Delete history entry ${entry.playlistTitle}`"
              @click="requestOrConfirm(`history:${entry.id}`, () => playlistStore.deleteHistory(entry.id))"
            >
              <Trash2 v-if="confirmingKey !== `history:${entry.id}`" class="h-4 w-4 text-red-500" />
              <span v-else>Confirm?</span>
            </Button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
