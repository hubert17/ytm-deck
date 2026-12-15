import { acceptHMRUpdate, defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  getTransport,
  isTauriRuntime,
  type AppendDownloadTracksRequest,
  type DownloadBatchSnapshot,
  type DownloadToolsStatus,
  type StartDownloadRequest,
} from '@/services/platform.ts';
import { isPoordooytifyPlugin, notifyHostPlaylistSynced } from '@/utils/clientContext.ts';

export const useDownloadStore = defineStore('downloads', () => {
  const batches = ref<DownloadBatchSnapshot[]>([]);
  const toolsStatus = ref<DownloadToolsStatus | null>(null);
  const installingTools = ref(false);
  const checkingUpdates = ref(false);
  const startingPlaylistId = ref<string | null>(null);
  const actionError = ref<string | null>(null);
  const recentCompletedBatch = ref<DownloadBatchSnapshot | null>(null);

  let initialized = false;
  let unsubDownloads: (() => void) | null = null;
  let unsubTools: UnlistenFn | null = null;
  const removedBatchIds = new Set<string>();

  const activeBatches = computed(() =>
    batches.value.filter((b) => b.status === 'preparingTools' || b.status === 'running')
  );

  const activeBatchCount = computed(() => activeBatches.value.length);
  const hasActiveDownloads = computed(() => activeBatchCount.value > 0);
  const finishedBatchCount = computed(() =>
    batches.value.filter(
      (b) => b.status !== 'preparingTools' && b.status !== 'running' && !b.autoResumeAt
    ).length
  );

  function dismissRecentCompleted() {
    recentCompletedBatch.value = null;
  }

  function upsertBatch(batch: DownloadBatchSnapshot, ignoreRemoved = true) {
    if (ignoreRemoved && removedBatchIds.has(batch.id)) {
      return;
    }
    const idx = batches.value.findIndex((b) => b.id === batch.id);
    const prev = idx !== -1 ? batches.value[idx] : undefined;
    if (idx !== -1) {
      batches.value[idx] = batch;
    } else {
      batches.value.unshift(batch);
    }
    const isCompletedState =
      batch.status === 'completed' || batch.status === 'completedWithErrors';
    if (isPoordooytifyPlugin && isCompletedState) {
      if (
        prev &&
        (prev.status === 'preparingTools' || prev.status === 'running')
      ) {
        recentCompletedBatch.value = batch;
        notifyHostPlaylistSynced(batch);
      } else if (recentCompletedBatch.value?.id === batch.id) {
        recentCompletedBatch.value = batch;
      }
    }
  }

  async function refreshBatches() {
    try {
      batches.value = await getTransport().listDownloads();
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function refreshToolsStatus() {
    try {
      toolsStatus.value = await getTransport().getDownloadToolsStatus();
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function installTools(tool?: string | null) {
    installingTools.value = true;
    actionError.value = null;
    try {
      toolsStatus.value = await getTransport().installDownloadTools(tool);
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
      throw e;
    } finally {
      installingTools.value = false;
    }
  }

  async function checkToolUpdates(force = true) {
    checkingUpdates.value = true;
    actionError.value = null;
    try {
      toolsStatus.value = await getTransport().checkDownloadToolsUpdates(force);
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
    } finally {
      checkingUpdates.value = false;
    }
  }

  async function startBatch(req: StartDownloadRequest): Promise<DownloadBatchSnapshot> {
    actionError.value = null;
    try {
      const batch = await getTransport().startDownloadBatch(req);
      removedBatchIds.delete(batch.id);
      upsertBatch(batch, false);
      return batch;
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      actionError.value = msg;
      throw e;
    }
  }

  async function appendTracks(
    batchId: string,
    request: AppendDownloadTracksRequest
  ): Promise<DownloadBatchSnapshot> {
    actionError.value = null;
    try {
      const batch = await getTransport().appendDownloadTracks(batchId, request);
      removedBatchIds.delete(batch.id);
      upsertBatch(batch, false);
      return batch;
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      actionError.value = msg;
      throw e;
    }
  }

  async function downloadExistingPlaylist(
    playlistId: string,
    playlistTitle: string,
    targetDirOverride?: string | null
  ): Promise<DownloadBatchSnapshot> {
    startingPlaylistId.value = playlistId;
    actionError.value = null;
    try {
      const batch = await getTransport().startPlaylistDownload(
        playlistId,
        playlistTitle,
        targetDirOverride
      );
      upsertBatch(batch);
      return batch;
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      actionError.value = msg;
      throw e;
    } finally {
      startingPlaylistId.value = null;
    }
  }

  async function cancelBatch(batchId: string) {
    actionError.value = null;
    try {
      const batch = await getTransport().cancelDownloadBatch(batchId);
      upsertBatch(batch);
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function retryFailed(batchId: string) {
    actionError.value = null;
    try {
      const batch = await getTransport().retryFailedDownloads(batchId);
      removedBatchIds.delete(batch.id);
      upsertBatch(batch, false);
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function removeBatch(batchId: string) {
    actionError.value = null;
    removedBatchIds.add(batchId);
    try {
      batches.value = await getTransport().removeDownloadBatch(batchId);
      if (recentCompletedBatch.value?.id === batchId) {
        recentCompletedBatch.value = null;
      }
    } catch (e) {
      removedBatchIds.delete(batchId);
      actionError.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function cancelAutoResume(batchId: string): Promise<DownloadBatchSnapshot | null> {
    actionError.value = null;
    try {
      const batch = await getTransport().cancelDownloadAutoResume(batchId);
      upsertBatch(batch, false);
      return batch;
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
      return null;
    }
  }

  async function clearFinished() {
    actionError.value = null;
    try {
      batches.value = await getTransport().clearFinishedDownloads();
      if (
        recentCompletedBatch.value &&
        !batches.value.some((b) => b.id === recentCompletedBatch.value?.id)
      ) {
        recentCompletedBatch.value = null;
      }
    } catch (e) {
      actionError.value = e instanceof Error ? e.message : String(e);
    }
  }

  async function init() {
    if (initialized) return;
    initialized = true;
    await Promise.all([refreshBatches(), refreshToolsStatus()]);
    unsubDownloads = await getTransport().subscribeDownloads((batch) => {
      upsertBatch(batch);
    });
    if (isTauriRuntime()) {
      unsubTools = await listen<DownloadToolsStatus>('download-tools-updated', (ev) => {
        toolsStatus.value = ev.payload;
      });
    }
  }

  if (import.meta.hot) {
    import.meta.hot.dispose(() => {
      unsubDownloads?.();
      unsubDownloads = null;
      unsubTools?.();
      unsubTools = null;
      initialized = false;
    });
  }

  return {
    batches,
    toolsStatus,
    installingTools,
    checkingUpdates,
    startingPlaylistId,
    actionError,
    recentCompletedBatch,
    activeBatches,
    activeBatchCount,
    hasActiveDownloads,
    finishedBatchCount,
    dismissRecentCompleted,
    init,
    refreshBatches,
    refreshToolsStatus,
    installTools,
    checkToolUpdates,
    startBatch,
    appendTracks,
    downloadExistingPlaylist,
    cancelBatch,
    retryFailed,
    removeBatch,
    cancelAutoResume,
    clearFinished,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useDownloadStore, import.meta.hot));
}
