import { acceptHMRUpdate, defineStore } from 'pinia';
import { ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isTauriRuntime } from '@/services/platform.ts';

export type TunnelMode = 'external' | 'managedToken' | 'quickTunnel';
export type TunnelProtocol = 'auto' | 'quic' | 'http2';
export type TunnelStatus =
  | 'disabled'
  | 'stopped'
  | 'downloading'
  | 'starting'
  | 'connected'
  | 'error';

export interface TunnelBinaryInfo {
  installed: boolean;
  path: string | null;
  version: string | null;
  source: string;
  latestVersion: string | null;
  updateAvailable: boolean;
}

export interface TunnelRuntimeSnapshot {
  mode: TunnelMode;
  protocol: TunnelProtocol;
  status: TunnelStatus;
  activeUrl: string | null;
  readyConnections: number;
  activeProtocol: string | null;
  ingressWarning: string | null;
  lastError: string | null;
  downloadProgressPct: number | null;
  binary: TunnelBinaryInfo;
}

export interface WebLogEntry {
  timestamp: string;
  level: string;
  message: string;
}

export interface WebServerStatus {
  running: boolean;
  port: number;
  bindMode: string;
  requirePasscode: boolean;
  passcode: string;
  localUrl: string | null;
  lanUrl: string | null;
  externalUrl: string | null;
  effectiveTunnelUrl: string | null;
  activeSessions: number;
  hasPluginAccessToken?: boolean;
  tunnel: TunnelRuntimeSnapshot;
  lastError: string | null;
  logs: WebLogEntry[];
}

export interface PersistedTunnelConfig {
  mode: TunnelMode;
  protocol: TunnelProtocol;
  autoStartTunnel: boolean;
  publicTunnelUrl: string;
}

export const useWebServerStore = defineStore('webServer', () => {
  const status = ref<WebServerStatus | null>(null);
  const tunnelConfig = ref<PersistedTunnelConfig>({
    mode: 'external',
    protocol: 'auto',
    autoStartTunnel: true,
    publicTunnelUrl: '',
  });
  const hasTunnelToken = ref(false);
  const loading = ref(false);
  const error = ref<string | null>(null);
  let listenerBound = false;
  let unlistenStatus: UnlistenFn | null = null;

  async function refresh() {
    if (!isTauriRuntime()) return;
    status.value = await invoke<WebServerStatus>('get_web_server_status');
    const tc = await invoke<{ config: PersistedTunnelConfig; hasToken: boolean }>(
      'get_tunnel_config_cmd'
    );
    tunnelConfig.value = tc.config;
    hasTunnelToken.value = tc.hasToken;
  }

  async function init() {
    if (!isTauriRuntime()) return;
    await refresh();
    if (!listenerBound) {
      listenerBound = true;
      unlistenStatus = await listen<WebServerStatus>('web-server-status-changed', (ev) => {
        status.value = ev.payload;
      });
    }
  }

  if (import.meta.hot) {
    import.meta.hot.dispose(() => {
      unlistenStatus?.();
      unlistenStatus = null;
      listenerBound = false;
    });
  }

  async function startServer(config: {
    port: number;
    bindMode: string;
    requirePasscode: boolean;
    passcode?: string | null;
    externalUrl?: string | null;
  }) {
    loading.value = true;
    error.value = null;
    try {
      status.value = await invoke<WebServerStatus>('start_web_server_cmd', { config });
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function stopServer() {
    loading.value = true;
    error.value = null;
    try {
      status.value = await invoke<WebServerStatus>('stop_web_server_cmd');
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function updateTunnelConfig(params: {
    mode: TunnelMode;
    protocol: TunnelProtocol;
    autoStartTunnel: boolean;
    publicTunnelUrl: string;
    tunnelToken?: string | null;
  }) {
    loading.value = true;
    error.value = null;
    try {
      status.value = await invoke<WebServerStatus>('update_tunnel_config_cmd', {
        mode: params.mode,
        protocol: params.protocol,
        autoStartTunnel: params.autoStartTunnel,
        publicTunnelUrl: params.publicTunnelUrl,
        tunnelToken: params.tunnelToken ?? null,
      });
      await refresh();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function startTunnel() {
    loading.value = true;
    error.value = null;
    try {
      status.value = await invoke<WebServerStatus>('start_tunnel_cmd');
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function stopTunnel() {
    loading.value = true;
    error.value = null;
    try {
      status.value = await invoke<WebServerStatus>('stop_tunnel_cmd');
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function installCloudflared() {
    loading.value = true;
    error.value = null;
    try {
      await invoke<TunnelBinaryInfo>('install_cloudflared_cmd');
      await refresh();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      loading.value = false;
    }
  }

  async function checkCloudflaredUpdate(force = true) {
    try {
      await invoke<TunnelBinaryInfo>('check_cloudflared_update_cmd', { force });
      await refresh();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    }
  }

  return {
    status,
    tunnelConfig,
    hasTunnelToken,
    loading,
    error,
    init,
    refresh,
    startServer,
    stopServer,
    updateTunnelConfig,
    startTunnel,
    stopTunnel,
    installCloudflared,
    checkCloudflaredUpdate,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useWebServerStore, import.meta.hot));
}
