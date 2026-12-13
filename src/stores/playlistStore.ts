import { acceptHMRUpdate, defineStore } from 'pinia';
import { ref } from 'vue';
import {
  getTransport,
  type DraftPlaylist,
  type PublishResult,
  type QuotaSnapshot,
  type RunHistoryEntry,
  type YouTubePlaylistSummary,
} from '@/services/platform.ts';

export const usePlaylistStore = defineStore('playlists', () => {
  const playlists = ref<YouTubePlaylistSummary[]>([]);
  const drafts = ref<DraftPlaylist[]>([]);
  const history = ref<RunHistoryEntry[]>([]);
  const quota = ref<QuotaSnapshot>({
    pacificDate: '',
    usedUnits: 0,
    dailyLimit: 10_000,
    remainingUnits: 10_000,
    resetsInSeconds: 0,
  });

  const loadingPlaylists = ref(false);
  const playlistsError = ref<string | null>(null);
  const resumingRunId = ref<string | null>(null);

  async function refreshPlaylists() {
    loadingPlaylists.value = true;
    playlistsError.value = null;
    try {
      playlists.value = await getTransport().listPlaylists();
      await refreshQuota();
    } catch (e) {
      playlistsError.value = e instanceof Error ? e.message : String(e);
    } finally {
      loadingPlaylists.value = false;
    }
  }

  async function refreshDrafts() {
    drafts.value = await getTransport().listDrafts();
  }

  async function deleteDraft(id: string) {
    await getTransport().deleteDraft(id);
    await refreshDrafts();
  }

  async function refreshHistory() {
    history.value = await getTransport().listHistory();
  }

  async function deleteHistory(id: string) {
    await getTransport().deleteHistory(id);
    await refreshHistory();
  }

  async function refreshQuota() {
    quota.value = await getTransport().getQuota();
  }

  async function resumeRun(runId: string): Promise<PublishResult> {
    resumingRunId.value = runId;
    try {
      const res = await getTransport().runResumeJob(runId, () => {});
      await Promise.all([refreshHistory(), refreshQuota(), refreshPlaylists()]);
      return res;
    } finally {
      resumingRunId.value = null;
    }
  }

  async function initLocalData() {
    await Promise.all([refreshDrafts(), refreshHistory(), refreshQuota()]);
  }

  return {
    playlists,
    drafts,
    history,
    quota,
    loadingPlaylists,
    playlistsError,
    resumingRunId,
    refreshPlaylists,
    refreshDrafts,
    deleteDraft,
    refreshHistory,
    deleteHistory,
    refreshQuota,
    resumeRun,
    initLocalData,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(usePlaylistStore, import.meta.hot));
}
