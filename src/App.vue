<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
import { CheckCircle2 } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import HeaderBar, { type ActiveTab } from '@/components/HeaderBar.vue';
import GeneratorView from '@/components/GeneratorView.vue';
import PlaylistsView from '@/components/PlaylistsView.vue';
import DownloadsView from '@/components/DownloadsView.vue';
import HistoryView from '@/components/HistoryView.vue';
import SettingsModal from '@/components/SettingsModal.vue';
import WebAuthGate from '@/components/WebAuthGate.vue';
import WebServerModal from '@/components/WebServerModal.vue';
import { initPlatformRuntime, isDesktopHostRef, platformModeRef } from '@/services/platform.ts';
import { webAuthenticated, webAuthRequired } from '@/services/webBackend.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { useDownloadStore } from '@/stores/downloadStore.ts';
import { usePlaylistStore } from '@/stores/playlistStore.ts';
import { useWebServerStore } from '@/stores/webServerStore.ts';
import {
  THEME_STORAGE_KEY,
  parseThemePreference,
  resolveColorSchemeMeta,
  resolveIsDark,
  resolveThemeColorMeta,
  type ThemePreference,
} from '@/utils/theme.ts';
import {
  isPoordooytifyPlugin,
  pluginAccent,
  pluginTheme,
  pluginUsername,
  stripOwnerSuffix,
} from '@/utils/clientContext.ts';

const activeTab = ref<ActiveTab>('generator');
const settingsOpen = ref(false);
const webServerOpen = ref(false);
const themePref = ref<ThemePreference>(
  parseThemePreference(
    typeof localStorage !== 'undefined' ? localStorage.getItem(THEME_STORAGE_KEY) : null
  )
);

const effectiveThemePref = computed<ThemePreference>(() => {
  if (isPoordooytifyPlugin && pluginTheme.value) {
    return pluginTheme.value;
  }
  return themePref.value;
});

const authStore = useAuthStore();
const downloadStore = useDownloadStore();
const playlistStore = usePlaylistStore();
const webStore = useWebServerStore();

const showAuthGate = computed(
  () =>
    platformModeRef.value === 'web' &&
    webAuthRequired.value &&
    !webAuthenticated.value
);

function applyTheme(pref: ThemePreference) {
  const sysDark =
    typeof window !== 'undefined' &&
    window.matchMedia('(prefers-color-scheme: dark)').matches;
  const isDark = resolveIsDark(pref, sysDark);
  document.documentElement.classList.toggle('dark', isDark);
  document.documentElement.classList.toggle('light', pref === 'light');
  document
    .querySelector('meta[name="color-scheme"]')
    ?.setAttribute('content', resolveColorSchemeMeta(pref));
  const themeColor = isPoordooytifyPlugin
    ? isDark
      ? '#0c0f0d'
      : pluginAccent || '#16a34a'
    : resolveThemeColorMeta(isDark);
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute('content', themeColor);
}

function cycleTheme() {
  if (isPoordooytifyPlugin) return;
  const order: ThemePreference[] = ['system', 'dark', 'light'];
  const next = order[(order.indexOf(themePref.value) + 1) % order.length];
  themePref.value = next;
  localStorage.setItem(THEME_STORAGE_KEY, next);
  applyTheme(next);
}

watch(effectiveThemePref, (next) => {
  if (typeof document !== 'undefined') {
    applyTheme(next);
  }
});

watch(activeTab, (tab) => {
  if (isPoordooytifyPlugin && tab === 'playlists') {
    activeTab.value = 'generator';
    return;
  }
  if (tab === 'downloads') {
    downloadStore.dismissRecentCompleted();
  }
});

watch(
  () => downloadStore.recentCompletedBatch,
  (batch) => {
    if (batch && activeTab.value === 'downloads') {
      downloadStore.dismissRecentCompleted();
    }
  }
);

function handleViewReadyQueue() {
  downloadStore.dismissRecentCompleted();
  activeTab.value = 'downloads';
}

const dataInitialized = ref(false);

async function initAppData() {
  if (dataInitialized.value || showAuthGate.value) return;
  dataInitialized.value = true;
  await Promise.all([
    authStore.init(),
    downloadStore.init(),
    playlistStore.initLocalData(),
    webStore.init(),
  ]);
}

watch(
  isDesktopHostRef,
  (isDesktop) => {
    if (typeof document !== 'undefined') {
      document.documentElement.classList.toggle('desktop-app', isDesktop);
    }
  },
  { immediate: true }
);

watch(showAuthGate, (locked) => {
  if (!locked) {
    void initAppData();
  }
});

let mediaQuery: MediaQueryList | null = null;

function handleSystemThemeChange() {
  if (effectiveThemePref.value === 'system') {
    applyTheme('system');
  }
}

