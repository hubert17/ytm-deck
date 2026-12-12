<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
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

const activeTab = ref<ActiveTab>('generator');
const settingsOpen = ref(false);
const webServerOpen = ref(false);
const themePref = ref<ThemePreference>(
  parseThemePreference(
    typeof localStorage !== 'undefined' ? localStorage.getItem(THEME_STORAGE_KEY) : null
  )
);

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
  document
    .querySelector('meta[name="theme-color"]')
    ?.setAttribute('content', resolveThemeColorMeta(isDark));
}

function cycleTheme() {
  const order: ThemePreference[] = ['system', 'dark', 'light'];
  const next = order[(order.indexOf(themePref.value) + 1) % order.length];
  themePref.value = next;
  localStorage.setItem(THEME_STORAGE_KEY, next);
  applyTheme(next);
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
  if (themePref.value === 'system') {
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
  applyTheme(themePref.value);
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
      :theme-pref="themePref"
      @open-settings="settingsOpen = true"
      @open-web-server="webServerOpen = true"
      @cycle-theme="cycleTheme"
    />

    <main class="mx-auto w-full max-w-6xl flex-1 px-3 py-4 pb-24 sm:px-4 sm:py-6 md:pb-6">
      <GeneratorView
        v-if="activeTab === 'generator'"
        @navigate-downloads="activeTab = 'downloads'"
      />
      <PlaylistsView
        v-else-if="activeTab === 'playlists'"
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

    <SettingsModal v-model:open="settingsOpen" />
    <WebServerModal v-model:open="webServerOpen" />
  </div>
</template>
