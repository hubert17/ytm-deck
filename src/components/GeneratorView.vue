<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import {
  AlertTriangle,
  BookmarkPlus,
  Check,
  CheckCircle2,
  ExternalLink,
  Eye,
  FilePlus2,
  FolderOpen,
  Loader2,
  MoreVertical,
  PlusSquare,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Trash2,
  X,
} from '@lucide/vue';
import {
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuItemIndicator,
  DropdownMenuPortal,
  DropdownMenuRoot,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from 'reka-ui';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import Dialog from '@/components/ui/Dialog.vue';
import AiPromptModal from '@/components/AiPromptModal.vue';
import AiPromptSplitButton from '@/components/AiPromptSplitButton.vue';
import ResolveReviewTable from '@/components/ResolveReviewTable.vue';
import SimpleSongList from '@/components/SimpleSongList.vue';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import {
  isDesktopHostRef,
  openExternalUrl,
  pickDownloadFolder,
  platformModeRef,
} from '@/services/platform.ts';
import {
  AI_CHAT_TARGETS,
  AI_PROMPT_ALL_PRESETS,
  buildAiPlaylistPrompt,
  type AiPromptPreset,
} from '@/utils/aiPrompt.ts';
import {
  isPoordooytifyPlugin,
  pluginUsername,
  stripOwnerSuffix,
} from '@/utils/clientContext.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { joinPlaylistM3u8PreviewPath, stripIllegalFilenameChars } from '@/utils/downloadPaths.ts';
import { CATEGORY_OPTION_GROUPS } from '@/utils/categories.ts';
import { parseSimpleSongRows, previewTracklist } from '@/utils/parserPreview.ts';
import { useConfirmAction, useTransientFlag } from '@/utils/useTransientFlag.ts';

const emit = defineEmits<{
  (e: 'navigateDownloads'): void;
  (e: 'navigateDrafts'): void;
}>();

const gen = useGeneratorStore();
const playlistStore = usePlaylistStore();
const authStore = useAuthStore();

const { active: draftSavedFeedback, trigger: triggerDraftSaved } = useTransientFlag(1800);
const { active: folderSavedFeedback, trigger: triggerFolderSaved } = useTransientFlag(1800);
const { active: aiPromptCopied, trigger: triggerAiPromptCopied } = useTransientFlag(1800);
const { confirmingKey, requestOrConfirm } = useConfirmAction(3000);
const aiPromptModalOpen = ref(false);
const showAiCopiedGuide = ref(false);
const showSimpleSkippedReview = ref(false);
const simpleReviewRef = ref<HTMLElement | null>(null);
const lastCopiedPreset = ref<AiPromptPreset>('curator');
const libraryBaseDirInput = ref('');
const PLAYLIST_NAME_MAX_RECOMMENDED = 32;
const isPlaylistNameLong = computed(
  () => gen.playlistName.length > PLAYLIST_NAME_MAX_RECOMMENDED
);

const PLUGIN_VIEW_MODE_KEY = 'ytm-deck:plugin-view-mode';
const pluginViewMode = ref<'simple' | 'advanced'>(
  typeof localStorage !== 'undefined' &&
    localStorage.getItem(PLUGIN_VIEW_MODE_KEY) === 'advanced'
    ? 'advanced'
    : 'simple'
);
const isSimpleView = computed(
  () => isPoordooytifyPlugin && pluginViewMode.value === 'simple'
);

function setPluginViewMode(next: 'simple' | 'advanced') {
  pluginViewMode.value = next;
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(PLUGIN_VIEW_MODE_KEY, next);
    }
  } catch {
    // Ignore storage errors
  }
}

watch(
  () => [gen.resolving, gen.resolvedRows.length] as const,
  ([resolving, len]) => {
    if (resolving || len === 0) {
      showSimpleSkippedReview.value = false;
    }
  }
);

async function openSimpleSkippedReview() {
  showSimpleSkippedReview.value = true;
  await nextTick();
  simpleReviewRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' });
}

watch(
  () => gen.mode,
  (m) => {
    if (isPoordooytifyPlugin && m !== 'new') {
      gen.mode = 'new';
    }
  },
  { immediate: true }
);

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
  if (playlistCheckTimer !== null) clearTimeout(playlistCheckTimer);
});

let playlistCheckTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  () => [gen.playlistName, gen.mode, platformModeRef.value] as const,
  ([name, mode, plat]) => {
    if (playlistCheckTimer !== null) {
      clearTimeout(playlistCheckTimer);
      playlistCheckTimer = null;
    }
    if (plat === 'static-preview' || mode === 'append' || !name.trim()) {
      gen.existingPlaylistInfo = null;
      return;
    }
    playlistCheckTimer = setTimeout(() => {
      playlistCheckTimer = null;
      void gen.checkExistingPlaylist();
    }, 300);
  },
  { immediate: true }
);

async function handleConflictAppend() {
  const batch = await gen.downloadResolvedNow({
    appendModeOverride: true,
    replaceExisting: false,
  });
  if (batch) emit('navigateDownloads');
}

async function handleConflictSaveNew() {
  const suggested = gen.pendingConflictCheck?.suggestedNewName;
  if (!suggested) return;
  const batch = await gen.downloadResolvedNow({
    playlistNameOverride: suggested,
    appendModeOverride: false,
    replaceExisting: false,
  });
  if (batch) emit('navigateDownloads');
}

async function handleConflictReplace() {
  const batch = await gen.downloadResolvedNow({
    appendModeOverride: false,
    replaceExisting: true,
  });
  if (batch) emit('navigateDownloads');
}

const preview = computed(() => previewTracklist(debouncedRawLines.value));
const simpleSongRows = computed(() => parseSimpleSongRows(gen.rawLines));
const hasEditorContent = computed(
  () => Boolean(gen.rawLines.trim() || gen.resolvedRows.length > 0 || gen.playlistName.trim())
);

const isSimpleBusy = computed(() => gen.resolving || gen.startingDownload);
const simpleProgressLabel = computed(() => {
  if (gen.resolvePhase === 'publishing' || gen.startingDownload) {
    return 'Adding to queue...';
  }
  if (gen.resolvePhase === 'verifying') {
    return 'Verifying studio tracks...';
  }
  if (gen.resolvePhase === 'resolving' && gen.resolveProgressTotal > 0) {
    return `Finding songs (${gen.resolveProgressCompleted}/${gen.resolveProgressTotal})...`;
  }
  return 'Preparing song list...';
});

function handleSimpleLinesUpdate(nextRaw: string) {
  gen.rawLines = nextRaw;
  gen.clearResolveState();
}

async function handleSimpleFindSongs() {
  if (isSimpleBusy.value || simpleSongRows.value.length === 0) return;
  await gen.startResolve({ forceAutoPublish: true });
  if (gen.activeDownloadBatchId) {
    emit('navigateDownloads');
  }
}

async function handleSimpleQueueResolved() {
  const batch = await gen.requestDownloadResolved();
  if (batch) {
    emit('navigateDownloads');
  }
}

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
    showAiCopiedGuide.value = false;
    gen.resetAll();
    return;
  }
  requestOrConfirm('clear', () => {
    showAiCopiedGuide.value = false;
    gen.resetAll();
  });
}

async function handleStartResolve() {
  await gen.startResolve();
  if (isPoordooytifyPlugin && gen.autoPublish && gen.activeDownloadBatchId) {
    emit('navigateDownloads');
  }
}

