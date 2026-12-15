import { ref } from 'vue';
import { pluginUsername } from '../utils/clientContext.ts';
import type {
  AppendDownloadTracksRequest,
  DownloadBatchSnapshot,
  DownloadToolsStatus,
  DraftPlaylist,
  ExistingLibraryPlaylistCheck,
  GoogleAuthStatus,
  JobEvent,
  PublicSettingsView,
  PublishRequest,
  PublishResult,
  QuotaSnapshot,
  ResolvedTrackRow,
  ResolveRequest,
  ResolveResult,
  RunHistoryEntry,
  SaveDraftInput,
  StartDownloadRequest,
  TrackCandidate,
  UpdateSettingsInput,
  YouTubePlaylistItemSummary,
  YouTubePlaylistSummary,
  YtmDeckTransport,
} from './platform.ts';

export const webAuthRequired = ref(false);
export const webAuthenticated = ref(true);
export const webAuthError = ref<string | null>(null);

export function formatPasscodeInput(
  rawValue: string,
  prevValue: string,
  isDeletingBackward: boolean
): string {
  const cleanRaw = rawValue.replace(/[^a-zA-Z0-9]/g, '').toUpperCase().slice(0, 8);
  const cleanPrev = prevValue.replace(/[^a-zA-Z0-9]/g, '').toUpperCase().slice(0, 8);

  if (isDeletingBackward) {
    if (
      prevValue.endsWith('-') &&
      !rawValue.includes('-') &&
      cleanRaw === cleanPrev &&
      cleanRaw.length === 4
    ) {
      return cleanRaw.slice(0, 3);
    }
    if (cleanRaw.length <= 4) {
      return cleanRaw;
    }
    return `${cleanRaw.slice(0, 4)}-${cleanRaw.slice(4)}`;
  }

  if (cleanRaw.length < 4) {
    return cleanRaw;
  }
  return `${cleanRaw.slice(0, 4)}-${cleanRaw.slice(4)}`;
}

export interface HealthProbeResult {
  isYtmDeckWeb: boolean;
  version: string;
  authRequired: boolean;
  authenticated: boolean;
}

export async function probeHealth(): Promise<HealthProbeResult> {
  try {
    const resp = await fetch('/api/health', { credentials: 'include' });
    if (!resp.ok) {
      return { isYtmDeckWeb: false, version: '', authRequired: false, authenticated: false };
    }
    const data = (await resp.json()) as Partial<HealthProbeResult>;
    const isWeb = Boolean(data.isYtmDeckWeb);
    webAuthRequired.value = Boolean(data.authRequired);
    webAuthenticated.value = data.authenticated ?? !data.authRequired;
    return {
      isYtmDeckWeb: isWeb,
      version: data.version ?? '',
      authRequired: Boolean(data.authRequired),
      authenticated: webAuthenticated.value,
    };
  } catch {
    return { isYtmDeckWeb: false, version: '', authRequired: false, authenticated: false };
  }
}

export async function loginWithPasscode(passcode: string): Promise<boolean> {
  webAuthError.value = null;
  const resp = await fetch('/api/auth/login', {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ passcode }),
  });

  if (resp.ok) {
    webAuthenticated.value = true;
    webAuthError.value = null;
    return true;
  }

  let message = 'Invalid passcode';
  try {
    const body = (await resp.json()) as { error?: string };
    if (body.error) message = body.error;
  } catch {
    // ignore JSON error
  }
  webAuthError.value = message;
  return false;
}

export async function loginWithPluginToken(token: string): Promise<boolean> {
  webAuthError.value = null;
  try {
    const resp = await fetch('/api/auth/plugin-login', {
      method: 'POST',
      credentials: 'include',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ token }),
    });
    if (resp.ok) {
      webAuthenticated.value = true;
      webAuthError.value = null;
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

function ownerQs(): string {
  return pluginUsername ? `?owner=${encodeURIComponent(pluginUsername)}` : '';
}

async function apiJson<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    ...init,
    credentials: 'include',
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
  });

  if (resp.status === 401) {
    webAuthenticated.value = false;
    webAuthRequired.value = true;
    throw new Error('Authentication required');
  }

  if (!resp.ok) {
    let errText = `HTTP ${resp.status}`;
    try {
      const body = (await resp.json()) as { error?: string };
      if (body.error) errText = body.error;
    } catch {
      // ignore
    }
    throw new Error(errText);
  }

  return (await resp.json()) as T;
}

