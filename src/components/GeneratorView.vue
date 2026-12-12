<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { BookmarkPlus, Check, Eye, FolderOpen, Loader2, RefreshCw, RotateCcw, Search, Sparkles, WandSparkles, X } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import AiPromptModal from '@/components/AiPromptModal.vue';
import ResolveReviewTable from '@/components/ResolveReviewTable.vue';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { isDesktopHostRef, pickDownloadFolder } from '@/services/platform.ts';
import { buildAiPlaylistPrompt } from '@/utils/aiPrompt.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { joinPreviewPath, stripIllegalFilenameChars } from '@/utils/downloadPaths.ts';
import { previewTracklist } from '@/utils/parserPreview.ts';
import { useConfirmAction, useTransientFlag } from '@/utils/useTransientFlag.ts';

const emit = defineEmits<{
  (e: 'navigateDownloads'): void;
}>();

const gen = useGeneratorStore();
const playlistStore = usePlaylistStore();
const authStore = useAuthStore();

const { active: draftSavedFeedback, trigger: triggerDraftSaved } = useTransientFlag(1800);
const { active: folderSavedFeedback, trigger: triggerFolderSaved } = useTransientFlag(1800);
const { active: aiPromptCopied, trigger: triggerAiPromptCopied } = useTransientFlag(1800);
const { confirmingKey, requestOrConfirm } = useConfirmAction(3000);
const aiPromptModalOpen = ref(false);
const libraryBaseDirInput = ref('');

watch(
  () => authStore.settingsView?.settings.downloadBaseDir,
  (val) => {
    libraryBaseDirInput.value = val ?? '';
  },
  { immediate: true }
);

const debouncedRawLines = ref(gen.rawLines);
let debounceTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  () => gen.rawLines,
  (val) => {
    if (debounceTimer !== null) clearTimeout(debounceTimer);
    if (!val.trim()) {
      debouncedRawLines.value = val;
      return;
    }
    debounceTimer = setTimeout(() => {
      debouncedRawLines.value = val;
      debounceTimer = null;
    }, 150);
  }
);
onBeforeUnmount(() => {
  if (debounceTimer !== null) clearTimeout(debounceTimer);
});

const preview = computed(() => previewTracklist(debouncedRawLines.value));
const hasEditorContent = computed(
  () => Boolean(gen.rawLines.trim() || gen.resolvedRows.length > 0 || gen.playlistName.trim())
);

async function handleSaveDraft() {
  try {
    await gen.saveAsDraft();
    triggerDraftSaved();
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  }
}

function handleClear() {
  if (!hasEditorContent.value) {
    gen.resetAll();
    return;
  }
  requestOrConfirm('clear', () => gen.resetAll());
}

function handleEditorShortcut() {
  if (!gen.resolving && gen.rawLines.trim()) {
    void gen.startResolve();
  }
}

function handlePlaylistSelect(e: Event) {
  const id = (e.target as HTMLSelectElement).value;
  const found = playlistStore.playlists.find((p) => p.id === id);
  if (found) {
    gen.setAppendTarget(found.id, found.title, found.itemCount);
  }
}

const defaultDownloadPreview = computed(() => {
  const base = authStore.settingsView?.resolvedDownloadBaseDir ?? '';
  return joinPreviewPath(base, gen.effectivePlaylistTitle);
});

async function persistLibraryBaseDir(nextRaw: string) {
  const normalized = nextRaw.trim() || null;
  const current = authStore.settingsView?.settings.downloadBaseDir?.trim() || null;
  if (normalized === current) {
    libraryBaseDirInput.value = current ?? '';
    return;
  }
  try {
    await authStore.patchSettings({ downloadBaseDir: normalized });
    libraryBaseDirInput.value = normalized ?? '';
    triggerFolderSaved();
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  }
}

