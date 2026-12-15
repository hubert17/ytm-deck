import { acceptHMRUpdate, defineStore } from 'pinia';
import { ref } from 'vue';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  getTransport,
  isTauriRuntime,
  type AppSettings,
  type GoogleAuthStatus,
  type PublicSettingsView,
  type UpdateSettingsInput,
} from '@/services/platform.ts';

export const useAuthStore = defineStore('auth', () => {
  const status = ref<GoogleAuthStatus>({
    hasClientCredentials: false,
    connected: false,
    needsReconnect: false,
    channel: null,
    tokenExpiresAt: null,
    lastError: null,
  });

  const settingsView = ref<PublicSettingsView | null>(null);
  const loading = ref(false);
  const error = ref<string | null>(null);
  let listenerBound = false;
  let unlistenAuth: UnlistenFn | null = null;
  let pollGen = 0;

  function cancelConnectPoll() {
    pollGen += 1;
    if (loading.value) {
      loading.value = false;
    }
  }

  async function refreshStatus() {
    try {
      status.value = await getTransport().getGoogleAuthStatus();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function loadSettings() {
    try {
      settingsView.value = await getTransport().getSettings();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function saveSettings(input: UpdateSettingsInput) {
    loading.value = true;
    error.value = null;
    try {
      settingsView.value = await getTransport().saveSettings(input);
      await refreshStatus();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
      throw e;
    } finally {
      loading.value = false;
    }
  }

  async function patchSettings(partial: Partial<AppSettings>) {
    if (!settingsView.value) {
      await loadSettings();
    }
    const current = settingsView.value?.settings;
    if (!current) return;
    await saveSettings({
      settings: {
        ...current,
        ...partial,
      },
    });
  }

  async function connectGoogle() {
    const myGen = ++pollGen;
    loading.value = true;
    error.value = null;
    const onFocus = () => {
      if (myGen === pollGen) {
        void refreshStatus();
      }
    };
    if (!isTauriRuntime() && typeof window !== 'undefined') {
      window.addEventListener('focus', onFocus);
    }
    try {
      await getTransport().startGoogleOAuth();
      // Poll briefly in web mode if browser tab finishes callback
      if (!isTauriRuntime()) {
        for (let i = 0; i < 30; i += 1) {
          if (myGen !== pollGen) break;
          await new Promise((r) => setTimeout(r, 2000));
          if (myGen !== pollGen) break;
          await refreshStatus();
          if (status.value.connected) break;
        }
      }
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      if (!isTauriRuntime() && typeof window !== 'undefined') {
        window.removeEventListener('focus', onFocus);
      }
      if (myGen === pollGen) {
        loading.value = false;
      }
    }
  }

  async function disconnectGoogle() {
    loading.value = true;
    error.value = null;
    try {
      status.value = await getTransport().disconnectGoogle();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function clearMatchCache() {
    loading.value = true;
    error.value = null;
    try {
      await getTransport().clearMatchCache();
      await loadSettings();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function uploadCookiesText(content: string): Promise<PublicSettingsView> {
    loading.value = true;
    error.value = null;
    try {
      const view = await getTransport().uploadCookiesText(content);
      settingsView.value = view;
      return view;
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      error.value = msg;
      throw e;
    } finally {
      loading.value = false;
    }
  }

  async function addCookiesFromFile(path: string): Promise<PublicSettingsView> {
    const fn = getTransport().addCookiesFromFile;
    if (!fn) {
      throw new Error('Adding cookie files by path is only available on the desktop host.');
    }
    loading.value = true;
    error.value = null;
    try {
      const view = await fn(path);
      settingsView.value = view;
      return view;
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      error.value = msg;
      throw e;
    } finally {
      loading.value = false;
    }
  }

  async function clearCookies(): Promise<PublicSettingsView> {
    loading.value = true;
    error.value = null;
    try {
      const view = await getTransport().clearCookies();
      settingsView.value = view;
      return view;
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      error.value = msg;
      throw e;
    } finally {
      loading.value = false;
    }
  }

  async function init() {
    await Promise.all([refreshStatus(), loadSettings()]);
    if (isTauriRuntime() && !listenerBound) {
      listenerBound = true;
      unlistenAuth = await listen<GoogleAuthStatus>('google-auth-updated', (ev) => {
        status.value = ev.payload;
      });
    }
  }

  if (import.meta.hot) {
    import.meta.hot.dispose(() => {
      cancelConnectPoll();
      unlistenAuth?.();
      unlistenAuth = null;
      listenerBound = false;
    });
  }

  return {
    status,
    settingsView,
    loading,
    error,
    init,
    refreshStatus,
    loadSettings,
    saveSettings,
    patchSettings,
    connectGoogle,
    cancelConnectPoll,
    disconnectGoogle,
    clearMatchCache,
    uploadCookiesText,
    addCookiesFromFile,
    clearCookies,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useAuthStore, import.meta.hot));
}