function subscribeJobSse<T>(jobId: string, onEvent: (ev: JobEvent) => void): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const source = new EventSource(`/api/jobs/${encodeURIComponent(jobId)}/events`, {
      withCredentials: true,
    });
    let finished = false;

    source.onmessage = (msg) => {
      try {
        const ev = JSON.parse(msg.data) as JobEvent;
        onEvent(ev);
        if (ev.eventType === 'complete') {
          finished = true;
          source.close();
          resolve(ev.result as T);
        } else if (ev.eventType === 'error') {
          finished = true;
          source.close();
          reject(new Error(ev.message));
        }
      } catch (err) {
        if (!finished) {
          finished = true;
          source.close();
          reject(err instanceof Error ? err : new Error(String(err)));
        }
      }
    };

    source.onerror = () => {
      if (!finished) {
        finished = true;
        source.close();
        reject(new Error('Lost SSE connection to YTM-Deck host'));
      }
    };
  });
}

export const webTransport: YtmDeckTransport = {
  getGoogleAuthStatus: () => apiJson<GoogleAuthStatus>('/api/auth/google/status'),
  startGoogleOAuth: async () => {
    const res = await apiJson<{ authUrl: string }>('/api/auth/google/start', {
      method: 'POST',
      body: JSON.stringify({}),
    });
    window.open(res.authUrl, '_blank', 'noopener');
    return res.authUrl;
  },
  disconnectGoogle: () =>
    apiJson<GoogleAuthStatus>('/api/auth/google/disconnect', { method: 'POST' }),
  runResolveJob: async (req: ResolveRequest, onEvent) => {
    const { jobId } = await apiJson<{ jobId: string }>('/api/resolve', {
      method: 'POST',
      body: JSON.stringify(req),
    });
    return subscribeJobSse<ResolveResult>(jobId, onEvent);
  },
  resolveSingleLine: (lineNumber, rawLine, verifyAutoGenerated) =>
    apiJson<ResolvedTrackRow>('/api/resolve/line', {
      method: 'POST',
      body: JSON.stringify({ lineNumber, rawLine, verifyAutoGenerated }),
    }),
  findVideoAlternatives: (rawLine) =>
    apiJson<TrackCandidate[]>('/api/resolve/video-alternatives', {
      method: 'POST',
      body: JSON.stringify({ rawLine }),
    }),
  runPublishJob: async (req: PublishRequest, onEvent) => {
    const { jobId } = await apiJson<{ jobId: string }>('/api/publish', {
      method: 'POST',
      body: JSON.stringify(req),
    });
    return subscribeJobSse<PublishResult>(jobId, onEvent);
  },
  runResumeJob: async (runId, onEvent) => {
    const { jobId } = await apiJson<{ jobId: string }>(
      `/api/publish/resume/${encodeURIComponent(runId)}`,
      { method: 'POST' }
    );
    return subscribeJobSse<PublishResult>(jobId, onEvent);
  },
  listPlaylists: () => apiJson<YouTubePlaylistSummary[]>('/api/playlists'),
  listPlaylistItems: (playlistId) =>
    apiJson<YouTubePlaylistItemSummary[]>(
      `/api/playlists/${encodeURIComponent(playlistId)}/items`
    ),
  listDrafts: () => apiJson<DraftPlaylist[]>(`/api/drafts${ownerQs()}`),
  saveDraft: (input: SaveDraftInput) =>
    apiJson<DraftPlaylist>('/api/drafts', {
      method: 'POST',
      body: JSON.stringify({
        ...input,
        ownerUsername: input.ownerUsername ?? pluginUsername ?? null,
      }),
    }),
  deleteDraft: async (id) => {
    await apiJson(`/api/drafts/${encodeURIComponent(id)}`, { method: 'DELETE' });
  },
  listHistory: () => apiJson<RunHistoryEntry[]>('/api/history'),
  deleteHistory: async (id) => {
    await apiJson(`/api/history/${encodeURIComponent(id)}`, { method: 'DELETE' });
  },
  getQuota: () => apiJson<QuotaSnapshot>('/api/quota'),
  getSettings: () => apiJson<PublicSettingsView>('/api/settings'),
  saveSettings: (input: UpdateSettingsInput) =>
    apiJson<PublicSettingsView>('/api/settings', {
      method: 'PUT',
      body: JSON.stringify(input),
    }),
  uploadCookiesText: (content: string) =>
    apiJson<PublicSettingsView>('/api/cookies', {
      method: 'POST',
      body: JSON.stringify({ content }),
    }),
  clearCookies: () =>
    apiJson<PublicSettingsView>('/api/cookies', {
      method: 'DELETE',
    }),
  clearMatchCache: async () => {
    await apiJson('/api/cache/matches', { method: 'DELETE' });
  },
  getDownloadToolsStatus: () => apiJson<DownloadToolsStatus>('/api/downloads/tools'),
  installDownloadTools: () =>
    Promise.reject(new Error('Installing or updating binaries is only available in the desktop app.')),
  checkDownloadToolsUpdates: () => apiJson<DownloadToolsStatus>('/api/downloads/tools'),
  listDownloads: () => apiJson<DownloadBatchSnapshot[]>(`/api/downloads${ownerQs()}`),
  checkExistingLibraryPlaylist: (playlistName, ownerUsername) => {
    const params = new URLSearchParams({ playlistName });
    const owner = ownerUsername ?? pluginUsername;
    if (owner) {
      params.set('owner', owner);
    }
    return apiJson<ExistingLibraryPlaylistCheck>(
      `/api/downloads/check-playlist?${params.toString()}`
    );
  },
  startDownloadBatch: (req: StartDownloadRequest) =>
    apiJson<DownloadBatchSnapshot>('/api/downloads/start', {
      method: 'POST',
      body: JSON.stringify({
        ...req,
        ownerUsername: req.ownerUsername ?? pluginUsername ?? null,
      }),
    }),
  startPlaylistDownload: (playlistId, playlistTitle) =>
    apiJson<DownloadBatchSnapshot>(`/api/downloads/playlist/${encodeURIComponent(playlistId)}`, {
      method: 'POST',
      body: JSON.stringify({ playlistTitle }),
    }),
  appendDownloadTracks: (batchId, req: AppendDownloadTracksRequest) =>
    apiJson<DownloadBatchSnapshot>(`/api/downloads/${encodeURIComponent(batchId)}/append`, {
      method: 'POST',
      body: JSON.stringify(req),
    }),
  cancelDownloadBatch: (batchId) =>
    apiJson<DownloadBatchSnapshot>(`/api/downloads/${encodeURIComponent(batchId)}/cancel`, {
      method: 'POST',
    }),
  retryFailedDownloads: (batchId) =>
    apiJson<DownloadBatchSnapshot>(`/api/downloads/${encodeURIComponent(batchId)}/retry`, {
      method: 'POST',
    }),
  removeDownloadBatch: (batchId) =>
    apiJson<DownloadBatchSnapshot[]>(`/api/downloads/${encodeURIComponent(batchId)}${ownerQs()}`, {
      method: 'DELETE',
    }),
  cancelDownloadAutoResume: (batchId) =>
    apiJson<DownloadBatchSnapshot>(
      `/api/downloads/${encodeURIComponent(batchId)}/auto-resume/cancel`,
      { method: 'POST' }
    ),
  clearFinishedDownloads: () =>
    apiJson<DownloadBatchSnapshot[]>(`/api/downloads/finished${ownerQs()}`, { method: 'DELETE' }),
  subscribeDownloads: async (onBatch) => {
    const source = new EventSource(`/api/downloads/events${ownerQs()}`, { withCredentials: true });
    source.onmessage = (msg) => {
      try {
        const batch = JSON.parse(msg.data) as DownloadBatchSnapshot;
        onBatch(batch);
      } catch {
        // ignore malformed payload
      }
    };
    return () => {
      source.close();
    };
  },
};
