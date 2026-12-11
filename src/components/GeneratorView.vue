<script setup lang="ts">
import { computed, ref } from 'vue';
import { BookmarkPlus, RotateCcw, Search, Sparkles } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import ResolveReviewTable from '@/components/ResolveReviewTable.vue';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { previewTracklist } from '@/utils/parserPreview.ts';

const gen = useGeneratorStore();
const playlistStore = usePlaylistStore();
const authStore = useAuthStore();

const draftSavedFeedback = ref(false);

const preview = computed(() => previewTracklist(gen.rawLines));

async function handleSaveDraft() {
  await gen.saveAsDraft();
  draftSavedFeedback.value = true;
  setTimeout(() => {
    draftSavedFeedback.value = false;
  }, 1800);
}

function handlePlaylistSelect(e: Event) {
  const id = (e.target as HTMLSelectElement).value;
  const found = playlistStore.playlists.find((p) => p.id === id);
  if (found) {
    gen.setAppendTarget(found.id, found.title, found.itemCount);
  }
}
</script>

<template>
  <div class="space-y-6">
    <section class="rounded-2xl border border-[var(--border)] bg-[var(--card)] p-5 shadow-xs space-y-5">
      <!-- Target Mode Switch -->
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="inline-flex rounded-xl bg-[var(--muted)] p-1">
          <button
            type="button"
            :class="[
              'rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors',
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
              'rounded-lg px-3 py-1.5 text-xs font-medium cursor-pointer transition-colors',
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

        <div class="flex items-center gap-2">
          <Button variant="outline" size="sm" :disabled="!gen.rawLines.trim()" @click="handleSaveDraft">
            <BookmarkPlus class="h-3.5 w-3.5" />
            {{ draftSavedFeedback ? 'Draft Saved!' : 'Save Draft' }}
          </Button>
          <Button variant="ghost" size="sm" @click="gen.resetAll">
            <RotateCcw class="h-3.5 w-3.5" />
            Clear
          </Button>
        </div>
      </div>

      <!-- Playlist Metadata Form -->
      <div v-if="gen.mode === 'new'" class="grid gap-4 sm:grid-cols-3">
        <div class="sm:col-span-2 space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Playlist Name</label>
          <input
            v-model="gen.playlistName"
            type="text"
            placeholder="Late Night Studio Mix"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
          />
        </div>
        <div class="space-y-1.5">
          <label class="text-xs font-medium text-[var(--muted-foreground)]">Visibility</label>
          <select
            v-model="gen.privacy"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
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
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-rose-500/50"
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
            class="flex-1 rounded-xl border border-[var(--input)] bg-[var(--background)] px-3.5 py-2 text-sm"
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
            Refresh
          </Button>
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
          </div>
        </div>
        <textarea
          v-model="gen.rawLines"
          rows="9"
          class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] p-3.5 font-mono text-xs leading-relaxed focus:outline-none focus:ring-2 focus:ring-rose-500/50"
          placeholder="Daft Punk - Instant Crush&#10;Radiohead - Weird Fishes/Arpeggi&#10;Fleetwood Mac - Dreams&#10;Blink-182 - All the Small Things"
        />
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
          :disabled="gen.resolving || preview.totalLines === 0"
          @click="gen.startResolve"
        >
          <Sparkles v-if="gen.autoPublish" class="h-4 w-4" />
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
        class="rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-600 dark:text-red-400"
      >
        {{ gen.actionError }}
      </div>
    </section>

    <ResolveReviewTable />
  </div>
</template>
