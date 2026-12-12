use crate::download_tools::{DownloadToolsManager, ResolvedToolPaths};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::sync::{broadcast, watch, Semaphore};
use uuid::Uuid;
use ytm_deck_core::m3u::{
    ensure_dir_within_base, format_playlist_name_with_owner, inspect_existing_library_playlist,
    load_manifest, plan_track_filenames, prune_orphaned_opus_files, resolve_confined_playlist_dir,
    sanitize_owner_username, sanitize_path_component, save_manifest_atomic, write_m3u8_atomic,
    M3uEntry, ManifestTrackEntry,
};
use ytm_deck_core::models::{
    DownloadBatchSnapshot, DownloadBatchStatus, DownloadTrackInput, DownloadTrackState,
    DownloadTrackStatus, ExistingLibraryPlaylistCheck, StartDownloadRequest,
};
use ytm_deck_core::navidrome::{trigger_quick_scan, NavidromeScanOutcome};
use ytm_deck_core::storage::AppStorage;

type DownloadUpdateCallback = Arc<dyn Fn(DownloadBatchSnapshot) + Send + Sync>;

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn find_active_batch_for_dir<'a>(
    batches: &'a [DownloadBatchSnapshot],
    target_dir: &Path,
) -> Option<&'a DownloadBatchSnapshot> {
    let target_lower = target_dir.to_string_lossy().to_ascii_lowercase();
    batches.iter().find(|b| {
        b.status.is_active() && b.target_dir.to_ascii_lowercase() == target_lower
    })
}

pub struct DownloadManager {
    storage: AppStorage,
    tools: Arc<DownloadToolsManager>,
    default_music_dir: Arc<Mutex<PathBuf>>,
    batches: Arc<Mutex<Vec<DownloadBatchSnapshot>>>,
    cancel_map: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    active_pids: Arc<Mutex<HashSet<u32>>>,
    tx: broadcast::Sender<DownloadBatchSnapshot>,
    on_update: Arc<Mutex<Option<DownloadUpdateCallback>>>,
}