function handleDesktopContextMenu(e: MouseEvent) {
  if (!isDesktopHostRef.value) return;
  const target = e.target instanceof Element ? e.target : null;
  if (
    target?.closest(
      'input, textarea, [contenteditable="true"], .select-text, .select-all'
    )
  ) {
    return;
  }
  e.preventDefault();
}

function handleVisibilityChange() {
  if (
    typeof document !== 'undefined' &&
    document.visibilityState === 'visible' &&
    !isDesktopHostRef.value &&
    !showAuthGate.value
  ) {
    void authStore.loadSettings();
  }
}

onMounted(async () => {
  applyTheme(effectiveThemePref.value);
  if (typeof window !== 'undefined') {
    window.addEventListener('contextmenu', handleDesktopContextMenu);
    if (window.matchMedia) {
      mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
      mediaQuery.addEventListener('change', handleSystemThemeChange);
    }
  }
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', handleVisibilityChange);
  }
  await initPlatformRuntime();
  await initAppData();
});

onUnmounted(() => {
  if (typeof window !== 'undefined') {
    window.removeEventListener('contextmenu', handleDesktopContextMenu);
  }
  if (typeof document !== 'undefined') {
    document.removeEventListener('visibilitychange', handleVisibilityChange);
  }
  mediaQuery?.removeEventListener('change', handleSystemThemeChange);
  mediaQuery = null;
});
</script>

<template>
  <WebAuthGate v-if="showAuthGate" />

  <div v-else class="min-h-dvh bg-[var(--background)] text-[var(--foreground)] flex flex-col">
    <HeaderBar
      v-model:active-tab="activeTab"
      :theme-pref="effectiveThemePref"
      @open-settings="if (isDesktopHostRef) settingsOpen = true;"
      @open-web-server="if (isDesktopHostRef) webServerOpen = true;"
      @cycle-theme="cycleTheme"
    />

    <main
      :class="[
        'mx-auto w-full max-w-6xl flex-1 py-3.5 pl-[max(0.75rem,env(safe-area-inset-left))] pr-[max(0.75rem,env(safe-area-inset-right))] sm:px-4 sm:py-6',
        isPoordooytifyPlugin ? 'pb-6' : 'pb-24 md:pb-6',
      ]"
    >
      <div
        v-if="isPoordooytifyPlugin && downloadStore.recentCompletedBatch && activeTab !== 'downloads'"
        class="mb-4 flex flex-col gap-2.5 rounded-2xl border border-emerald-500/35 bg-emerald-500/10 p-3.5 text-xs sm:flex-row sm:items-center sm:justify-between"
      >
        <div class="flex items-start gap-2.5 min-w-0">
          <CheckCircle2 class="mt-0.5 h-4 w-4 shrink-0 text-emerald-500" />
          <div class="space-y-0.5 min-w-0">
            <div class="font-semibold text-emerald-700 dark:text-emerald-300">
              {{
                downloadStore.recentCompletedBatch.status === 'completed'
                  ? 'Your music is ready in your playlist!'
                  : `Playlist ready (${downloadStore.recentCompletedBatch.completedCount + downloadStore.recentCompletedBatch.skippedCount} of ${downloadStore.recentCompletedBatch.totalTracks} tracks added)`
              }}
            </div>
            <p class="text-[var(--muted-foreground)] leading-relaxed">
              “{{ stripOwnerSuffix(downloadStore.recentCompletedBatch.playlistName, pluginUsername) }}” is now available in your Poordooytify Library playlists.
              <template v-if="downloadStore.recentCompletedBatch.navidromeScanStatus === 'triggered'">
                Library scan triggered automatically.
              </template>
            </p>
          </div>
        </div>
        <div class="flex items-center justify-end shrink-0">
          <Button
            variant="outline"
            size="sm"
            @click="handleViewReadyQueue"
          >
            View Queue
          </Button>
        </div>
      </div>

      <GeneratorView
        v-if="activeTab === 'generator'"
        @navigate-downloads="activeTab = 'downloads'"
        @navigate-drafts="activeTab = 'history'"
      />
      <PlaylistsView
        v-else-if="activeTab === 'playlists' && !isPoordooytifyPlugin"
        @navigate-generator="activeTab = 'generator'"
        @navigate-downloads="activeTab = 'downloads'"
      />
      <DownloadsView
        v-else-if="activeTab === 'downloads'"
        @navigate-generator="activeTab = 'generator'"
      />
      <HistoryView
        v-else
        @navigate-generator="activeTab = 'generator'"
      />
    </main>

    <SettingsModal v-if="isDesktopHostRef" v-model:open="settingsOpen" />
    <WebServerModal v-if="isDesktopHostRef" v-model:open="webServerOpen" />
  </div>
</template>