function handleEditorShortcut() {
  if (!gen.resolving && gen.rawLines.trim()) {
    void handleStartResolve();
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
  return joinPlaylistM3u8PreviewPath(base, gen.effectivePlaylistTitle);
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

const copiedButtonLabel = computed(() => {
  if (!aiPromptCopied.value) return null;
  const meta = AI_PROMPT_ALL_PRESETS.find((p) => p.id === lastCopiedPreset.value);
  return meta?.copiedLabel ?? 'Prompt Copied!';
});

const pluginAiButtonLabel = computed(() => {
  if (isSimpleView.value) {
    return simpleSongRows.value.length > 0 ? 'Ask AI for More Songs' : 'Ask AI for Songs';
  }
  return gen.rawLines.trim()
    ? 'Need more songs? Copy AI Prompt'
    : 'Need song ideas? Copy AI Prompt';
});

const aiCopiedGuideTitle = computed(() => {
  switch (lastCopiedPreset.value) {
    case 'greatest-hits':
      return 'Greatest Hits prompt copied!';
    case 'reformat-messy':
      return 'Reformat prompt copied!';
    case 'mood-occasion':
      return 'Mood & Occasion prompt copied!';
    default:
      return 'Prompt copied!';
  }
});

const aiCopiedGuideMessage = computed(() => {
  const pasteAction = isSimpleView.value
    ? simpleSongRows.value.length > 0
      ? 'copy the generated song list, then tap Paste More below.'
      : 'copy the generated song list, then tap Paste Songs below.'
    : 'then paste the generated song list below.';

  switch (lastCopiedPreset.value) {
    case 'reformat-messy':
      return isSimpleView.value
        ? `Paste it into ChatGPT or Gemini along with your messy song list or screenshot, ${
            simpleSongRows.value.length > 0
              ? 'copy the cleaned list, then tap Paste More below.'
              : 'copy the cleaned list, then tap Paste Songs below.'
          }`
        : 'Paste it into ChatGPT or Gemini along with your messy song list or screenshot, then paste the cleaned list below.';
    case 'greatest-hits':
      return `Paste it into ChatGPT or Gemini, answer the quick questions, ${pasteAction}`;
    default:
      return `Paste it into ChatGPT or Gemini, answer the quick questions, ${pasteAction}`;
  }
});

function openPromptPreview(preset?: AiPromptPreset) {
  if (preset) {
    lastCopiedPreset.value = preset;
  }
  aiPromptModalOpen.value = true;
}

async function handleCopyAiPrompt(preset: AiPromptPreset = 'curator') {
  const prompt = buildAiPlaylistPrompt({
    mode: gen.mode,
    playlistName: gen.playlistName,
    playlistDescription: gen.playlistDescription,
    appendPlaylistTitle: gen.appendPlaylistTitle,
    appendPlaylistItemCount: gen.appendPlaylistItemCount,
    rawLines: gen.rawLines,
    includeContext: true,
    brand: isPoordooytifyPlugin ? 'poordooytify' : 'ytm-deck',
    preset,
  });
  try {
    await copyTextToClipboard(prompt);
    gen.actionError = null;
    lastCopiedPreset.value = preset;
    triggerAiPromptCopied();
    if (isPoordooytifyPlugin) {
      showAiCopiedGuide.value = true;
    }
  } catch (e) {
    gen.actionError = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <div class="space-y-6">
    <section class="sm:rounded-2xl sm:border sm:border-[var(--border)] sm:bg-[var(--card)] sm:p-5 sm:shadow-xs space-y-4 sm:space-y-5">
      <!-- Target Mode Switch (Desktop & Standalone Web) -->
      <div
        v-if="!isPoordooytifyPlugin"
        class="flex flex-wrap items-center justify-between gap-3"
      >
        <div
          class="flex w-full sm:w-auto sm:inline-flex rounded-xl bg-[var(--muted)] p-1"
        >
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

      <!-- Plugin Toolbar (New / Open / Save / More) -->
      <div
        v-if="isPoordooytifyPlugin"
        class="flex items-center justify-end gap-1.5 border-b border-[var(--border)] pb-3"
      >
        <Button
          :variant="confirmingKey === 'clear' ? 'danger' : 'ghost'"
          size="sm"
          :disabled="!hasEditorContent"
          @click="handleClear"
        >
          <FilePlus2 class="h-3.5 w-3.5" />
          {{ confirmingKey === 'clear' ? 'Confirm New?' : 'New' }}
        </Button>
        <Button variant="ghost" size="sm" @click="emit('navigateDrafts')">
          <FolderOpen class="h-3.5 w-3.5" />
          Open
        </Button>
        <Button variant="outline" size="sm" :disabled="!gen.rawLines.trim()" @click="handleSaveDraft">
          <Check v-if="draftSavedFeedback" class="h-3.5 w-3.5 text-emerald-500" />
          <BookmarkPlus v-else class="h-3.5 w-3.5" />
          {{ draftSavedFeedback ? 'Saved!' : 'Save' }}
        </Button>

        <DropdownMenuRoot>
          <DropdownMenuTrigger as-child>
            <Button
              variant="ghost"
              size="icon"
              class="h-8 w-8"
              aria-label="More options"
              title="More options"
            >
              <MoreVertical class="h-4 w-4" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuPortal>
            <DropdownMenuContent
              align="end"
              :side-offset="6"
              class="z-50 w-56 rounded-xl border border-[var(--border)] bg-[var(--card)] p-1.5 text-[var(--card-foreground)] shadow-xl focus:outline-none"
            >
              <DropdownMenuCheckboxItem
                :model-value="pluginViewMode === 'advanced'"
                class="relative flex items-center gap-2 rounded-lg py-2 pr-2.5 pl-8 text-xs font-medium outline-none cursor-pointer data-[highlighted]:bg-[var(--muted)]"
                @update:model-value="setPluginViewMode($event ? 'advanced' : 'simple')"
              >
                <span class="pointer-events-none absolute left-2.5 flex h-3.5 w-3.5 items-center justify-center">
                  <DropdownMenuItemIndicator>
                    <Check class="h-3.5 w-3.5 text-[var(--primary)]" />
                  </DropdownMenuItemIndicator>
                </span>
                <span>Advanced View</span>
              </DropdownMenuCheckboxItem>

              <DropdownMenuItem
                class="flex items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium outline-none cursor-pointer data-[highlighted]:bg-[var(--muted)]"
                @select="openPromptPreview()"
              >
                <Eye class="h-3.5 w-3.5 text-[var(--muted-foreground)]" />
                <span>Preview AI Prompt</span>
              </DropdownMenuItem>

              <template v-if="isSimpleView && gen.rowCounts.skipped > 0">
                <DropdownMenuSeparator class="my-1 h-px bg-[var(--border)]" />
                <DropdownMenuItem
                  class="flex items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium text-amber-700 dark:text-amber-300 outline-none cursor-pointer data-[highlighted]:bg-[var(--muted)]"
                  @select="openSimpleSkippedReview()"
                >
                  <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
                  <span>Review Skipped Songs ({{ gen.rowCounts.skipped }})</span>
                </DropdownMenuItem>
              </template>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
      </div>

      <!-- Playlist Metadata Form -->
      <div v-if="gen.mode === 'new' || isPoordooytifyPlugin" class="grid gap-4 sm:grid-cols-3">
        <div :class="[isPoordooytifyPlugin ? 'sm:col-span-3' : 'sm:col-span-2', 'space-y-1.5']">
          <div class="flex items-center justify-between gap-2">
            <label class="text-xs font-medium text-[var(--muted-foreground)]">Playlist Name</label>
            <span
              v-if="gen.playlistName.length > 0"
              :class="[
                'text-[11px] tabular-nums',
                isPlaylistNameLong
                  ? 'font-semibold text-orange-600 dark:text-orange-400'
                  : 'text-[var(--muted-foreground)]',
              ]"
            >
              {{ gen.playlistName.length }}/{{ PLAYLIST_NAME_MAX_RECOMMENDED }}
            </span>
          </div>
          <input
            :value="gen.playlistName"
            type="text"
            placeholder="Late Night Studio Mix"
            :class="[
              'w-full rounded-xl border bg-[var(--card)] sm:bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 transition-colors',
              isPlaylistNameLong
                ? 'border-orange-500 text-orange-600 dark:text-orange-400 focus:ring-orange-500/50'
                : 'border-[var(--input)] focus:ring-[var(--ring)]',
            ]"
            @input="handlePlaylistNameInput"
          />
          <p
            v-if="isPlaylistNameLong"
            class="text-[11px] text-orange-600 dark:text-orange-400"
          >
            Shorter titles (32 characters or fewer) display cleanly without getting cut off.
          </p>
          <div
            v-if="gen.existingPlaylistInfo?.exists && gen.playlistName.trim()"
            class="flex items-start gap-1.5 text-[11px] text-amber-700 dark:text-amber-300"
          >
            <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
            <span>
              Already exists in library ({{ gen.existingPlaylistInfo.existingTrackCount }} tracks) — you'll be asked to Append, Replace, or Save as new when publishing.
            </span>
          </div>
        </div>
        <div v-if="!isPoordooytifyPlugin" class="space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Visibility</label>
          <select
            v-model="gen.privacy"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
          >
            <option value="public">Public (Default)</option>
            <option value="unlisted">Unlisted</option>
            <option value="private">Private</option>
          </select>
        </div>
        <div v-if="!isPoordooytifyPlugin" class="sm:col-span-2 space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Description (Optional)</label>
          <input
            v-model="gen.playlistDescription"
            type="text"
            placeholder="Official studio masters curated with YTM-Deck"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
          />
        </div>
        <div v-if="!isPoordooytifyPlugin" class="space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Default Category (Optional)</label>
          <select
            :value="gen.defaultCategory ?? ''"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            @change="gen.defaultCategory = ($event.target as HTMLSelectElement).value || null"
          >
            <option value="">Auto</option>
            <optgroup v-for="grp in CATEGORY_OPTION_GROUPS" :key="grp.group" :label="grp.group">
              <option v-for="opt in grp.options" :key="opt.value" :value="opt.value">
                {{ opt.label }}
              </option>
            </optgroup>
          </select>
        </div>
      </div>

      <div v-else class="space-y-2">
        <label class="text-xs font-medium text-[var(--muted-foreground)]">
          Target Playlist (Existing tracks will be auto-skipped)
        </label>
        <div class="flex gap-2">
          <select
            :value="gen.appendPlaylistId ?? ''"
            class="min-w-0 flex-1 rounded-xl border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-3.5 py-2 text-base sm:text-sm focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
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

      <!-- Poordooytify Library Folder (Desktop only) -->
      <div v-if="isDesktopHostRef" class="space-y-1.5">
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
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <input
            v-model="libraryBaseDirInput"
            type="text"
            :placeholder="authStore.settingsView?.defaultDownloadBaseDir || 'Music/ytm-deck'"
            class="min-w-0 flex-1 rounded-xl border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] px-3.5 py-2 font-mono text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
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
          Playlist .m3u8: {{ defaultDownloadPreview }}
        </div>
        <p class="text-[11px] text-[var(--muted-foreground)]">
          Audio tracks are stored once in categorized subfolders (<code class="font-mono">1980s/Silver_slow/</code>, <code class="font-mono">OPM/</code>, etc.) to prevent duplicates across playlists.
        </p>
      </div>

      <!-- Song List Editor -->
      <div class="space-y-2.5">
        <template v-if="isPoordooytifyPlugin">
          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <label class="text-xs font-semibold text-[var(--foreground)]">Song List</label>
              <div v-if="isSimpleView" class="flex items-center gap-1.5">
                <Badge tone="neutral">
                  {{ simpleSongRows.length }} {{ simpleSongRows.length === 1 ? 'song' : 'songs' }}
                </Badge>
              </div>
              <div v-else class="flex flex-wrap items-center justify-end gap-1.5">
                <Badge tone="neutral">{{ preview.validLines }} songs</Badge>
                <Badge v-if="preview.categorizedLines > 0" tone="accent">
                  {{ preview.categorizedLines }} categorized
                </Badge>
                <Badge v-if="preview.duplicateLines > 0" tone="warning">
                  {{ preview.duplicateLines }} duplicate(s)
                </Badge>
                <Badge v-if="preview.missingSeparatorLines > 0" tone="danger">
                  {{ preview.missingSeparatorLines }} missing "-"
                </Badge>
              </div>
            </div>
            <p v-if="!isSimpleView" class="text-[11px] text-[var(--muted-foreground)]">
              One per line: <code class="font-mono">Artist - Title</code>
            </p>
          </div>

          <AiPromptSplitButton
            size="lg"
            variant="accent"
            :primary-label="pluginAiButtonLabel"
            :copied-label="copiedButtonLabel"
            @copy="handleCopyAiPrompt"
          />

          <div
            v-if="showAiCopiedGuide"
            class="rounded-xl border border-emerald-500/35 bg-emerald-500/10 p-3 text-xs space-y-2"
          >
            <div class="flex items-start justify-between gap-2">
              <div class="flex items-start gap-2 min-w-0">
                <CheckCircle2 class="mt-0.5 h-4 w-4 shrink-0 text-emerald-500" />
                <div class="space-y-0.5">
                  <div class="font-semibold text-emerald-700 dark:text-emerald-300">
                    {{ aiCopiedGuideTitle }}
                  </div>
                  <p class="text-[var(--muted-foreground)] leading-relaxed">
                    {{ aiCopiedGuideMessage }}
                  </p>
                </div>
              </div>
              <button
                type="button"
                aria-label="Dismiss prompt guide"
                class="shrink-0 rounded p-0.5 text-[var(--muted-foreground)] hover:text-[var(--foreground)] cursor-pointer"
                @click="showAiCopiedGuide = false"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            </div>

            <div class="flex flex-wrap items-center justify-center sm:justify-start gap-2 pt-0.5">
              <Button
                v-for="target in AI_CHAT_TARGETS"
                :key="target.id"
                variant="outline"
                size="sm"
                @click="openExternalUrl(target.url)"
              >
                <ExternalLink class="h-3 w-3" />
                {{ target.label }}
              </Button>
            </div>
          </div>
        </template>

        <div v-else class="flex flex-wrap items-center justify-between gap-2">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">
            Song List (one per line: <code class="font-mono">Artist - Title</code>)
          </label>
          <div class="flex flex-wrap items-center gap-1.5">
            <Badge tone="neutral">{{ preview.validLines }} songs</Badge>
            <Badge v-if="preview.categorizedLines > 0" tone="accent">
              {{ preview.categorizedLines }} categorized
            </Badge>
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
              <AiPromptSplitButton
                size="sm"
                variant="outline"
                primary-label="Copy AI Prompt"
                :copied-label="copiedButtonLabel"
                @copy="handleCopyAiPrompt"
              />
              <Button
                variant="ghost"
                size="icon"
                class="h-8 w-8"
                aria-label="Preview AI prompt"
                title="Preview AI prompt & open Gemini/ChatGPT"
                @click="openPromptPreview()"
              >
                <Eye class="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        </div>

        <SimpleSongList
          v-if="isSimpleView"
          :raw-lines="gen.rawLines"
          :disabled="isSimpleBusy"
          @update:raw-lines="handleSimpleLinesUpdate"
          @pasted="showAiCopiedGuide = false"
        />

        <template v-else>
          <textarea
            v-model="gen.rawLines"
            rows="9"
            wrap="off"
            class="w-full whitespace-pre overflow-auto rounded-xl border border-[var(--input)] bg-[var(--card)] sm:bg-[var(--background)] p-3 sm:p-3.5 font-mono text-sm sm:text-xs leading-relaxed focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            placeholder="James Ingram - Just Once : 1980s, slow&#10;Ric Segreto - Don't Know What To Do : OPM, 1980s, slow&#10;YOASOBI - Idol : Japanese&#10;Fleetwood Mac - Dreams"
            @paste="showAiCopiedGuide = false"
            @keydown.ctrl.enter.prevent="handleEditorShortcut"
            @keydown.meta.enter.prevent="handleEditorShortcut"
          />
          <p class="text-[11px] text-[var(--muted-foreground)]">
            Tip: <span class="hidden sm:inline">Press <kbd class="rounded border border-[var(--border)] bg-[var(--muted)] px-1 py-0.5 font-mono text-[10px]">Ctrl+Enter</kbd> to resolve. </span>Optional category suffix: <code class="font-mono">: 1980s, slow</code> or <code class="font-mono">: OPM, 1980s, slow</code>. Add <code class="font-mono">(Live)</code> or <code class="font-mono">(Acoustic)</code> only when you want non-studio versions.
          </p>
        </template>
      </div>

      <!-- Matching Options & CTA -->
      <template v-if="isSimpleView">
        <div class="space-y-3 pt-1">
          <button
            type="button"
            :disabled="isSimpleBusy || simpleSongRows.length === 0"
            :class="[
              'relative overflow-hidden w-full rounded-xl h-11 px-5 text-sm font-semibold shadow-sm transition-all flex items-center justify-center',
              isSimpleBusy
                ? 'bg-[var(--muted-foreground)]/40 text-white cursor-wait shadow-none'
                : simpleSongRows.length > 0
                  ? 'bg-[var(--primary)] hover:bg-[var(--primary-hover)] text-[var(--primary-foreground)] cursor-pointer active:scale-[0.99]'
                  : 'bg-[var(--primary)]/50 text-[var(--primary-foreground)]/80 cursor-not-allowed shadow-none',
            ]"
            @click="handleSimpleFindSongs"
          >
            <div
              v-if="isSimpleBusy"
              class="absolute inset-y-0 left-0 bg-[var(--primary)] transition-[width] duration-300 ease-out"
              :style="{ width: `${Math.max(6, Math.min(100, gen.resolveProgressPercent))}%` }"
            />
            <span class="relative z-10 flex items-center justify-center gap-2 max-w-full">
              <Loader2 v-if="isSimpleBusy" class="h-4 w-4 animate-spin shrink-0" />
              <Search v-else class="h-4 w-4 shrink-0" />
              <span class="truncate">
                {{ isSimpleBusy ? simpleProgressLabel : 'Find Songs' }}
              </span>
              <span
                v-if="isSimpleBusy"
                class="shrink-0 tabular-nums font-bold"
              >
                {{ gen.resolveProgressPercent }}%
              </span>
            </span>
          </button>
          <span class="sr-only" role="status" aria-live="polite">
            {{ isSimpleBusy ? `${simpleProgressLabel} ${gen.resolveProgressPercent}%` : '' }}
          </span>

          <!-- Simple View Completion Summary & Queue Shortcut -->
          <div
            v-if="!isSimpleBusy && (gen.resolveSummary || gen.resolvedRows.length > 0)"
            :class="[
              'flex flex-col gap-2.5 rounded-xl border p-3.5 text-xs sm:flex-row sm:items-center sm:justify-between',
              gen.activeDownloadBatchId
                ? 'border-emerald-500/35 bg-emerald-500/10'
                : gen.rowCounts.includedMatched > 0
                  ? 'border-[var(--border)] bg-[var(--muted)]/50'
                  : 'border-amber-500/35 bg-amber-500/10',
            ]"
          >
            <div class="flex items-start gap-2 min-w-0">
              <CheckCircle2
                v-if="gen.activeDownloadBatchId || gen.rowCounts.includedMatched > 0"
                class="mt-0.5 h-4 w-4 shrink-0 text-emerald-500"
              />
              <AlertTriangle
                v-else
                class="mt-0.5 h-4 w-4 shrink-0 text-amber-500"
              />
              <div class="space-y-0.5 min-w-0">
                <div class="font-semibold text-[var(--foreground)]">
                  <template v-if="gen.activeDownloadBatchId">
                    Queued {{ gen.rowCounts.includedMatched }} of {{ gen.rowCounts.total }} songs
                  </template>
                  <template v-else-if="gen.rowCounts.includedMatched > 0">
                    Found {{ gen.rowCounts.includedMatched }} of {{ gen.rowCounts.total }} songs
                  </template>
                  <template v-else>
                    Couldn't find studio matches for these songs
                  </template>
                </div>
                <p
                  v-if="gen.rowCounts.skipped > 0"
                  class="text-[var(--muted-foreground)]"
                >
                  {{ gen.rowCounts.skipped }} song{{ gen.rowCounts.skipped === 1 ? ' was' : 's were' }} skipped.
                </p>
              </div>
            </div>

            <div class="flex flex-wrap items-center justify-end gap-2 shrink-0">
              <Button
                v-if="gen.queueAction === 'append'"
                variant="primary"
                size="sm"
                :disabled="gen.startingDownload"
                @click="handleSimpleQueueResolved"
              >
                Add {{ gen.pendingAppendRows.length }} to Queue
              </Button>
              <Button
                v-else-if="gen.activeDownloadBatchId"
                variant="primary"
                size="sm"
                @click="emit('navigateDownloads')"
              >
                View Queue
              </Button>
              <Button
                v-else-if="gen.rowCounts.includedMatched > 0"
                variant="primary"
                size="sm"
                @click="handleSimpleQueueResolved"
              >
                Add to Queue
              </Button>
              <Button
                v-if="gen.rowCounts.skipped > 0 || gen.rowCounts.includedMatched === 0"
                variant="ghost"
                size="sm"
                @click="openSimpleSkippedReview()"
              >
                {{ gen.rowCounts.includedMatched === 0 ? 'Review skipped songs' : `Review ${gen.rowCounts.skipped} skipped` }}
              </Button>
            </div>
          </div>

          <div
            v-if="showSimpleSkippedReview && gen.reviewSkippedLines.length > 0"
            ref="simpleReviewRef"
            class="pt-2"
          >
            <ResolveReviewTable
              variant="skipped"
              @close="showSimpleSkippedReview = false"
              @navigate-downloads="emit('navigateDownloads')"
            />
          </div>
        </div>
      </template>

      <div v-else class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex flex-col gap-2 text-xs">
          <label v-if="!isPoordooytifyPlugin" class="inline-flex items-center gap-2 cursor-pointer">
            <input v-model="gen.verifyAutoGenerated" type="checkbox" class="h-4 w-4 accent-[var(--primary)]" />
            <span>
              Verify matched tracks via Data API (<code>"Auto-generated by YouTube"</code>, 1 unit / 50 songs)
            </span>
          </label>
          <label class="inline-flex items-center gap-2 cursor-pointer">
            <input v-model="gen.autoPublish" type="checkbox" class="h-4 w-4 accent-[var(--primary)]" />
            <span>
              {{
                isPoordooytifyPlugin
                  ? 'Auto-publish to Poordooytify after resolving'
                  : 'Auto-publish immediately after resolving (skip manual Review)'
              }}
            </span>
          </label>
        </div>

        <Button
          size="lg"
          class="w-full sm:w-auto"
          :disabled="gen.resolving || !gen.rawLines.trim()"
          @click="handleStartResolve"
        >
          <Loader2 v-if="gen.resolving" class="h-4 w-4 animate-spin" />
          <Sparkles v-else-if="gen.autoPublish" class="h-4 w-4" />
          <Search v-else class="h-4 w-4" />
          {{
            gen.resolving
              ? `Resolving (${gen.resolveProgressCompleted}/${gen.resolveProgressTotal})...`
              : isPoordooytifyPlugin
                ? gen.autoPublish
                  ? 'Find & Publish'
                  : 'Find Songs'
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

    <ResolveReviewTable v-if="!isSimpleView" @navigate-downloads="emit('navigateDownloads')" />
    <AiPromptModal v-model:open="aiPromptModalOpen" :initial-preset="lastCopiedPreset" />

    <!-- Existing Playlist Conflict Choice Modal -->
    <Dialog
      :open="Boolean(gen.pendingConflictCheck)"
      title="Playlist Already Exists"
      max-width-class="max-w-md"
      @update:open="!$event && (gen.pendingConflictCheck = null)"
    >
      <div v-if="gen.pendingConflictCheck" class="space-y-4 text-xs">
        <p class="text-[var(--muted-foreground)] leading-relaxed">
          <strong class="text-[var(--foreground)]">
            “{{ stripOwnerSuffix(gen.pendingConflictCheck.playlistName, pluginUsername) }}”
          </strong>
          already exists in your library ({{ gen.pendingConflictCheck.existingTrackCount }}
          {{ gen.pendingConflictCheck.existingTrackCount === 1 ? 'track' : 'tracks' }}).
          How would you like to proceed?
        </p>

        <div class="space-y-2">
          <Button
            variant="primary"
            size="lg"
            class="w-full justify-start"
            :disabled="gen.startingDownload"
            @click="handleConflictAppend"
          >
            <PlusSquare class="h-4 w-4 shrink-0" />
            <span class="truncate">Append to Existing (keep old + add new)</span>
          </Button>

          <Button
            variant="outline"
            size="lg"
            class="w-full justify-start"
            :disabled="gen.startingDownload"
            @click="handleConflictSaveNew"
          >
            <BookmarkPlus class="h-4 w-4 shrink-0" />
            <span class="truncate">Save as “{{ gen.pendingConflictCheck.suggestedNewName }}”</span>
          </Button>

          <Button
            variant="outline"
            size="lg"
            class="w-full justify-start border-red-500/40 text-red-600 hover:bg-red-500/10 hover:text-red-600 dark:text-red-400"
            :disabled="gen.startingDownload"
            @click="handleConflictReplace"
          >
            <Trash2 class="h-4 w-4 shrink-0" />
            <span class="truncate">Replace Playlist (overwrite .m3u8)</span>
          </Button>
        </div>

        <div class="flex justify-end pt-1">
          <Button variant="ghost" size="sm" @click="gen.pendingConflictCheck = null">
            Cancel
          </Button>
        </div>
      </div>
    </Dialog>
  </div>
</template>