impl DownloadManager {
    pub fn new(
        storage: AppStorage,
        tools: Arc<DownloadToolsManager>,
        default_music_dir: PathBuf,
    ) -> Self {
        let mut loaded = storage.load_download_batches();
        let mut modified = false;
        let now = Utc::now().to_rfc3339();
        for batch in &mut loaded {
            if batch.status.is_active() {
                batch.status = DownloadBatchStatus::Canceled;
                batch.finished_at = Some(now.clone());
                batch.error = Some("Interrupted by application restart.".to_string());
                for tr in &mut batch.tracks {
                    if matches!(
                        tr.status,
                        DownloadTrackStatus::Queued
                            | DownloadTrackStatus::Downloading
                            | DownloadTrackStatus::PostProcessing
                    ) {
                        tr.status = DownloadTrackStatus::Canceled;
                    }
                }
                recompute_batch_counts(batch);
                modified = true;
            }
        }
        if modified {
            let _ = storage.save_download_batches(&loaded);
        }

        let (tx, _) = broadcast::channel(256);
        Self {
            storage,
            tools,
            default_music_dir: Arc::new(Mutex::new(default_music_dir)),
            batches: Arc::new(Mutex::new(loaded)),
            cancel_map: Arc::new(Mutex::new(HashMap::new())),
            active_pids: Arc::new(Mutex::new(HashSet::new())),
            tx,
            on_update: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_default_music_dir(&self, dir: PathBuf) {
        *lock_unpoisoned(&self.default_music_dir) = dir;
    }

    pub fn default_music_dir(&self) -> PathBuf {
        lock_unpoisoned(&self.default_music_dir).clone()
    }

    pub fn resolved_base_dir(&self) -> PathBuf {
        let settings = self.storage.load_settings();
        if let Some(custom) = settings.download_base_dir.as_deref() {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        self.default_music_dir()
    }

    pub fn set_on_update(&self, cb: impl Fn(DownloadBatchSnapshot) + Send + Sync + 'static) {
        *lock_unpoisoned(&self.on_update) = Some(Arc::new(cb));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DownloadBatchSnapshot> {
        self.tx.subscribe()
    }

    pub fn list_batches(&self) -> Vec<DownloadBatchSnapshot> {
        lock_unpoisoned(&self.batches).clone()
    }

    pub fn check_existing_playlist(
        &self,
        playlist_name: &str,
        owner_username: Option<&str>,
    ) -> Result<ExistingLibraryPlaylistCheck, String> {
        inspect_existing_library_playlist(&self.resolved_base_dir(), playlist_name, owner_username)
    }

    pub fn resolve_batch_archive_target(
        &self,
        batch_id: &str,
    ) -> Result<(String, PathBuf), (u16, String)> {
        let batch = lock_unpoisoned(&self.batches)
            .iter()
            .find(|b| b.id == batch_id)
            .cloned()
            .ok_or_else(|| (404, "Download batch not found".to_string()))?;

        if batch.status.is_active() {
            return Err((409, "Batch is still downloading".to_string()));
        }
        if batch.completed_count + batch.skipped_count == 0 {
            return Err((
                400,
                "No completed tracks are available to download".to_string(),
            ));
        }

        let target_dir = PathBuf::from(&batch.target_dir);
        ensure_dir_within_base(&self.resolved_base_dir(), &target_dir).map_err(|e| (400, e))?;
        if !target_dir.is_dir() {
            return Err((
                404,
                "Playlist folder no longer exists on disk".to_string(),
            ));
        }

        Ok((batch.playlist_name, target_dir))
    }

    pub fn start_batch(
        &self,
        req: StartDownloadRequest,
        confined_to_base: bool,
    ) -> Result<DownloadBatchSnapshot, String> {
        let owner_username = sanitize_owner_username(req.owner_username.as_deref());
        let base_playlist_name = {
            let trimmed = req.playlist_name.trim();
            if trimmed.is_empty() {
                "YTM-Deck Downloads".to_string()
            } else {
                trimmed.to_string()
            }
        };
        let playlist_name =
            format_playlist_name_with_owner(&base_playlist_name, owner_username.as_deref());

        let mut unique_tracks: Vec<DownloadTrackInput> = Vec::with_capacity(req.tracks.len());
        let mut seen_ids = HashSet::new();
        for t in req.tracks {
            let vid = t.video_id.trim();
            if vid.is_empty() {
                continue;
            }
            if seen_ids.insert(vid.to_string()) {
                unique_tracks.push(t);
            }
        }
        if unique_tracks.is_empty() {
            return Err("Select at least one track to download.".to_string());
        }

        let base_dir = self.resolved_base_dir();
        let target_dir = if confined_to_base {
            resolve_confined_playlist_dir(&base_dir, &playlist_name)?
        } else if let Some(override_dir) = req
            .target_dir_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            PathBuf::from(override_dir)
        } else {
            resolve_confined_playlist_dir(&base_dir, &playlist_name)?
        };

        if let Some(existing) = find_active_batch_for_dir(&lock_unpoisoned(&self.batches), &target_dir)
        {
            return Ok(existing.clone());
        }

        let batch_id = Uuid::new_v4().to_string();
        let track_states: Vec<DownloadTrackState> = unique_tracks
            .iter()
            .map(|t| DownloadTrackState {
                video_id: t.video_id.clone(),
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration_sec: t.duration_sec,
                filename: String::new(),
                status: DownloadTrackStatus::Queued,
                percent: 0.0,
                speed: None,
                eta: None,
                error: None,
            })
            .collect();

        let batch = DownloadBatchSnapshot {
            id: batch_id.clone(),
            playlist_name,
            target_dir: target_dir.to_string_lossy().to_string(),
            m3u8_path: None,
            append_mode: req.append_mode,
            replace_existing: req.replace_existing && !req.append_mode,
            owner_username,
            navidrome_scan_status: None,
            navidrome_scan_error: None,
            status: DownloadBatchStatus::PreparingTools,
            created_at: Utc::now().to_rfc3339(),
            finished_at: None,
            total_tracks: track_states.len(),
            completed_count: 0,
            skipped_count: 0,
            failed_count: 0,
            tracks: track_states,
            error: None,
        };

        let (cancel_tx, cancel_rx) = watch::channel(false);
        lock_unpoisoned(&self.cancel_map).insert(batch_id.clone(), cancel_tx);

        {
            let mut list = lock_unpoisoned(&self.batches);
            list.insert(0, batch.clone());
            list.truncate(50);
        }
        let _ = self.storage.upsert_download_batch(batch.clone());
        emit_snapshot(&self.tx, &self.on_update, &batch);

        let ctx = BatchRunContext {
            batch_id,
            target_dir,
            inputs: unique_tracks,
            storage: self.storage.clone(),
            tools: self.tools.clone(),
            batches: self.batches.clone(),
            cancel_map: self.cancel_map.clone(),
            active_pids: self.active_pids.clone(),
            tx: self.tx.clone(),
            on_update: self.on_update.clone(),
        };

        tauri::async_runtime::spawn(async move {
            run_batch_task(ctx, cancel_rx, None).await;
        });

        Ok(batch)
    }

    pub fn cancel_batch(&self, batch_id: &str) -> Result<DownloadBatchSnapshot, String> {
        let tx = lock_unpoisoned(&self.cancel_map).get(batch_id).cloned();
        if let Some(sender) = tx {
            let _ = sender.send(true);
            let snap = lock_unpoisoned(&self.batches)
                .iter()
                .find(|b| b.id == batch_id)
                .cloned()
                .ok_or_else(|| "Download batch not found.".to_string())?;
            return Ok(snap);
        }

        let snap = lock_unpoisoned(&self.batches)
            .iter()
            .find(|b| b.id == batch_id)
            .cloned()
            .ok_or_else(|| "Download batch not found.".to_string())?;
        Ok(snap)
    }

    pub fn retry_failed_batch(
        &self,
        batch_id: &str,
        confined_to_base: bool,
    ) -> Result<DownloadBatchSnapshot, String> {
        let existing = lock_unpoisoned(&self.batches)
            .iter()
            .find(|b| b.id == batch_id)
            .cloned()
            .ok_or_else(|| "Download batch not found.".to_string())?;

        if existing.status.is_active() {
            return Err("Batch is still running.".to_string());
        }

        let target_dir = PathBuf::from(&existing.target_dir);
        if confined_to_base {
            ensure_dir_within_base(&self.resolved_base_dir(), &target_dir)?;
        }

        if find_active_batch_for_dir(&lock_unpoisoned(&self.batches), &target_dir).is_some() {
            return Err("A sync for this playlist is already running.".to_string());
        }

        let retry_indices: Vec<usize> = existing
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(idx, tr)| tr.status.is_retryable().then_some(idx))
            .collect();

        if retry_indices.is_empty() {
            return Err("No failed or canceled tracks to retry in this batch.".to_string());
        }

        let inputs: Vec<DownloadTrackInput> = existing
            .tracks
            .iter()
            .map(|tr| DownloadTrackInput {
                video_id: tr.video_id.clone(),
                title: tr.title.clone(),
                artist: tr.artist.clone(),
                album: tr.album.clone(),
                duration_sec: tr.duration_sec,
                thumbnail_url: None,
            })
            .collect();

        let mut reset_batch = existing.clone();
        reset_batch.status = DownloadBatchStatus::PreparingTools;
        reset_batch.finished_at = None;
        reset_batch.error = None;
        for &idx in &retry_indices {
            let tr = &mut reset_batch.tracks[idx];
            tr.status = DownloadTrackStatus::Queued;
            tr.percent = 0.0;
            tr.speed = None;
            tr.eta = None;
            tr.error = None;
        }
        recompute_batch_counts(&mut reset_batch);

        let (cancel_tx, cancel_rx) = watch::channel(false);
        lock_unpoisoned(&self.cancel_map).insert(batch_id.to_string(), cancel_tx);

        {
            let mut list = lock_unpoisoned(&self.batches);
            if let Some(slot) = list.iter_mut().find(|b| b.id == batch_id) {
                *slot = reset_batch.clone();
            }
        }
        let _ = self.storage.upsert_download_batch(reset_batch.clone());
        emit_snapshot(&self.tx, &self.on_update, &reset_batch);

        let ctx = BatchRunContext {
            batch_id: batch_id.to_string(),
            target_dir,
            inputs,
            storage: self.storage.clone(),
            tools: self.tools.clone(),
            batches: self.batches.clone(),
            cancel_map: self.cancel_map.clone(),
            active_pids: self.active_pids.clone(),
            tx: self.tx.clone(),
            on_update: self.on_update.clone(),
        };

        let only_set: HashSet<usize> = retry_indices.into_iter().collect();
        tauri::async_runtime::spawn(async move {
            run_batch_task(ctx, cancel_rx, Some(only_set)).await;
        });

        Ok(reset_batch)
    }

    pub fn clear_finished(&self, owner: Option<&str>) -> Vec<DownloadBatchSnapshot> {
        let norm_owner = sanitize_owner_username(owner);
        let mut list = lock_unpoisoned(&self.batches);
        if let Some(ref u) = norm_owner {
            list.retain(|b| {
                b.status.is_active()
                    || !b
                        .owner_username
                        .as_deref()
                        .is_some_and(|bo| bo.eq_ignore_ascii_case(u))
            });
            let visible: Vec<DownloadBatchSnapshot> = list
                .iter()
                .filter(|b| {
                    b.owner_username
                        .as_deref()
                        .is_some_and(|bo| bo.eq_ignore_ascii_case(u))
                })
                .cloned()
                .collect();
            let to_save = list.clone();
            drop(list);
            let _ = self.storage.save_download_batches(&to_save);
            visible
        } else {
            list.retain(|b| b.status.is_active());
            let remaining = list.clone();
            drop(list);
            let _ = self.storage.save_download_batches(&remaining);
            remaining
        }
    }

    pub fn force_kill_all_sync(&self) {
        let pids: Vec<u32> = lock_unpoisoned(&self.active_pids).drain().collect();
        for pid in pids {
            kill_pid_sync(pid);
        }
    }
}

struct BatchRunContext {
    batch_id: String,
    target_dir: PathBuf,
    inputs: Vec<DownloadTrackInput>,
    storage: AppStorage,
    tools: Arc<DownloadToolsManager>,
    batches: Arc<Mutex<Vec<DownloadBatchSnapshot>>>,
    cancel_map: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    active_pids: Arc<Mutex<HashSet<u32>>>,
    tx: broadcast::Sender<DownloadBatchSnapshot>,
    on_update: Arc<Mutex<Option<DownloadUpdateCallback>>>,
}

async fn run_batch_task(
    ctx: BatchRunContext,
    cancel_rx: watch::Receiver<bool>,
    only_indices: Option<HashSet<usize>>,
) {
    let tool_paths = match ctx.tools.ensure_ready().await {
        Ok(paths) => paths,
        Err(err) => {
            update_batch(&ctx, |b| {
                b.status = DownloadBatchStatus::Failed;
                b.finished_at = Some(Utc::now().to_rfc3339());
                b.error = Some(err.clone());
                for (idx, tr) in b.tracks.iter_mut().enumerate() {
                    if only_indices
                        .as_ref()
                        .is_none_or(|set| set.contains(&idx))
                        && !tr.status.is_terminal_success()
                    {
                        tr.status = DownloadTrackStatus::Failed;
                        tr.error = Some(err.clone());
                    }
                }
                recompute_batch_counts(b);
            });
            persist_and_cleanup(&ctx).await;
            return;
        }
    };

    if *cancel_rx.borrow() {
        finalize_canceled(&ctx, only_indices.as_ref()).await;
        return;
    }

    if let Err(err) = tokio::fs::create_dir_all(&ctx.target_dir).await {
        let msg = format!("Failed creating download folder: {err}");
        update_batch(&ctx, |b| {
            b.status = DownloadBatchStatus::Failed;
            b.finished_at = Some(Utc::now().to_rfc3339());
            b.error = Some(msg.clone());
            recompute_batch_counts(b);
        });
        persist_and_cleanup(&ctx).await;
        return;
    }

    let manifest = load_manifest(&ctx.target_dir);
    let planned = plan_track_filenames(&ctx.target_dir, &ctx.inputs, &manifest);

    update_batch(&ctx, |b| {
        b.status = DownloadBatchStatus::Running;
        for (idx, plan) in planned.iter().enumerate() {
            if let Some(tr) = b.tracks.get_mut(idx) {
                tr.filename = plan.filename.clone();
                let should_run = only_indices
                    .as_ref()
                    .is_none_or(|set| set.contains(&idx));
                if should_run && plan.already_exists {
                    tr.status = DownloadTrackStatus::SkippedExisting;
                    tr.percent = 100.0;
                    tr.speed = None;
                    tr.eta = None;
                }
            }
        }
        recompute_batch_counts(b);
    });

    let settings = ctx.storage.load_settings();
    let concurrency = usize::from(settings.download_concurrency.clamp(1, 8));
    let cookies_path = settings
        .download_cookies_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file());

    let sem = Arc::new(Semaphore::new(concurrency));
    let mut handles = Vec::new();

    for (idx, plan) in planned.iter().enumerate() {
        let should_run = only_indices
            .as_ref()
            .is_none_or(|set| set.contains(&idx));
        if !should_run || plan.already_exists {
            continue;
        }

        let sem_ref = sem.clone();
        let tools_clone = tool_paths.clone();
        let cookies_clone = cookies_path.clone();
        let target_dir = ctx.target_dir.clone();
        let video_id = plan.video_id.clone();
        let stem = plan.stem.clone();
        let mut rx_cancel = cancel_rx.clone();
        let batches_ref = ctx.batches.clone();
        let batch_id = ctx.batch_id.clone();
        let active_pids = ctx.active_pids.clone();
        let tx = ctx.tx.clone();
        let on_update = ctx.on_update.clone();

        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem_ref.acquire().await else {
                return;
            };

            if *rx_cancel.borrow() {
                update_track_in_batch(
                    &batches_ref,
                    &tx,
                    &on_update,
                    &batch_id,
                    idx,
                    |tr| {
                        tr.status = DownloadTrackStatus::Canceled;
                    },
                );
                return;
            }

            update_track_in_batch(
                &batches_ref,
                &tx,
                &on_update,
                &batch_id,
                idx,
                |tr| {
                    tr.status = DownloadTrackStatus::Downloading;
                    tr.percent = 0.0;
                    tr.error = None;
                },
            );

            let temp_cookies_path = cookies_clone.as_deref().and_then(|orig| {
                let tmp = std::env::temp_dir()
                    .join(format!("ytm-deck-cookies-{}-{}.txt", batch_id, idx));
                if std::fs::copy(orig, &tmp).is_ok() {
                    Some(tmp)
                } else {
                    None
                }
            });

            let args = build_ytdlp_args(
                &video_id,
                &target_dir,
                &stem,
                &tools_clone,
                temp_cookies_path.as_deref(),
            );

            let prog_batches = batches_ref.clone();
            let prog_tx = tx.clone();
            let prog_on_update = on_update.clone();
            let prog_batch_id = batch_id.clone();

            let outcome = run_ytdlp_track(
                &tools_clone.ytdlp,
                &args,
                &target_dir,
                &stem,
                &mut rx_cancel,
                &active_pids,
                move |progress| {
                    update_track_in_batch(
                        &prog_batches,
                        &prog_tx,
                        &prog_on_update,
                        &prog_batch_id,
                        idx,
                        |tr| match progress {
                            TrackProgressEvent::Download {
                                percent,
                                speed,
                                eta,
                            } => {
                                if tr.status != DownloadTrackStatus::PostProcessing {
                                    tr.status = DownloadTrackStatus::Downloading;
                                }
                                tr.percent = percent;
                                tr.speed = speed;
                                tr.eta = eta;
                            }
                            TrackProgressEvent::PostProcessing => {
                                tr.status = DownloadTrackStatus::PostProcessing;
                                tr.percent = 100.0;
                                tr.speed = None;
                                tr.eta = None;
                            }
                        },
                    );
                },
            )
            .await;

            if let Some(tmp) = temp_cookies_path {
                let _ = std::fs::remove_file(tmp);
            }

            match outcome {
                TrackOutcome::Completed => {
                    update_track_in_batch(
                        &batches_ref,
                        &tx,
                        &on_update,
                        &batch_id,
                        idx,
                        |tr| {
                            tr.status = DownloadTrackStatus::Completed;
                            tr.percent = 100.0;
                            tr.speed = None;
                            tr.eta = None;
                            tr.error = None;
                        },
                    );
                }
                TrackOutcome::Canceled => {
                    cleanup_partial_files(&target_dir, &stem);
                    update_track_in_batch(
                        &batches_ref,
                        &tx,
                        &on_update,
                        &batch_id,
                        idx,
                        |tr| {
                            tr.status = DownloadTrackStatus::Canceled;
                            tr.speed = None;
                            tr.eta = None;
                        },
                    );
                }
                TrackOutcome::Failed(err_msg) => {
                    cleanup_partial_files(&target_dir, &stem);
                    update_track_in_batch(
                        &batches_ref,
                        &tx,
                        &on_update,
                        &batch_id,
                        idx,
                        |tr| {
                            tr.status = DownloadTrackStatus::Failed;
                            tr.speed = None;
                            tr.eta = None;
                            tr.error = Some(err_msg);
                        },
                    );
                }
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    let was_canceled = *cancel_rx.borrow();
    finalize_manifest_and_m3u8(&ctx, was_canceled);

    if !was_canceled {
        let should_scan = {
            let list = lock_unpoisoned(&ctx.batches);
            list.iter().find(|b| b.id == ctx.batch_id).is_some_and(|b| {
                b.m3u8_path.is_some()
                    && matches!(
                        b.status,
                        DownloadBatchStatus::Completed | DownloadBatchStatus::CompletedWithErrors
                    )
            })
        };
        if should_scan {
            let settings = ctx.storage.load_settings();
            let secrets = ctx.storage.load_secrets();
            let url = settings.navidrome_url.as_deref().unwrap_or("");
            let user = settings.navidrome_username.as_deref().unwrap_or("");
            let outcome = trigger_quick_scan(url, user, &secrets.navidrome_password).await;
            match outcome {
                NavidromeScanOutcome::Triggered => {
                    update_batch(&ctx, |b| {
                        b.navidrome_scan_status = Some("triggered".to_string());
                        b.navidrome_scan_error = None;
                    });
                }
                NavidromeScanOutcome::Failed(err) => {
                    update_batch(&ctx, |b| {
                        b.navidrome_scan_status = Some("failed".to_string());
                        b.navidrome_scan_error = Some(err);
                    });
                }
                NavidromeScanOutcome::NotConfigured => {}
            }
        }
    }

    persist_and_cleanup(&ctx).await;
}

async fn finalize_canceled(ctx: &BatchRunContext, only_indices: Option<&HashSet<usize>>) {
    update_batch(ctx, |b| {
        b.status = DownloadBatchStatus::Canceled;
        b.finished_at = Some(Utc::now().to_rfc3339());
        for (idx, tr) in b.tracks.iter_mut().enumerate() {
            if only_indices.is_none_or(|s| s.contains(&idx)) && !tr.status.is_terminal_success() {
                tr.status = DownloadTrackStatus::Canceled;
            }
        }
        recompute_batch_counts(b);
    });
    persist_and_cleanup(ctx).await;
}

fn finalize_manifest_and_m3u8(ctx: &BatchRunContext, was_canceled: bool) {
    let snapshot_opt = lock_unpoisoned(&ctx.batches)
        .iter()
        .find(|b| b.id == ctx.batch_id)
        .cloned();

    let Some(snapshot) = snapshot_opt else {
        return;
    };

    let mut manifest = load_manifest(&ctx.target_dir);
    let mut m3u_entries = Vec::new();

    for tr in &snapshot.tracks {
        if tr.status.is_terminal_success() && !tr.filename.is_empty() {
            let full_path = ctx.target_dir.join(&tr.filename);
            if full_path.is_file() {
                manifest.tracks.insert(
                    tr.video_id.clone(),
                    ManifestTrackEntry {
                        filename: tr.filename.clone(),
                        title: tr.title.clone(),
                        artist: tr.artist.clone(),
                        album: tr.album.clone(),
                        duration_sec: tr.duration_sec,
                    },
                );
                m3u_entries.push(M3uEntry {
                    filename: tr.filename.clone(),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    duration_sec: tr.duration_sec,
                });
            }
        }
    }

    if !was_canceled && snapshot.replace_existing && !snapshot.append_mode && !m3u_entries.is_empty()
    {
        let kept: HashSet<String> = m3u_entries.iter().map(|e| e.filename.clone()).collect();
        prune_orphaned_opus_files(&ctx.target_dir, &kept, &mut manifest);
    }

    let _ = save_manifest_atomic(&ctx.target_dir, &manifest);

    let m3u8_path = if !m3u_entries.is_empty() {
        write_m3u8_atomic(
            &ctx.target_dir,
            &snapshot.playlist_name,
            &m3u_entries,
            snapshot.append_mode,
        )
        .ok()
        .map(|p| p.to_string_lossy().to_string())
    } else {
        None
    };

    update_batch(ctx, |b| {
        if m3u8_path.is_some() {
            b.m3u8_path = m3u8_path;
        }
        b.finished_at = Some(Utc::now().to_rfc3339());
        recompute_batch_counts(b);
        let success_count = b.completed_count + b.skipped_count;
        b.status = if was_canceled {
            DownloadBatchStatus::Canceled
        } else if b.failed_count == 0 {
            DownloadBatchStatus::Completed
        } else if success_count > 0 {
            DownloadBatchStatus::CompletedWithErrors
        } else {
            DownloadBatchStatus::Failed
        };
    });
}

async fn persist_and_cleanup(ctx: &BatchRunContext) {
    lock_unpoisoned(&ctx.cancel_map).remove(&ctx.batch_id);
    let snap = lock_unpoisoned(&ctx.batches)
        .iter()
        .find(|b| b.id == ctx.batch_id)
        .cloned();
    if let Some(b) = snap {
        let _ = ctx.storage.upsert_download_batch(b.clone());
        emit_snapshot(&ctx.tx, &ctx.on_update, &b);
    }
}

fn update_batch(ctx: &BatchRunContext, f: impl FnOnce(&mut DownloadBatchSnapshot)) {
    let mut list = lock_unpoisoned(&ctx.batches);
    if let Some(batch) = list.iter_mut().find(|b| b.id == ctx.batch_id) {
        f(batch);
        let cloned = batch.clone();
        drop(list);
        emit_snapshot(&ctx.tx, &ctx.on_update, &cloned);
    }
}

fn update_track_in_batch(
    batches: &Mutex<Vec<DownloadBatchSnapshot>>,
    tx: &broadcast::Sender<DownloadBatchSnapshot>,
    on_update: &Mutex<Option<DownloadUpdateCallback>>,
    batch_id: &str,
    idx: usize,
    f: impl FnOnce(&mut DownloadTrackState),
) {
    let mut list = lock_unpoisoned(batches);
    if let Some(batch) = list.iter_mut().find(|b| b.id == batch_id) {
        if let Some(tr) = batch.tracks.get_mut(idx) {
            f(tr);
        }
        recompute_batch_counts(batch);
        let cloned = batch.clone();
        drop(list);
        emit_snapshot(tx, on_update, &cloned);
    }
}

fn recompute_batch_counts(batch: &mut DownloadBatchSnapshot) {
    let mut completed = 0;
    let mut skipped = 0;
    let mut failed = 0;
    for tr in &batch.tracks {
        match tr.status {
            DownloadTrackStatus::Completed => completed += 1,
            DownloadTrackStatus::SkippedExisting => skipped += 1,
            DownloadTrackStatus::Failed => failed += 1,
            _ => {}
        }
    }
    batch.completed_count = completed;
    batch.skipped_count = skipped;
    batch.failed_count = failed;
}

fn emit_snapshot(
    tx: &broadcast::Sender<DownloadBatchSnapshot>,
    on_update: &Mutex<Option<DownloadUpdateCallback>>,
    batch: &DownloadBatchSnapshot,
) {
    let _ = tx.send(batch.clone());
    let cb = lock_unpoisoned(on_update).clone();
    if let Some(f) = cb {
        f(batch.clone());
    }
}

enum TrackProgressEvent {
    Download {
        percent: f32,
        speed: Option<String>,
        eta: Option<String>,
    },
    PostProcessing,
}

enum TrackOutcome {
    Completed,
    Canceled,
    Failed(String),
}

async fn read_lines_lossy<R>(reader: R, mut on_line: impl FnMut(String))
where
    R: AsyncRead + Unpin,
{
    let mut buf_reader = BufReader::new(reader);
    let mut buf = Vec::with_capacity(256);
    loop {
        buf.clear();
        match buf_reader.read_until(b'\n', &mut buf).await {
            Ok(0) => break,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                let line = String::from_utf8_lossy(&buf).into_owned();
                on_line(line);
            }
            Err(_) => break,
        }
    }
}

async fn run_ytdlp_track(
    ytdlp_bin: &Path,
    args: &[String],
    target_dir: &Path,
    stem: &str,
    cancel_rx: &mut watch::Receiver<bool>,
    active_pids: &Mutex<HashSet<u32>>,
    mut on_progress: impl FnMut(TrackProgressEvent) + Send + 'static,
) -> TrackOutcome {
    let mut cmd = Command::new(ytdlp_bin);
    cmd.args(args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8:replace")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return TrackOutcome::Failed(format!("Failed spawning yt-dlp: {e}")),
    };

    let pid = child.id();
    if let Some(p) = pid {
        lock_unpoisoned(active_pids).insert(p);
    }

    #[cfg(target_os = "windows")]
    let _win_job = child
        .raw_handle()
        .and_then(|h| crate::tunnel::win_job::WinJobObject::attach(h).ok());

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let last_error_line = Arc::new(Mutex::new(None::<String>));
    let last_ytdlp_error = Arc::new(Mutex::new(None::<String>));
    let err_slot = last_error_line.clone();
    let ytdlp_err_slot = last_ytdlp_error.clone();
    let stderr_task = stderr.map(|err_stream| {
        tokio::spawn(async move {
            read_lines_lossy(err_stream, |line| {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    if trimmed.starts_with("ERROR:") {
                        *lock_unpoisoned(&ytdlp_err_slot) = Some(trimmed.to_string());
                    }
                    *lock_unpoisoned(&err_slot) = Some(trimmed.to_string());
                }
            })
            .await;
        })
    });

    let stdout_task = stdout.map(|out_stream| {
        tokio::spawn(async move {
            let mut last_emit = Instant::now() - Duration::from_secs(1);
            read_lines_lossy(out_stream, |line| {
                if let Some((pct, speed, eta, finished)) = parse_progress_line(&line) {
                    if finished || last_emit.elapsed() >= Duration::from_millis(250) {
                        last_emit = Instant::now();
                        on_progress(TrackProgressEvent::Download {
                            percent: pct,
                            speed,
                            eta,
                        });
                    }
                } else if is_postprocessing_line(&line) {
                    on_progress(TrackProgressEvent::PostProcessing);
                }
            })
            .await;
        })
    });

    let outcome = tokio::select! {
        _ = cancel_rx.changed() => {
            terminate_child(&mut child, pid).await;
            TrackOutcome::Canceled
        }
        wait_res = child.wait() => {
            if let Some(t) = stdout_task {
                let _ = t.await;
            }
            if let Some(t) = stderr_task {
                let _ = t.await;
            }
            match wait_res {
                Ok(status) if status.success() => {
                    if target_dir.join(format!("{stem}.opus")).is_file() {
                        TrackOutcome::Completed
                    } else {
                        let detail = lock_unpoisoned(&last_ytdlp_error)
                            .clone()
                            .or_else(|| lock_unpoisoned(&last_error_line).clone());
                        TrackOutcome::Failed(
                            detail.unwrap_or_else(|| "yt-dlp exited without producing .opus file.".to_string())
                        )
                    }
                }
                Ok(status) => {
                    let detail = lock_unpoisoned(&last_ytdlp_error)
                        .clone()
                        .or_else(|| lock_unpoisoned(&last_error_line).clone());
                    TrackOutcome::Failed(
                        detail.unwrap_or_else(|| format!("yt-dlp exited with {status}"))
                    )
                }
                Err(e) => TrackOutcome::Failed(format!("yt-dlp wait error: {e}")),
            }
        }
    };

    if let Some(p) = pid {
        lock_unpoisoned(active_pids).remove(&p);
    }

    outcome
}

async fn terminate_child(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(raw_pid) = pid {
        unsafe {
            libc::kill(raw_pid as libc::pid_t, libc::SIGINT);
        }
        if tokio::time::timeout(Duration::from_millis(1500), child.wait())
            .await
            .is_ok()
        {
            return;
        }
    }
    #[cfg(not(unix))]
    let _ = pid;

    let _ = child.kill().await;
    let _ = tokio::time::timeout(Duration::from_secs(1), child.wait()).await;
}

fn kill_pid_sync(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(handle, 1);
                let _ = CloseHandle(handle);
            }
        }
    }
}