async function handleBrowseFolder() {
  const chosen = await pickDownloadFolder(
    libraryBaseDirInput.value.trim() || authStore.settingsView?.resolvedDownloadBaseDir
  );
  if (chosen) {
    libraryBaseDirInput.value = chosen;
    await persistLibraryBaseDir(chosen);
  }
}

function handlePlaylistNameInput(e: Event) {
  const input = e.target as HTMLInputElement;
  const raw = input.value;
  const cleaned = stripIllegalFilenameChars(raw);
  if (cleaned !== raw) {
    const cursor = input.selectionStart ?? raw.length;
    const removedBeforeCursor =
      cursor - stripIllegalFilenameChars(raw.slice(0, cursor)).length;
    const nextCursor = Math.max(0, cursor - removedBeforeCursor);
    input.value = cleaned;
    input.setSelectionRange(nextCursor, nextCursor);
  }
  gen.playlistName = cleaned;
}

async function handleCopyAiPrompt() {
  const prompt = buildAiPlaylistPrompt({
    mode: gen.mode,
    playlistName: gen.playlistName,
    playlistDescription: gen.playlistDescription,
    appendPlaylistTitle: gen.appendPlaylistTitle,
    appendPlaylistItemCount: gen.appendPlaylistItemCount,
    rawLines: gen.rawLines,
    includeContext: true,
  });
  try {
    await copyTextToClipboard(prompt);
    gen.actionError = null;
    triggerAiPromptCopied();
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <div class="space-y-6">
    <section class="rounded-2xl border border-[var(--border)] bg-[var(--card)] p-3.5 sm:p-5 shadow-xs space-y-4 sm:space-y-5">
      <!-- Target Mode Switch -->
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex w-full sm:w-auto sm:inline-flex rounded-xl bg-[var(--muted)] p-1">
          <button
            type="button"
            :class="[
              'flex-1 sm:flex-none text-center rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors',
              gen.mode === 'new'
                ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
                : 'text-[var(--muted-foreground)]',
            ]"
            @click="gen.mode = 'new'"
          >
            Create New Playlist
          </button>
          <button
            type="button"
            :class="[
              'flex-1 sm:flex-none text-center rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors',
              gen.mode === 'append'
                ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
                : 'text-[var(--muted-foreground)]',
            ]"
            @click="
              gen.mode = 'append';
              if (authStore.status.connected && playlistStore.playlists.length === 0) {
                playlistStore.refreshPlaylists();
              }
            "
          >
            Append to Existing
          </button>
        </div>

        <div class="flex w-full sm:w-auto items-center justify-end gap-2">
          <Button variant="outline" size="sm" :disabled="!gen.rawLines.trim()" @click="handleSaveDraft">
            <Check v-if="draftSavedFeedback" class="h-3.5 w-3.5 text-emerald-500" />
            <BookmarkPlus v-else class="h-3.5 w-3.5" />
            {{ draftSavedFeedback ? 'Draft Saved!' : 'Save Draft' }}
          </Button>
          <Button
            :variant="confirmingKey === 'clear' ? 'danger' : 'ghost'"
            size="sm"
            :disabled="!hasEditorContent"
            @click="handleClear"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            {{ confirmingKey === 'clear' ? 'Confirm Clear?' : 'Clear' }}
          </Button>
        </div>
      </div>

      <!-- Playlist Metadata Form -->
      <div v-if="gen.mode === 'new'" class="grid gap-4 sm:grid-cols-3">
        <div class="sm:col-span-2 space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Playlist Name</label>
          <input
            :value="gen.playlistName"
            type="text"
            placeholder="Late Night Studio Mix"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
            @input="handlePlaylistNameInput"
          />
        </div>
        <div class="space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Visibility</label>
          <select
            v-model="gen.privacy"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
          >
            <option value="public">Public (Default)</option>
            <option value="unlisted">Unlisted</option>
            <option value="private">Private</option>
          </select>
        </div>
        <div class="sm:col-span-3 space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Description (Optional)</label>
          <input
            v-model="gen.playlistDescription"
            type="text"
            placeholder="Official studio masters curated with YTM-Deck"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
          />
        </div>
      </div>

      <div v-else class="space-y-2">
        <label class="text-xs font-medium text-[var(--muted-foreground)]">
          Target Playlist (Existing tracks will be auto-skipped)
        </label>
        <div class="flex gap-2">
          <select
            :value="gen.appendPlaylistId ?? ''"
            class="min-w-0 flex-1 rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
            @change="handlePlaylistSelect"
          >
            <option value="" disabled>Select one of your YouTube playlists...</option>
            <option v-for="pl in playlistStore.playlists" :key="pl.id" :value="pl.id">
              {{ pl.title }} ({{ pl.itemCount }} tracks · {{ pl.privacyStatus }})
            </option>
          </select>
          <Button
            variant="outline"
            :disabled="!authStore.status.connected || playlistStore.loadingPlaylists"
            @click="playlistStore.refreshPlaylists"
          >
            <RefreshCw :class="['h-3.5 w-3.5', playlistStore.loadingPlaylists && 'animate-spin']" />
            Refresh
          </Button>
        </div>
      </div>

      <!-- Poordooytify Library Folder -->
      <div class="space-y-1.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">
            Poordooytify Library Folder (stores <code class="font-mono">.opus</code> audio + relative <code class="font-mono">.m3u8</code>)
          </label>
          <span
            v-if="folderSavedFeedback"
            class="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-600 dark:text-emerald-400"
          >
            <Check class="h-3 w-3" />
            Saved
          </span>
          <span
            v-else-if="!isDesktopHostRef"
            class="text-[11px] text-[var(--muted-foreground)]"
          >
            Synced from desktop host settings
          </span>
        </div>

        <template v-if="isDesktopHostRef">
          <div class="flex flex-wrap items-center gap-2">
            <input
              v-model="libraryBaseDirInput"
              type="text"
              :placeholder="authStore.settingsView?.defaultDownloadBaseDir || 'Music/ytm-deck'"
              class="min-w-0 flex-1 rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 font-mono text-xs focus:outline-none focus:ring-2 focus:ring-rose-500/50"
              @blur="persistLibraryBaseDir(libraryBaseDirInput)"
              @keydown.enter.prevent="persistLibraryBaseDir(libraryBaseDirInput)"
            />
            <Button variant="outline" size="sm" @click="handleBrowseFolder">
              <FolderOpen class="h-3.5 w-3.5" />
              Browse
            </Button>
            <Button
              v-if="libraryBaseDirInput.trim()"
              variant="ghost"
              size="sm"
              @click="
                libraryBaseDirInput = '';
                void persistLibraryBaseDir('');
              "
            >
              Reset
            </Button>
          </div>
          <div class="text-[11px] font-mono text-[var(--muted-foreground)] truncate" :title="defaultDownloadPreview">
            Playlist output: {{ defaultDownloadPreview }}
          </div>
        </template>
        <div
          v-else
          class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 px-3.5 py-2 font-mono text-xs text-[var(--muted-foreground)] truncate"
          :title="defaultDownloadPreview"
        >
          {{ defaultDownloadPreview }}
        </div>
      </div>

      <!-- Song List Editor -->
      <div class="space-y-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">
            Song List (one per line: <code class="font-mono">Artist - Title</code>)
          </label>
          <div class="flex flex-wrap items-center gap-1.5">
            <Badge tone="neutral">{{ preview.validLines }} songs</Badge>
            <Badge v-if="preview.duplicateLines > 0" tone="warning">
              {{ preview.duplicateLines }} duplicate(s)
            </Badge>
            <Badge v-if="preview.missingSeparatorLines > 0" tone="danger">
              {{ preview.missingSeparatorLines }} missing "-"
            </Badge>
            <div class="flex flex-wrap items-center gap-1.5 pl-1">
              <span
                v-if="!gen.rawLines.trim()"
                class="mr-1 text-[11px] text-[var(--muted-foreground)]"
              >
                Not sure what to add?
              </span>
              <Button
                variant="outline"
                size="sm"
                title="Copy AI curation prompt for Gemini or ChatGPT"
                @click="handleCopyAiPrompt"
              >
                <Check v-if="aiPromptCopied" class="h-3.5 w-3.5 text-emerald-500" />
                <WandSparkles v-else class="h-3.5 w-3.5" />
                {{ aiPromptCopied ? 'Prompt Copied!' : 'Copy AI Prompt' }}
              </Button>
              <Button
                variant="ghost"
                size="icon"
                class="h-8 w-8"
                aria-label="Preview AI prompt"
                title="Preview AI prompt & open Gemini/ChatGPT"
                @click="aiPromptModalOpen = true"
              >
                <Eye class="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        </div>
        <textarea
          v-model="gen.rawLines"
          rows="9"
          class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] p-3.5 font-mono text-sm sm:text-xs leading-relaxed focus:outline-none focus:ring-2 focus:ring-rose-500/50"
          placeholder="Daft Punk - Instant Crush&#10;Radiohead - Weird Fishes/Arpeggi&#10;Fleetwood Mac - Dreams&#10;Blink-182 - All the Small Things"
          @keydown.ctrl.enter.prevent="handleEditorShortcut"
          @keydown.meta.enter.prevent="handleEditorShortcut"
        />
        <p class="text-[11px] text-[var(--muted-foreground)]">
          Tip: <span class="hidden sm:inline">Press <kbd class="rounded border border-[var(--border)] bg-[var(--muted)] px-1 py-0.5 font-mono text-[10px]">Ctrl+Enter</kbd> to resolve. </span>Add <code class="font-mono">(Live)</code> or <code class="font-mono">(Acoustic)</code> only when you want non-studio versions.
        </p>
      </div>

      <!-- Matching Options & CTA -->
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex flex-col gap-2 text-xs">
          <label class="inline-flex items-center gap-2 cursor-pointer">
            <input v-model="gen.verifyAutoGenerated" type="checkbox" class="h-4 w-4 accent-rose-600" />
            <span>
              Verify matched tracks via Data API (<code>"Auto-generated by YouTube"</code>, 1 unit / 50 songs)
            </span>
          </label>
          <label class="inline-flex items-center gap-2 cursor-pointer">
            <input v-model="gen.autoPublish" type="checkbox" class="h-4 w-4 accent-rose-600" />
            <span>Auto-publish immediately after resolving (skip manual Review)</span>
          </label>
        </div>

        <Button
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.resolving || !gen.rawLines.trim()"
          @click="gen.startResolve"
        >
          <Loader2 v-if="gen.resolving" class="h-4 w-4 animate-spin" />
          <Sparkles v-else-if="gen.autoPublish" class="h-4 w-4" />
          <Search v-else class="h-4 w-4" />
          {{
            gen.resolving
              ? `Resolving (${gen.resolveProgressCompleted}/${gen.resolveProgressTotal})...`
              : gen.autoPublish
                ? 'Resolve & Auto-Publish'
                : 'Resolve Tracks (0 Search Quota)'
          }}
        </Button>
      </div>

      <div
        v-if="gen.actionError"
        class="flex items-start justify-between gap-3 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-600 dark:text-red-400"
      >
        <span>{{ gen.actionError }}</span>
        <button
          type="button"
          aria-label="Dismiss error"
          class="shrink-0 rounded p-0.5 hover:bg-red-500/20 cursor-pointer"
          @click="gen.actionError = null"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    </section>

    <ResolveReviewTable @navigate-downloads="emit('navigateDownloads')" />
    <AiPromptModal v-model:open="aiPromptModalOpen" />
  </div>
</template>
