<script setup lang="ts">
import { onMounted } from 'vue';
import { Download, ExternalLink, ListMusic, Loader2, Plus, RefreshCw, X } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { useDownloadStore } from '@/stores/downloadStore.ts';
import { openExternalUrl, type YouTubePlaylistSummary } from '@/services/platform.ts';

const emit = defineEmits<{
  (e: 'navigateGenerator'): void;
  (e: 'navigateDownloads'): void;
}>();

const playlistStore = usePlaylistStore();
const generatorStore = useGeneratorStore();
const authStore = useAuthStore();
const downloadStore = useDownloadStore();

onMounted(() => {
  if (authStore.status.connected && playlistStore.playlists.length === 0) {
    playlistStore.refreshPlaylists();
  }
});

function appendToPlaylist(pl: YouTubePlaylistSummary) {
  generatorStore.setAppendTarget(pl.id, pl.title, pl.itemCount);
  emit('navigateGenerator');
}

async function downloadPlaylistOpus(pl: YouTubePlaylistSummary) {
  try {
    await downloadStore.downloadExistingPlaylist(pl.id, pl.title);
    emit('navigateDownloads');
  } catch (e) {
    playlistStore.playlistsError = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <section class="sm:rounded-2xl sm:border sm:border-[var(--border)] sm:bg-[var(--card)] sm:p-5 sm:shadow-xs space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-base font-semibold">My YouTube Music Playlists</h2>
        <p class="text-xs text-[var(--muted-foreground)]">
          Browse your channel playlists or jump straight into Append mode with auto-dedupe.
        </p>
      </div>

      <Button
        variant="outline"
        size="sm"
        :disabled="!authStore.status.connected || playlistStore.loadingPlaylists"
        @click="playlistStore.refreshPlaylists"
      >
        <RefreshCw :class="['h-3.5 w-3.5', playlistStore.loadingPlaylists && 'animate-spin']" />
        Refresh
      </Button>
    </div>

    <div
      v-if="!authStore.status.connected"
      class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-6 text-center text-sm text-[var(--muted-foreground)]"
    >
      Connect your Google account in Settings to view and append to your YouTube playlists.
    </div>

    <div
      v-else-if="playlistStore.playlistsError"
      class="flex items-start justify-between gap-3 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-600 dark:text-red-400"
    >
      <span>{{ playlistStore.playlistsError }}</span>
      <button
        type="button"
        aria-label="Dismiss error"
        class="shrink-0 rounded p-0.5 hover:bg-red-500/20 cursor-pointer"
        @click="playlistStore.playlistsError = null"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>

    <div
      v-else-if="playlistStore.playlists.length === 0 && !playlistStore.loadingPlaylists"
      class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/50 p-6 text-center text-sm text-[var(--muted-foreground)]"
    >
      No playlists found on your channel yet.
    </div>

    <div v-else class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <div
        v-for="pl in playlistStore.playlists"
        :key="pl.id"
        class="flex flex-col justify-between gap-3 rounded-xl border border-[var(--border)] bg-[var(--card)] sm:bg-[var(--background)] p-3.5"
      >
        <div class="flex items-start gap-3">
          <img
            v-if="pl.thumbnailUrl"
            :src="pl.thumbnailUrl"
            alt="Playlist cover"
            loading="lazy"
            decoding="async"
            class="h-14 w-14 shrink-0 rounded-lg object-cover border border-[var(--border)]"
          />
          <div
            v-else
            class="flex h-14 w-14 shrink-0 items-center justify-center rounded-lg bg-[var(--muted)] text-[var(--muted-foreground)]"
          >
            <ListMusic class="h-6 w-6" />
          </div>
          <div class="min-w-0 space-y-1">
            <div class="font-semibold text-sm truncate">{{ pl.title }}</div>
            <div class="flex flex-wrap items-center gap-1.5">
              <Badge tone="neutral">{{ pl.itemCount }} tracks</Badge>
              <Badge :tone="pl.privacyStatus === 'public' ? 'success' : 'neutral'">
                {{ pl.privacyStatus }}
              </Badge>
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 pt-1 sm:justify-end">
          <Button variant="ghost" size="sm" @click="openExternalUrl(pl.url)">
            <ExternalLink class="h-3.5 w-3.5" />
            Open
          </Button>
          <Button
            variant="outline"
            size="sm"
            :disabled="downloadStore.startingPlaylistId === pl.id"
            @click="downloadPlaylistOpus(pl)"
          >
            <Loader2 v-if="downloadStore.startingPlaylistId === pl.id" class="h-3.5 w-3.5 animate-spin" />
            <Download v-else class="h-3.5 w-3.5" />
            Publish to Poordooytify
          </Button>
          <Button variant="secondary" size="sm" @click="appendToPlaylist(pl)">
            <Plus class="h-3.5 w-3.5" />
            Append Songs
          </Button>
        </div>
      </div>
    </div>
  </section>
</template>