fn cleanup_partial_files(target_dir: &Path, stem: &str) {
    let Ok(entries) = std::fs::read_dir(target_dir) else {
        return;
    };
    let prefix = format!("{stem}.");
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with(&prefix) {
            continue;
        }
        if name.ends_with(".opus") {
            continue;
        }
        if name.ends_with(".part")
            || name.ends_with(".ytdl")
            || name.ends_with(".temp")
            || name.ends_with(".webm")
            || name.ends_with(".m4a")
            || name.ends_with(".webp")
            || name.ends_with(".jpg")
            || name.ends_with(".png")
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(crate) fn build_ytdlp_args(
    video_id: &str,
    target_dir: &Path,
    stem: &str,
    tools: &ResolvedToolPaths,
    cookies_path: Option<&Path>,
) -> Vec<String> {
    let output_template = target_dir
        .join(format!("{stem}.%(ext)s"))
        .to_string_lossy()
        .to_string();

    let mut args = vec![
        "--no-playlist".to_string(),
        "--no-overwrites".to_string(),
        "--no-warnings".to_string(),
        "--newline".to_string(),
        "--progress".to_string(),
        "--progress-template".to_string(),
        "download:YTMDECK_DL|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s|%(progress.status)s".to_string(),
        "-f".to_string(),
        "bestaudio[acodec=opus]/bestaudio/best".to_string(),
        "-x".to_string(),
        "--audio-format".to_string(),
        "opus".to_string(),
        "--audio-quality".to_string(),
        "0".to_string(),
        "--embed-metadata".to_string(),
        "--embed-thumbnail".to_string(),
        "--convert-thumbnails".to_string(),
        "jpg".to_string(),
        "--ppa".to_string(),
        "ThumbnailsConvertor+ffmpeg_o:-c:v mjpeg -vf \"crop='min(iw,ih)':'min(iw,ih)'\"".to_string(),
        "--replace-in-metadata".to_string(),
        "artist,album_artist,uploader".to_string(),
        " - Topic$".to_string(),
        "".to_string(),
        "-N".to_string(),
        "4".to_string(),
        "--retries".to_string(),
        "10".to_string(),
        "--fragment-retries".to_string(),
        "10".to_string(),
        "--retry-sleep".to_string(),
        "http:exp=1:60".to_string(),
        "--ffmpeg-location".to_string(),
        tools.ffmpeg_dir.to_string_lossy().to_string(),
        "--js-runtimes".to_string(),
        format!("deno:{}", tools.deno.to_string_lossy()),
    ];

    if let Some(cookies) = cookies_path {
        args.push("--cookies".to_string());
        args.push(cookies.to_string_lossy().to_string());
    }

    args.push("-o".to_string());
    args.push(output_template);
    args.push(format!("https://music.youtube.com/watch?v={video_id}"));
    args
}

pub(crate) fn parse_progress_line(line: &str) -> Option<(f32, Option<String>, Option<String>, bool)> {
    let rest = line.trim().strip_prefix("YTMDECK_DL|")?;
    let mut parts = rest.splitn(4, '|');
    let pct_raw = parts.next()?.trim();
    let speed_raw = parts.next().unwrap_or("").trim();
    let eta_raw = parts.next().unwrap_or("").trim();
    let status_raw = parts.next().unwrap_or("").trim();

    let pct_str = pct_raw.trim_end_matches('%').trim();
    let pct = pct_str.parse::<f32>().unwrap_or(0.0).clamp(0.0, 100.0);

    let clean_opt = |s: &str| -> Option<String> {
        if s.is_empty() || s.eq_ignore_ascii_case("NA") || s.eq_ignore_ascii_case("Unknown") {
            None
        } else {
            Some(s.to_string())
        }
    };

    let finished = status_raw.eq_ignore_ascii_case("finished");
    Some((
        if finished { 100.0 } else { pct },
        clean_opt(speed_raw),
        clean_opt(eta_raw),
        finished,
    ))
}

fn is_postprocessing_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("[ExtractAudio]")
        || trimmed.starts_with("[Metadata]")
        || trimmed.starts_with("[EmbedThumbnail]")
        || trimmed.starts_with("[ThumbnailsConvertor]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_progress_line_extracts_percent_speed_eta_and_finished() {
        let p = parse_progress_line("YTMDECK_DL| 42.5%| 1.23MiB/s|00:04|downloading").unwrap();
        assert!((p.0 - 42.5).abs() < 0.01);
        assert_eq!(p.1.as_deref(), Some("1.23MiB/s"));
        assert_eq!(p.2.as_deref(), Some("00:04"));
        assert!(!p.3);

        let done = parse_progress_line("YTMDECK_DL|100.0%|NA|00:00|finished").unwrap();
        assert_eq!(done.0, 100.0);
        assert_eq!(done.1, None);
        assert!(done.3);

        assert!(parse_progress_line("[download] Destination: foo.webm").is_none());
    }

    #[test]
    fn build_ytdlp_args_includes_opus_crop_topic_strip_and_optional_cookies() {
        let tools = ResolvedToolPaths {
            ytdlp: PathBuf::from("/bin/yt-dlp"),
            ffmpeg_dir: PathBuf::from("/bin"),
            deno: PathBuf::from("/bin/deno"),
        };
        let args = build_ytdlp_args(
            "dQw4w9WgXcQ",
            Path::new("/music/ytm-deck/Mix"),
            "Artist - Song",
            &tools,
            Some(Path::new("/tmp/cookies.txt")),
        );

        assert!(args.windows(2).any(|w| w == ["-f", "bestaudio[acodec=opus]/bestaudio/best"]));
        assert!(args.windows(2).any(|w| w == ["--audio-format", "opus"]));
        assert!(args.windows(2).any(|w| w == ["--audio-quality", "0"]));
        assert!(args.windows(2).any(|w| {
            w == [
                "--ppa",
                "ThumbnailsConvertor+ffmpeg_o:-c:v mjpeg -vf \"crop='min(iw,ih)':'min(iw,ih)'\"",
            ]
        }));
        assert!(args.windows(2).any(|w| w == ["-N", "4"]));
        assert!(args.contains(&"--embed-thumbnail".to_string()));
        assert!(args.contains(&"--embed-metadata".to_string()));
        assert!(args.windows(2).any(|w| w == ["--js-runtimes", "deno:/bin/deno"]));
        assert!(args.windows(2).any(|w| w == ["--cookies", "/tmp/cookies.txt"]));
        assert!(args.last().unwrap().ends_with("watch?v=dQw4w9WgXcQ"));
    }

    #[tokio::test]
    async fn read_lines_lossy_survives_non_utf8_windows_bytes() {
        let payload: &[u8] = b"[download] Destination: C:\\Music\\90s\x962000s\\Roxette - Joyride.webm\r\nYTMDECK_DL| 50.0%| 2.0MiB/s|00:02|downloading\r\n[ExtractAudio] Destination: done\n";
        let mut lines = Vec::new();
        read_lines_lossy(std::io::Cursor::new(payload), |line| {
            lines.push(line);
        })
        .await;

        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("Roxette - Joyride.webm"));
        assert!(lines[0].contains('\u{FFFD}'));
        assert!(parse_progress_line(&lines[1]).is_some());
        assert!(is_postprocessing_line(&lines[2]));
    }

    #[test]
    fn find_active_batch_for_dir_deduplicates_active_but_allows_finished_batches() {
        let make_batch = |id: &str, dir: &str, status: DownloadBatchStatus| DownloadBatchSnapshot {
            id: id.to_string(),
            playlist_name: "Mix (@hubert17)".to_string(),
            target_dir: dir.to_string(),
            m3u8_path: None,
            append_mode: false,
            replace_existing: false,
            owner_username: Some("hubert17".to_string()),
            navidrome_scan_status: None,
            navidrome_scan_error: None,
            status,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: None,
            total_tracks: 1,
            completed_count: 0,
            skipped_count: 0,
            failed_count: 0,
            tracks: vec![],
            error: None,
        };

        let finished = vec![
            make_batch("b1", "/music/Mix (@hubert17)", DownloadBatchStatus::Completed),
            make_batch("b2", "/music/Mix (@hubert17)", DownloadBatchStatus::Canceled),
        ];
        assert!(find_active_batch_for_dir(&finished, Path::new("/music/Mix (@hubert17)")).is_none());

        let active = vec![
            make_batch("b1", "/music/Mix (@hubert17)", DownloadBatchStatus::Completed),
            make_batch("b3", "/music/mix (@hubert17)", DownloadBatchStatus::Running),
        ];
        let hit = find_active_batch_for_dir(&active, Path::new("/music/Mix (@hubert17)")).unwrap();
        assert_eq!(hit.id, "b3");
    }

    #[test]
    fn build_playlist_zip_wraps_folder_and_excludes_dotfiles() {
        let dir = std::env::temp_dir().join(format!("ytm-deck-zip-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 - Track.opus"), b"fake-opus-bytes").unwrap();
        std::fs::write(dir.join("My Mix.m3u8"), b"#EXTM3U\n01 - Track.opus\n").unwrap();
        std::fs::write(dir.join(".ytm-deck-manifest.json"), b"{}").unwrap();
        std::fs::write(dir.join(".DS_Store"), b"junk").unwrap();
        std::fs::write(dir.join("temp.part"), b"partial").unwrap();

        let (zip_path, zip_filename, size_bytes) =
            build_playlist_zip_to_temp_file("My Mix", &dir).unwrap();
        assert_eq!(zip_filename, "My Mix.zip");
        assert!(size_bytes > 0);

        let file = std::fs::File::open(&zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert_eq!(archive.len(), 2);

        let mut names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["My Mix/01 - Track.opus", "My Mix/My Mix.m3u8"]);

        {
            let mut entry = archive.by_name("My Mix/01 - Track.opus").unwrap();
            assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut buf).unwrap();
            assert_eq!(buf, b"fake-opus-bytes");
        }
        {
            let mut entry = archive.by_name("My Mix/My Mix.m3u8").unwrap();
            assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut buf).unwrap();
            assert_eq!(buf, b"#EXTM3U\n01 - Track.opus\n");
        }

        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_playlist_zip_errors_when_no_eligible_files() {
        let dir = std::env::temp_dir().join(format!("ytm-deck-zip-empty-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".ytm-deck-manifest.json"), b"{}").unwrap();

        let err = build_playlist_zip_to_temp_file("Empty Mix", &dir).unwrap_err();
        assert!(err.contains("No downloadable files"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Package all eligible files inside `target_dir` (tracks + `.m3u8`, excluding dotfiles and
/// partial temp files) under a top-level `<playlist>/` directory inside a STORE-mode ZIP file.
pub fn build_playlist_zip_to_temp_file(
    playlist_name: &str,
    target_dir: &Path,
) -> Result<(PathBuf, String, u64), String> {
    use std::io::Write;

    let sanitized = sanitize_path_component(playlist_name, 100);
    let folder_stem = if sanitized == "_" {
        "Playlist".to_string()
    } else {
        sanitized
    };

    let entries_iter = std::fs::read_dir(target_dir)
        .map_err(|e| format!("Failed to read playlist directory: {e}"))?;

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry_res in entries_iter {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.starts_with('.') {
            continue;
        }
        let lower = file_name.to_ascii_lowercase();
        if lower.ends_with(".part") || lower.ends_with(".ytdl") || lower.ends_with(".tmp") {
            continue;
        }
        files.push((file_name, path));
    }

    files.sort_by(|a, b| a.0.cmp(&b.0));

    if files.is_empty() {
        return Err("No downloadable files found in playlist folder".to_string());
    }

    let temp_path = std::env::temp_dir().join(format!("ytm-deck-archive-{}.zip", Uuid::new_v4()));

    let write_res: Result<u64, String> = (|| {
        let file = std::fs::File::create(&temp_path)
            .map_err(|e| format!("Failed to create temporary ZIP file: {e}"))?;
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        for (file_name, file_path) in &files {
            let entry_name = format!("{folder_stem}/{file_name}");
            zip_writer
                .start_file(&entry_name, options)
                .map_err(|e| format!("Failed to add ZIP entry {entry_name}: {e}"))?;
            let mut src = std::fs::File::open(file_path)
                .map_err(|e| format!("Failed to read {file_name}: {e}"))?;
            std::io::copy(&mut src, &mut zip_writer)
                .map_err(|e| format!("Failed to write {file_name} into ZIP: {e}"))?;
        }

        let mut finished = zip_writer
            .finish()
            .map_err(|e| format!("Failed to finalize ZIP archive: {e}"))?;
        finished
            .flush()
            .map_err(|e| format!("Failed to flush ZIP archive: {e}"))?;
        drop(finished);

        let size_bytes = std::fs::metadata(&temp_path)
            .map_err(|e| format!("Failed to stat ZIP archive: {e}"))?
            .len();
        Ok(size_bytes)
    })();

    match write_res {
        Ok(size_bytes) => Ok((temp_path, format!("{folder_stem}.zip"), size_bytes)),
        Err(err) => {
            let _ = std::fs::remove_file(&temp_path);
            Err(err)
        }
    }
}
