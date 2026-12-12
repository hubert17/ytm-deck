<script setup lang="ts">
import { computed } from 'vue';
import {
  Bookmark,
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
import { isPoordooytifyPlugin, pluginUsername } from '@/utils/clientContext.ts';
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
  return 'bg-[var(--primary)]';
});
</script>

<template>
  <!-- Poordooytify Plugin Compact Header -->
  <header
    v-if="isPoordooytifyPlugin"
    class="sticky top-0 z-30 border-b border-[var(--border)] bg-[var(--card)]/95 backdrop-blur-md pt-[env(safe-area-inset-top)]"
  >
    <div class="mx-auto flex max-w-6xl items-center justify-between gap-2 px-3 py-2 sm:px-4">
      <nav
        aria-label="Plugin navigation"
        class="grid flex-1 sm:flex-none sm:inline-flex grid-cols-3 items-center gap-1 rounded-xl bg-[var(--muted)] p-1"
      >
        <button
          type="button"
          :class="[
            'flex items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
            activeTab === 'generator'
              ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
          @click="emit('update:activeTab', 'generator')"
        >
          <PlusSquare class="h-3.5 w-3.5" />
          <span>Create</span>
        </button>
        <button
          type="button"
          :class="[
            'flex items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
            activeTab === 'downloads'
              ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
          @click="emit('update:activeTab', 'downloads')"
        >
          <Download class="h-3.5 w-3.5" />
          <span>Queue</span>
          <span
            v-if="downloadStore.activeBatchCount > 0"
            class="inline-flex items-center gap-1 rounded-full bg-[var(--primary)] px-1.5 py-0.2 text-[10px] font-semibold text-[var(--primary-foreground)]"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-current animate-pulse" />
            {{ downloadStore.activeBatchCount }}
          </span>
        </button>
        <button
          type="button"
          :class="[
            'flex items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors cursor-pointer',
            activeTab === 'history'
              ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
          @click="emit('update:activeTab', 'history')"
        >
          <Bookmark class="h-3.5 w-3.5" />
          <span>Drafts</span>
        </button>
      </nav>

      <span
        v-if="pluginUsername"
        class="hidden sm:inline-flex items-center rounded-full border border-[var(--border)] bg-[var(--muted)] px-2.5 py-1 text-[11px] font-medium text-[var(--muted-foreground)]"
      >
        @{{ pluginUsername }}
      </span>
    </div>
  </header>

  <template v-else>
  <header class="sticky top-0 z-30 border-b border-[var(--border)] bg-[var(--card)]/90 backdrop-blur-md pt-[env(safe-area-inset-top)]">
    <div class="mx-auto flex max-w-6xl items-center justify-between gap-2 px-3 py-2.5 sm:px-4 md:flex-wrap md:gap-3 md:py-3">
      <!-- Brand + Primary Tabs -->
      <div class="flex items-center gap-3 md:gap-5 min-w-0">
        <div class="flex items-center gap-2 sm:gap-2.5 shrink-0">
          <div class="flex h-8 w-8 md:h-9 md:w-9 items-center justify-center rounded-xl bg-[var(--primary)] text-[var(--primary-foreground)] shadow-sm">
            <Disc3 class="h-4 w-4 md:h-5 md:w-5" />
          </div>
          <div>
            <div class="text-sm font-bold tracking-tight">YTM-Deck</div>
            <div class="hidden sm:block text-[11px] text-[var(--muted-foreground)]">Studio Master Manager</div>
          </div>
        </div>

        <nav aria-label="Primary navigation" class="hidden md:flex items-center gap-1 rounded-xl bg-[var(--muted)] p-1">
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
            Poordooytify
            <span
              v-if="downloadStore.activeBatchCount > 0"
              class="inline-flex items-center gap-1 rounded-full bg-[var(--primary)] px-1.5 py-0.2 text-[10px] font-semibold text-[var(--primary-foreground)]"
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
      <div class="flex items-center gap-1.5 sm:gap-2 shrink-0">
        <div
          v-if="isDesktopHostRef"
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
          v-if="isDesktopHostRef"
          type="button"
          aria-label="Google connection settings"
          class="rounded-full focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)] cursor-pointer"
          @click="emit('openSettings')"
        >
          <Badge v-if="authStore.status.needsReconnect" tone="warning">
            <AlertTriangle class="h-3 w-3 shrink-0" />
            <span class="max-w-[115px] sm:max-w-[180px] truncate">Reconnect Google</span>
          </Badge>
          <Badge v-else-if="authStore.status.connected" tone="success">
            <CheckCircle2 class="h-3 w-3 shrink-0" />
            <span class="max-w-[115px] sm:max-w-[180px] truncate">{{ authStore.status.channel?.title || 'Google Connected' }}</span>
          </Badge>
          <Badge v-else tone="neutral">
            <span class="max-w-[115px] sm:max-w-[180px] truncate">Connect Google</span>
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

        <Button
          v-if="isDesktopHostRef"
          variant="ghost"
          size="icon"
          title="Settings"
          aria-label="Open settings"
          @click="emit('openSettings')"
        >
          <Settings class="h-4 w-4" />
        </Button>
      </div>
    </div>
  </header>

  <!-- Mobile Bottom Navigation -->
  <nav
    aria-label="Mobile navigation"
    class="md:hidden fixed inset-x-0 bottom-0 z-40 border-t border-[var(--border)] bg-[var(--card)]/95 backdrop-blur-md pb-[env(safe-area-inset-bottom)]"
  >
    <div class="grid grid-cols-4 px-1 py-1">
      <button
        type="button"
        :class="[
          'min-h-[52px] flex flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[11px] font-medium transition-colors cursor-pointer',
          activeTab === 'generator'
            ? 'text-[var(--primary)] bg-[var(--primary)]/10'
            : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
        ]"
        @click="emit('update:activeTab', 'generator')"
      >
        <PlusSquare class="h-4 w-4" />
        <span>Generator</span>
      </button>
      <button
        type="button"
        :class="[
          'min-h-[52px] flex flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[11px] font-medium transition-colors cursor-pointer',
          activeTab === 'playlists'
            ? 'text-[var(--primary)] bg-[var(--primary)]/10'
            : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
        ]"
        @click="emit('update:activeTab', 'playlists')"
      >
        <ListMusic class="h-4 w-4" />
        <span>Playlists</span>
      </button>
      <button
        type="button"
        :class="[
          'relative min-h-[52px] flex flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[11px] font-medium transition-colors cursor-pointer',
          activeTab === 'downloads'
            ? 'text-[var(--primary)] bg-[var(--primary)]/10'
            : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
        ]"
        @click="emit('update:activeTab', 'downloads')"
      >
        <div class="relative">
          <Download class="h-4 w-4" />
          <span
            v-if="downloadStore.activeBatchCount > 0"
            class="absolute -right-2.5 -top-1.5 inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-[var(--primary)] px-1 text-[9px] font-semibold text-[var(--primary-foreground)]"
          >
            {{ downloadStore.activeBatchCount }}
          </span>
        </div>
        <span class="max-w-full truncate">Poordooytify</span>
      </button>
      <button
        type="button"
        :class="[
          'min-h-[52px] flex flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[11px] font-medium transition-colors cursor-pointer',
          activeTab === 'history'
            ? 'text-[var(--primary)] bg-[var(--primary)]/10'
            : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
        ]"
        @click="emit('update:activeTab', 'history')"
      >
        <History class="h-4 w-4" />
        <span>History</span>
      </button>
    </div>
  </nav>
  </template>
</template>
