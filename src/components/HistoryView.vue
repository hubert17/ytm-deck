<script setup lang="ts">
import { ref } from 'vue';
import {
  Bookmark,
  Check,
  Copy,
  ExternalLink,
  FolderOpen,
  Play,
  Trash2,
} from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { openExternalUrl, type DraftPlaylist, type RunHistoryEntry } from '@/services/platform.ts';

const emit = defineEmits<{
  (e: 'navigateGenerator'): void;
}>();

const playlistStore = usePlaylistStore();
const generatorStore = useGeneratorStore();

const copiedRunId = ref<string | null>(null);
const resumeMessage = ref<string | null>(null);

function loadDraftIntoGenerator(draft: DraftPlaylist) {
  generatorStore.loadDraft(draft);
  emit('navigateGenerator');
}

async function copySkipped(entry: RunHistoryEntry) {
  if (entry.skippedLines.length === 0) return;
  await navigator.clipboard.writeText(entry.skippedLines.join('\n'));
  copiedRunId.value = entry.id;
  setTimeout(() => {
    copiedRunId.value = null;
  }, 1800);
}

async function handleResume(entry: RunHistoryEntry) {
  resumeMessage.value = null;
  try {
    const res = await playlistStore.resumeRun(entry.id);
    resumeMessage.value = `Resumed "${res.playlistTitle}": added ${res.addedCount} tracks (${res.pendingCount} remaining).`;
  } catch (e) {
    resumeMessage.value = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <div class="space-y-6">
    <!-- Saved Drafts -->
    <section class="rounded-2xl border border-[var(--border)] bg-[var(--card)] p-5 shadow-xs space-y-4">
      <div>
        <h2 class="text-base font-semibold">Saved Drafts</h2>
        <p class="text-xs text-[var(--muted-foreground)]">
          Reopen unfinished song lists or drafts saved before publishing.
        </p>
      </div>

      <div
        v-if="playlistStore.drafts.length === 0"
        class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-5 text-center text-xs text-[var(--muted-foreground)]"
      >
        No saved drafts yet.
      </div>

      <div v-else class="divide-y divide-[var(--border)]">
        <div
          v-for="draft in playlistStore.drafts"
          :key="draft.id"
          class="flex flex-wrap items-center justify-between gap-3 py-3"
        >
          <div class="space-y-1 min-w-0">
            <div class="flex items-center gap-2">
              <Bookmark class="h-4 w-4 text-rose-500" />
              <span class="font-medium text-sm truncate">{{ draft.name || 'Untitled Draft' }}</span>
              <Badge tone="neutral">{{ draft.privacy }}</Badge>
              <Badge v-if="draft.appendPlaylistId" tone="accent">Append</Badge>
            </div>
            <div class="text-xs text-[var(--muted-foreground)]">
              Updated {{ new Date(draft.updatedAt).toLocaleString() }} ·
              {{ draft.rawLines.split(/\r?\n/).filter((l) => l.trim()).length }} lines
            </div>
          </div>

          <div class="flex items-center gap-2">
            <Button variant="secondary" size="sm" @click="loadDraftIntoGenerator(draft)">
              <FolderOpen class="h-3.5 w-3.5" />
              Open in Generator
            </Button>
            <Button variant="ghost" size="icon" @click="playlistStore.deleteDraft(draft.id)">
              <Trash2 class="h-4 w-4 text-red-500" />
            </Button>
          </div>
        </div>
      </div>
    </section>

    <!-- Run History -->
    <section class="rounded-2xl border border-[var(--border)] bg-[var(--card)] p-5 shadow-xs space-y-4">
      <div>
        <h2 class="text-base font-semibold">Generation Run History</h2>
        <p class="text-xs text-[var(--muted-foreground)]">
          Published playlists, skipped track logs, and quota-interrupted runs ready to resume.
        </p>
      </div>

      <div
        v-if="resumeMessage"
        class="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs"
      >
        {{ resumeMessage }}
      </div>

      <div
        v-if="playlistStore.history.length === 0"
        class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-5 text-center text-xs text-[var(--muted-foreground)]"
      >
        No playlist runs recorded yet.
      </div>

      <div v-else class="divide-y divide-[var(--border)]">
        <div
          v-for="entry in playlistStore.history"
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
            <div class="text-xs text-[var(--muted-foreground)]">
              {{ new Date(entry.createdAt).toLocaleString() }} · Added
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
              <Play class="h-3.5 w-3.5" />
              Resume ({{ entry.pendingTracks.length }})
            </Button>
            <Button
              v-if="entry.skippedLines.length > 0"
              variant="outline"
              size="sm"
              @click="copySkipped(entry)"
            >
              <Check v-if="copiedRunId === entry.id" class="h-3.5 w-3.5 text-emerald-500" />
              <Copy v-else class="h-3.5 w-3.5" />
              Copy Skipped ({{ entry.skippedLines.length }})
            </Button>
            <Button variant="secondary" size="sm" @click="openExternalUrl(entry.playlistUrl)">
              <ExternalLink class="h-3.5 w-3.5" />
              Open
            </Button>
            <Button variant="ghost" size="icon" @click="playlistStore.deleteHistory(entry.id)">
              <Trash2 class="h-4 w-4 text-red-500" />
            </Button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
