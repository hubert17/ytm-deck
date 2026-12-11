<script setup lang="ts">
import { computed } from 'vue';
import {
  Disc3,
  Download,
  Globe,
  History,
  ListMusic,
  Moon,
  PlusSquare,
  Settings,
  Sun,
  Monitor,
  AlertTriangle,
  CheckCircle2,
} from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import { useAuthStore } from '@/stores/authStore.ts';
import { useDownloadStore } from '@/stores/downloadStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useWebServerStore } from '@/stores/webServerStore.ts';
import { isDesktopHostRef } from '@/services/platform.ts';
import type { ThemePreference } from '@/utils/theme.ts';

export type ActiveTab = 'generator' | 'playlists' | 'downloads' | 'history';

defineProps<{
  activeTab: ActiveTab;
  themePref: ThemePreference;
}>();

const emit = defineEmits<{
  (e: 'update:activeTab', tab: ActiveTab): void;
  (e: 'openSettings'): void;
  (e: 'openWebServer'): void;
  (e: 'cycleTheme'): void;
}>();

const authStore = useAuthStore();
const downloadStore = useDownloadStore();
const playlistStore = usePlaylistStore();
const webStore = useWebServerStore();

const quotaHoursLeft = computed(() => {
  const secs = playlistStore.quota.resetsInSeconds;
  const hrs = Math.floor(secs / 3600);
  const mins = Math.floor((secs % 3600) / 60);
  return `${hrs}h ${mins}m`;
});

const webBadgeLabel = computed(() => {
  const st = webStore.status;
  if (!st?.running) return 'Web Host Off';
  if (st.tunnel.status === 'connected') return 'Tunnel Live';
  return `Web :${st.port}`;
});

const webBadgeDotClass = computed(() => {
  const st = webStore.status;
  if (!st?.running) return 'bg-[var(--muted-foreground)]/60';
  if (st.tunnel.status === 'connected') return 'bg-emerald-500';
  return 'bg-rose-500';
});
</script>

<template>
  <header class="sticky top-0 z-30 border-b border-[var(--border)] bg-[var(--card)]/90 backdrop-blur-md">
    <div class="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 px-4 py-3">
      <!-- Brand + Primary Tabs -->
      <div class="flex items-center gap-5">
        <div class="flex items-center gap-2.5">
          <div class="flex h-9 w-9 items-center justify-center rounded-xl bg-rose-600 text-white shadow-sm">
            <Disc3 class="h-5 w-5" />
          </div>
          <div>
            <div class="text-sm font-bold tracking-tight">YTM-Deck</div>
            <div class="text-[11px] text-[var(--muted-foreground)]">Studio Master Manager</div>
          </div>
        </div>

        <nav class="flex items-center gap-1 rounded-xl bg-[var(--muted)] p-1">
          <button
            type="button"
            :class="[
              'flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
              activeTab === 'generator'
                ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
                : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
            ]"
            @click="emit('update:activeTab', 'generator')"
          >
            <PlusSquare class="h-3.5 w-3.5" />
            Generator
          </button>
          <button
            type="button"
            :class="[
              'flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
              activeTab === 'playlists'
                ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
                : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
            ]"
            @click="emit('update:activeTab', 'playlists')"
          >
            <ListMusic class="h-3.5 w-3.5" />
            My Playlists
          </button>
          <button
            type="button"
            :class="[
              'flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
              activeTab === 'downloads'
                ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
                : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
            ]"
            @click="emit('update:activeTab', 'downloads')"
          >
            <Download class="h-3.5 w-3.5" />
            Downloads
            <span
              v-if="downloadStore.activeBatchCount > 0"
              class="inline-flex items-center gap-1 rounded-full bg-rose-600 px-1.5 py-0.2 text-[10px] font-semibold text-white"
            >
              <span class="h-1.5 w-1.5 rounded-full bg-white animate-pulse" />
              {{ downloadStore.activeBatchCount }}
            </span>
          </button>
          <button
            type="button"
            :class="[
              'flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
              activeTab === 'history'
                ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
                : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
            ]"
            @click="emit('update:activeTab', 'history')"
          >
            <History class="h-3.5 w-3.5" />
            History & Drafts
          </button>
        </nav>
      </div>

      <!-- Status Pills & Controls -->
      <div class="flex flex-wrap items-center gap-2">
        <div
          class="hidden sm:flex items-center gap-1.5 rounded-full border border-[var(--border)] bg-[var(--muted)] px-3 py-1 text-xs"
          :title="`YouTube Data API v3 daily quota (${playlistStore.quota.pacificDate}) — resets in ${quotaHoursLeft}`"
        >
          <span class="text-[var(--muted-foreground)]">Quota:</span>
          <span class="font-semibold">
            {{ playlistStore.quota.usedUnits.toLocaleString() }} /
            {{ playlistStore.quota.dailyLimit.toLocaleString() }}
          </span>
        </div>

        <button
          type="button"
          aria-label="Google connection settings"
          class="rounded-full focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/50 cursor-pointer"
          @click="emit('openSettings')"
        >
          <Badge v-if="authStore.status.needsReconnect" tone="warning">
            <AlertTriangle class="h-3 w-3" />
            Reconnect Google
          </Badge>
          <Badge v-else-if="authStore.status.connected" tone="success">
            <CheckCircle2 class="h-3 w-3" />
            {{ authStore.status.channel?.title || 'Google Connected' }}
          </Badge>
          <Badge v-else tone="neutral">
            Connect Google
          </Badge>
        </button>

        <Button
          v-if="isDesktopHostRef"
          variant="outline"
          size="sm"
          @click="emit('openWebServer')"
        >
          <Globe class="h-3.5 w-3.5" />
          <span :class="['h-2 w-2 rounded-full', webBadgeDotClass]" />
          <span>{{ webBadgeLabel }}</span>
        </Button>

        <Button
          variant="ghost"
          size="icon"
          :title="`Theme: ${themePref}`"
          :aria-label="`Switch theme (current: ${themePref})`"
          @click="emit('cycleTheme')"
        >
          <Sun v-if="themePref === 'light'" class="h-4 w-4" />
          <Moon v-else-if="themePref === 'dark'" class="h-4 w-4" />
          <Monitor v-else class="h-4 w-4" />
        </Button>

        <Button variant="ghost" size="icon" title="Settings" aria-label="Open settings" @click="emit('openSettings')">
          <Settings class="h-4 w-4" />
        </Button>
      </div>
    </div>
  </header>
</template>
