import { ref } from 'vue';
import type { DownloadBatchSnapshot } from '../services/platform.ts';
import {
  formatOwnerPlaylistTitle,
  parsePluginParams,
  parsePluginTheme,
  stripOwnerSuffix,
  stripTokenFromSearch,
} from './pluginParams.ts';

export { formatOwnerPlaylistTitle, parsePluginParams, stripOwnerSuffix, stripTokenFromSearch };

const initialSearch = typeof window !== 'undefined' ? window.location.search : '';
const parsed = parsePluginParams(initialSearch);

export const isPoordooytifyPlugin = parsed.isPlugin;
export const pluginUsername: string | null = parsed.username;
export const pluginAccent: string | null = parsed.accent;
export const pluginTheme = ref<'dark' | 'light' | null>(parsed.theme);
export const initialPluginToken: string | null = parsed.token;

if (typeof window !== 'undefined' && parsed.token) {
  try {
    const nextSearch = stripTokenFromSearch(window.location.search);
    const nextUrl = `${window.location.pathname}${nextSearch}${window.location.hash}`;
    window.history.replaceState(null, '', nextUrl);
  } catch {
    // Ignore history API restrictions
  }
}

declare global {
  interface Window {
    __poordooytifySetTheme?: (mode: string) => void;
    PoordooytifyHost?: {
      onPlaylistSynced?: (payloadJson: string) => void;
    };
  }
}

if (typeof window !== 'undefined' && isPoordooytifyPlugin) {
  window.__poordooytifySetTheme = (mode: string) => {
    const next = parsePluginTheme(mode);
    if (next) {
      pluginTheme.value = next;
    }
  };
  window.addEventListener('message', (ev: MessageEvent) => {
    const data = ev.data as { type?: unknown; theme?: unknown } | null;
    if (data && data.type === 'poordooytify:theme' && typeof data.theme === 'string') {
      const next = parsePluginTheme(data.theme);
      if (next) {
        pluginTheme.value = next;
      }
    }
  });
}

export function notifyHostPlaylistSynced(batch: DownloadBatchSnapshot): void {
  if (!isPoordooytifyPlugin || typeof window === 'undefined') return;
  try {
    const m3u8Filename = batch.m3u8Path
      ? batch.m3u8Path.split(/[\\/]/).pop() ?? null
      : null;
    window.PoordooytifyHost?.onPlaylistSynced?.(
      JSON.stringify({
        playlistName: batch.playlistName,
        m3u8Filename,
        completedCount: batch.completedCount,
        skippedCount: batch.skippedCount,
        failedCount: batch.failedCount,
      })
    );
  } catch {
    // Ignore host bridge errors
  }
}
