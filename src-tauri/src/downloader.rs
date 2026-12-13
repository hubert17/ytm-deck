use crate::download_tools::{DownloadToolsManager, ResolvedToolPaths};
use chrono::Utc;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::AudioFile;
use lofty::ogg::OpusFile;
use lofty::tag::Accessor;
use rand::Rng;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::sync::{broadcast, watch, Semaphore};
use uuid::Uuid;
use ytm_deck_core::m3u::{
    ensure_dir_within_or_equal_base, format_playlist_name_with_owner,
    inspect_existing_library_playlist, load_library_index, m3u8_filename_for_playlist,
    normalize_rel_path, parse_existing_m3u8, plan_library_tracks,
    promote_track_from_uncategorized, resolve_confined_file_in_base, sanitize_owner_username,
    sanitize_path_component, save_library_index_atomic, sync_library_index_with_disk,
    write_m3u8_atomic, LibraryTrackEntry, M3uEntry,
};
use ytm_deck_core::models::{
    DownloadBatchSnapshot, DownloadBatchStatus, DownloadTrackInput, DownloadTrackState,
    DownloadTrackStatus, ExistingLibraryPlaylistCheck, MusicVideoType, StartDownloadRequest,
};
use ytm_deck_core::navidrome::{trigger_quick_scan, NavidromeScanOutcome};
use ytm_deck_core::parser::compute_track_dedup_key;
use ytm_deck_core::storage::AppStorage;

type DownloadUpdateCallback = Arc<dyn Fn(DownloadBatchSnapshot) + Send + Sync>;

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn find_active_batch_for_playlist<'a>(
    batches: &'a [DownloadBatchSnapshot],
    library_root: &Path,
    playlist_name: &str,
) -> Option<&'a DownloadBatchSnapshot> {
    let root_lower = library_root.to_string_lossy().to_ascii_lowercase();
    let name_lower = playlist_name.trim().to_ascii_lowercase();
    batches.iter().find(|b| {
        b.status.is_active()
            && b.target_dir.to_ascii_lowercase() == root_lower
            && b.playlist_name.trim().to_ascii_lowercase() == name_lower
    })
}

pub struct DownloadManager {
    storage: AppStorage,
    tools: Arc<DownloadToolsManager>,
    default_music_dir: Arc<Mutex<PathBuf>>,
    batches: Arc<Mutex<Vec<DownloadBatchSnapshot>>>,
    cancel_map: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    active_pids: Arc<Mutex<HashSet<u32>>>,
    library_lock: Arc<Mutex<()>>,
    in_flight_paths: Arc<Mutex<HashSet<String>>>,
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
            library_lock: Arc::new(Mutex::new(())),
            in_flight_paths: Arc::new(Mutex::new(HashSet::new())),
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
    ) -> Result<(String, PathBuf, PathBuf), (u16, String)> {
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

        let base_dir = self.resolved_base_dir();
        let target_dir = PathBuf::from(&batch.target_dir);
        ensure_dir_within_or_equal_base(&base_dir, &target_dir).map_err(|e| (400, e))?;

        let m3u8_path = batch
            .m3u8_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| target_dir.join(m3u8_filename_for_playlist(&batch.playlist_name)));

        if let Some(parent) = m3u8_path.parent() {
            ensure_dir_within_or_equal_base(&base_dir, parent).map_err(|e| (400, e))?;
        }
        if !m3u8_path.is_file() {
            return Err((
                404,
                "Playlist .m3u8 file no longer exists on disk".to_string(),
            ));
        }

        Ok((batch.playlist_name, m3u8_path, base_dir))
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
        let library_root = if confined_to_base {
            base_dir
        } else if let Some(override_dir) = req
            .target_dir_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            PathBuf::from(override_dir)
        } else {
            base_dir
        };

        if let Some(existing) = find_active_batch_for_playlist(
            &lock_unpoisoned(&self.batches),
            &library_root,
            &playlist_name,
        ) {
            return Ok(existing.clone());
        }

        let batch_id = Uuid::new_v4().to_string();
        let planned_m3u8_path = library_root
            .join(m3u8_filename_for_playlist(&playlist_name))
            .to_string_lossy()
            .to_string();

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
                category: t.category.clone(),
                promoted_from: None,
                music_video_type: t.music_video_type,
            })
            .collect();

        let batch = DownloadBatchSnapshot {
            id: batch_id.clone(),
            playlist_name,
            target_dir: library_root.to_string_lossy().to_string(),
            m3u8_path: Some(planned_m3u8_path),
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
            rate_limited: false,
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
            library_root,
            default_category: req.default_category,
            inputs: unique_tracks,
            storage: self.storage.clone(),
            tools: self.tools.clone(),
            batches: self.batches.clone(),
            cancel_map: self.cancel_map.clone(),
            active_pids: self.active_pids.clone(),
            library_lock: self.library_lock.clone(),
            in_flight_paths: self.in_flight_paths.clone(),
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

        let library_root = PathBuf::from(&existing.target_dir);
        if confined_to_base {
            ensure_dir_within_or_equal_base(&self.resolved_base_dir(), &library_root)?;
        }

        if find_active_batch_for_playlist(
            &lock_unpoisoned(&self.batches),
            &library_root,
            &existing.playlist_name,
        )
        .is_some()
        {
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
                category: tr.category.clone(),
                music_video_type: tr.music_video_type,
            })
            .collect();

        let mut reset_batch = existing.clone();
        reset_batch.status = DownloadBatchStatus::PreparingTools;
        reset_batch.finished_at = None;
        reset_batch.error = None;
        reset_batch.rate_limited = false;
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
            library_root,
            default_category: None,
            inputs,
            storage: self.storage.clone(),
            tools: self.tools.clone(),
            batches: self.batches.clone(),
            cancel_map: self.cancel_map.clone(),
            active_pids: self.active_pids.clone(),
            library_lock: self.library_lock.clone(),
            in_flight_paths: self.in_flight_paths.clone(),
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
    library_root: PathBuf,
    default_category: Option<String>,
    inputs: Vec<DownloadTrackInput>,
    storage: AppStorage,
    tools: Arc<DownloadToolsManager>,
    batches: Arc<Mutex<Vec<DownloadBatchSnapshot>>>,
    cancel_map: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    active_pids: Arc<Mutex<HashSet<u32>>>,
    library_lock: Arc<Mutex<()>>,
    in_flight_paths: Arc<Mutex<HashSet<String>>>,
    tx: broadcast::Sender<DownloadBatchSnapshot>,
    on_update: Arc<Mutex<Option<DownloadUpdateCallback>>>,
}

struct InFlightPathGuard {
    key: String,
    set: Arc<Mutex<HashSet<String>>>,
}

impl Drop for InFlightPathGuard {
    fn drop(&mut self) {
        lock_unpoisoned(&self.set).remove(&self.key);
    }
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

    if let Err(err) = tokio::fs::create_dir_all(&ctx.library_root).await {
        let msg = format!("Failed creating library folder: {err}");
        update_batch(&ctx, |b| {
            b.status = DownloadBatchStatus::Failed;
            b.finished_at = Some(Utc::now().to_rfc3339());
            b.error = Some(msg.clone());
            recompute_batch_counts(b);
        });
        persist_and_cleanup(&ctx).await;
        return;
    }

    let (planned, promoted_from_list) = {
        let _guard = lock_unpoisoned(&ctx.library_lock);
        let mut index = load_library_index(&ctx.library_root);
        let mut index_dirty = sync_library_index_with_disk(&ctx.library_root, &mut index);
        let mut planned = plan_library_tracks(
            &ctx.library_root,
            &ctx.inputs,
            ctx.default_category.as_deref(),
            &index,
        );
        let mut promoted_from_list: Vec<Option<String>> = vec![None; planned.len()];

        for (idx, plan) in planned.iter_mut().enumerate() {
            if let Some(old_rel) = plan.promote_from.clone() {
                if let Some(primary_id) = plan.matched_primary_id.as_deref() {
                    match promote_track_from_uncategorized(
                        &ctx.library_root,
                        &old_rel,
                        &plan.relative_path,
                        &plan.category,
                        primary_id,
                        &mut index,
                    ) {
                        Ok(_) => {
                            promoted_from_list[idx] = Some(old_rel);
                            index_dirty = true;
                        }
                        Err(_) => {
                            // Fall back gracefully to reusing existing Uncategorized path
                            plan.relative_path = old_rel.clone();
                            plan.category = "Uncategorized".to_string();
                            plan.stem = Path::new(&old_rel)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&plan.stem)
                                .to_string();
                            plan.promote_from = None;
                        }
                    }
                }
            }
            if let Some(primary_id) = plan.matched_primary_id.as_deref() {
                if primary_id != plan.video_id && !index.tracks.contains_key(&plan.video_id) {
                    index
                        .video_id_aliases
                        .insert(plan.video_id.clone(), primary_id.to_string());
                    index_dirty = true;
                }
            }
        }

        if index_dirty {
            let _ = save_library_index_atomic(&ctx.library_root, &index);
        }

        (planned, promoted_from_list)
    };

    update_batch(&ctx, |b| {
        b.status = DownloadBatchStatus::Running;
        for (idx, plan) in planned.iter().enumerate() {
            if let Some(tr) = b.tracks.get_mut(idx) {
                tr.filename = plan.relative_path.clone();
                tr.category = Some(plan.category.clone());
                tr.promoted_from = promoted_from_list.get(idx).cloned().flatten();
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
    let rate_limited_flag = Arc::new(AtomicBool::new(false));
    let first_launch = Arc::new(AtomicBool::new(true));
    let next_launch_at = Arc::new(tokio::sync::Mutex::new(Instant::now()));
    let mut handles = Vec::new();

    for (idx, plan) in planned.iter().enumerate() {
        let should_run = only_indices
            .as_ref()
            .is_none_or(|set| set.contains(&idx));
        if !should_run || plan.already_exists {
            continue;
        }

        let sem_ref = sem.clone();
        let rate_limited_ref = rate_limited_flag.clone();
        let first_launch_ref = first_launch.clone();
        let next_launch_ref = next_launch_at.clone();
        let tools_clone = tool_paths.clone();
        let cookies_clone = cookies_path.clone();
        let library_root = ctx.library_root.clone();
        let category_dir = plan.category.clone();
        let rel_path = plan.relative_path.clone();
        let video_id = plan.video_id.clone();
        let stem = plan.stem.clone();
        let input_track = ctx.inputs.get(idx).cloned();
        let in_flight_paths = ctx.in_flight_paths.clone();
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

            if rate_limited_ref.load(Ordering::SeqCst) {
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
                        tr.error = Some(
                            "Paused: YouTube rate limit reached. Change cookie or wait, then click Retry Failed."
                                .to_string(),
                        );
                    },
                );
                return;
            }

            let in_flight_key = rel_path.to_ascii_lowercase();
            let _flight_guard = loop {
                {
                    let mut set = lock_unpoisoned(&in_flight_paths);
                    if set.insert(in_flight_key.clone()) {
                        break InFlightPathGuard {
                            key: in_flight_key.clone(),
                            set: in_flight_paths.clone(),
                        };
                    }
                }
                tokio::select! {
                    _ = rx_cancel.changed() => {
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
                    _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                }
            };

            let target_dir = library_root.join(&category_dir);
            if let Err(err) = tokio::fs::create_dir_all(&target_dir).await {
                update_track_in_batch(
                    &batches_ref,
                    &tx,
                    &on_update,
                    &batch_id,
                    idx,
                    |tr| {
                        tr.status = DownloadTrackStatus::Failed;
                        tr.error = Some(format!("Failed creating category folder: {err}"));
                    },
                );
                return;
            }

            if target_dir.join(format!("{stem}.opus")).is_file() {
                update_track_in_batch(
                    &batches_ref,
                    &tx,
                    &on_update,
                    &batch_id,
                    idx,
                    |tr| {
                        tr.status = DownloadTrackStatus::SkippedExisting;
                        tr.percent = 100.0;
                        tr.speed = None;
                        tr.eta = None;
                        tr.error = None;
                    },
                );
                return;
            }

            if !first_launch_ref.swap(false, Ordering::SeqCst) {
                let wait_dur = {
                    let mut guard = next_launch_ref.lock().await;
                    let now = Instant::now();
                    let wait = guard.saturating_duration_since(now);
                    let jitter_ms = rand::thread_rng().gen_range(2000..=4000);
                    *guard = now.max(*guard) + Duration::from_millis(jitter_ms);
                    wait
                };
                if !wait_dur.is_zero() {
                    tokio::select! {
                        _ = rx_cancel.changed() => {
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
                        _ = tokio::time::sleep(wait_dur) => {}
                    }
                }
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
                if rate_limited_ref.load(Ordering::SeqCst) {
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
                            tr.error = Some(
                                "Paused: YouTube rate limit reached. Change cookie or wait, then click Retry Failed."
                                    .to_string(),
                            );
                        },
                    );
                    return;
                }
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
                    if let Some(ref tr_in) = input_track {
                        if tr_in
                            .music_video_type
                            .is_some_and(|m| m != MusicVideoType::Atv)
                        {
                            let opus_path = target_dir.join(format!("{stem}.opus"));
                            normalize_non_atv_opus_metadata(
                                &opus_path,
                                &tr_in.artist,
                                &tr_in.title,
                            )
                            .await;
                        }
                    }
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
                    let hit_rate_limit = is_youtube_rate_limit_error(&err_msg);
                    if hit_rate_limit {
                        rate_limited_ref.store(true, Ordering::SeqCst);
                    }
                    let mut list = lock_unpoisoned(&batches_ref);
                    if let Some(batch) = list.iter_mut().find(|b| b.id == batch_id) {
                        if let Some(tr) = batch.tracks.get_mut(idx) {
                            tr.status = DownloadTrackStatus::Failed;
                            tr.speed = None;
                            tr.eta = None;
                            tr.error = Some(err_msg);
                        }
                        if hit_rate_limit {
                            batch.rate_limited = true;
                            batch.error = Some(
                                "YouTube rate limit reached. Switch to a fresh YouTube cookie or wait ~30–60 min, then retry failed tracks."
                                    .to_string(),
                            );
                        }
                        recompute_batch_counts(batch);
                        let cloned = batch.clone();
                        drop(list);
                        emit_snapshot(&tx, &on_update, &cloned);
                    }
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

    let m3u8_path = {
        let _guard = lock_unpoisoned(&ctx.library_lock);
        let mut index = load_library_index(&ctx.library_root);
        let mut m3u_entries = Vec::new();

        for tr in &snapshot.tracks {
            if tr.status.is_terminal_success() && !tr.filename.is_empty() {
                let rel_path = normalize_rel_path(&tr.filename);
                if let Ok(full_path) = resolve_confined_file_in_base(&ctx.library_root, &rel_path) {
                    if full_path.is_file() {
                        let cat = tr.category.clone().unwrap_or_else(|| {
                            Path::new(&rel_path)
                                .parent()
                                .map(|p| normalize_rel_path(&p.to_string_lossy()))
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "Uncategorized".to_string())
                        });
                        let dedup_key = compute_track_dedup_key(&tr.artist, &tr.title);
                        let primary_key = index
                            .video_id_aliases
                            .get(&tr.video_id)
                            .cloned()
                            .unwrap_or_else(|| tr.video_id.clone());

                        // Avoid creating duplicate entries if indexed under a disk: key
                        let existing_by_path = index
                            .tracks
                            .iter()
                            .find(|(_, e)| {
                                normalize_rel_path(&e.relative_path)
                                    .eq_ignore_ascii_case(&rel_path)
                            })
                            .map(|(k, _)| k.clone());

                        let target_key = if index.tracks.contains_key(&primary_key) {
                            primary_key
                        } else if let Some(disk_key) = existing_by_path {
                            if disk_key.starts_with("disk:") {
                                index.tracks.remove(&disk_key);
                                tr.video_id.clone()
                            } else {
                                if disk_key != tr.video_id {
                                    index
                                        .video_id_aliases
                                        .insert(tr.video_id.clone(), disk_key.clone());
                                }
                                disk_key
                            }
                        } else {
                            tr.video_id.clone()
                        };

                        index.tracks.insert(
                            target_key,
                            LibraryTrackEntry {
                                relative_path: rel_path.clone(),
                                category: cat,
                                title: tr.title.clone(),
                                artist: tr.artist.clone(),
                                album: tr.album.clone(),
                                duration_sec: tr.duration_sec,
                                dedup_key,
                            },
                        );

                        m3u_entries.push(M3uEntry {
                            filename: rel_path,
                            title: tr.title.clone(),
                            artist: tr.artist.clone(),
                            duration_sec: tr.duration_sec,
                        });
                    }
                }
            }
        }

        let _ = save_library_index_atomic(&ctx.library_root, &index);

        if !m3u_entries.is_empty() {
            write_m3u8_atomic(
                &ctx.library_root,
                &snapshot.playlist_name,
                &m3u_entries,
                snapshot.append_mode,
            )
            .ok()
            .map(|p| p.to_string_lossy().to_string())
        } else {
            None
        }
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

pub(crate) fn rewrite_non_atv_opus_metadata_sync(
    opus_path: &Path,
    clean_artist: &str,
    clean_title: &str,
) -> Result<(), String> {
    if !opus_path.is_file() {
        return Ok(());
    }
    let artist = clean_artist.trim();
    let title = clean_title.trim();
    if artist.is_empty() || title.is_empty() {
        return Ok(());
    }

    let mut file = std::fs::File::open(opus_path)
        .map_err(|e| format!("Failed to open Opus file for metadata read: {e}"))?;
    let mut opus = OpusFile::read_from(&mut file, ParseOptions::new().read_properties(false))
        .map_err(|e| format!("Failed to parse Opus VorbisComments: {e}"))?;
    drop(file);

    let tag = opus.vorbis_comments_mut();
    tag.set_title(title.to_string());
    tag.set_artist(artist.to_string());
    let _ = tag.remove("ALBUMARTIST").count();
    let _ = tag.remove("ALBUM_ARTIST").count();
    let _ = tag.remove("ALBUM").count();
    tag.insert("ALBUMARTIST".to_string(), artist.to_string());

    opus.save_to_path(opus_path, WriteOptions::default())
        .map_err(|e| format!("Failed to save Opus VorbisComments: {e}"))
}

async fn normalize_non_atv_opus_metadata(
    opus_path: &Path,
    clean_artist: &str,
    clean_title: &str,
) {
    let path = opus_path.to_path_buf();
    let artist = clean_artist.to_string();
    let title = clean_title.to_string();
    let _ = tokio::task::spawn_blocking(move || {
        rewrite_non_atv_opus_metadata_sync(&path, &artist, &title)
    })
    .await;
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
        "2".to_string(),
        "--sleep-requests".to_string(),
        "0.75".to_string(),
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

pub(crate) fn is_youtube_rate_limit_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("rate-limited by youtube")
        || lower.contains("this content isn't available, try again later")
        || lower.contains("too many requests")
        || lower.contains("http error 429")
        || lower.contains("sign in to confirm you're not a bot")
        || lower.contains("sign in to confirm you\u{2019}re not a bot")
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
        assert!(args.windows(2).any(|w| w == ["-N", "2"]));
        assert!(args.windows(2).any(|w| w == ["--sleep-requests", "0.75"]));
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
            rate_limited: false,
        };

        let finished = vec![
            make_batch("b1", "/music/Mix (@hubert17)", DownloadBatchStatus::Completed),
            make_batch("b2", "/music/Mix (@hubert17)", DownloadBatchStatus::Canceled),
        ];
        assert!(find_active_batch_for_playlist(&finished, Path::new("/music/Mix (@hubert17)"), "Mix (@hubert17)").is_none());

        let active = vec![
            make_batch("b1", "/music/Mix (@hubert17)", DownloadBatchStatus::Completed),
            make_batch("b3", "/music/mix (@hubert17)", DownloadBatchStatus::Running),
        ];
        let hit = find_active_batch_for_playlist(&active, Path::new("/music/Mix (@hubert17)"), "Mix (@hubert17)").unwrap();
        assert_eq!(hit.id, "b3");

        // Two distinct playlists on the same library root should NOT collide
        let root_batches = vec![make_batch("b4", "/music", DownloadBatchStatus::Running)];
        assert!(find_active_batch_for_playlist(&root_batches, Path::new("/music"), "Other (@hubert17)").is_none());
    }

    #[test]
    fn build_playlist_zip_wraps_referenced_tracks_only_and_rewrites_m3u8() {
        let base = std::env::temp_dir().join(format!("ytm-deck-zip-test-{}", Uuid::new_v4()));
        let cat_dir = base.join("1980s/Silver_slow");
        let other_dir = base.join("1990s/Bronze_upbeat");
        std::fs::create_dir_all(&cat_dir).unwrap();
        std::fs::create_dir_all(&other_dir).unwrap();

        std::fs::write(cat_dir.join("01 - Track.opus"), b"fake-opus-bytes").unwrap();
        std::fs::write(other_dir.join("Unrelated - Song.opus"), b"other").unwrap();
        let m3u_path = base.join("My Mix.m3u8");
        std::fs::write(
            &m3u_path,
            b"#EXTM3U\n#PLAYLIST:My Mix\n#EXTINF:210,Artist - Track\n1980s/Silver_slow/01 - Track.opus\n",
        )
        .unwrap();
        std::fs::write(base.join(".ytm-deck-library.json"), b"{}").unwrap();

        let (zip_path, zip_filename, size_bytes) =
            build_playlist_zip_to_temp_file("My Mix", &m3u_path, &base).unwrap();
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
            let txt = String::from_utf8(buf).unwrap();
            assert!(txt.contains("01 - Track.opus"));
            assert!(!txt.contains("1980s/Silver_slow/"));
        }

        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn build_playlist_zip_errors_when_no_eligible_files() {
        let base = std::env::temp_dir().join(format!("ytm-deck-zip-empty-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let m3u_path = base.join("Empty Mix.m3u8");
        std::fs::write(&m3u_path, b"#EXTM3U\n").unwrap();

        let err = build_playlist_zip_to_temp_file("Empty Mix", &m3u_path, &base).unwrap_err();
        assert!(err.contains("No downloadable files"));

        let _ = std::fs::remove_dir_all(&base);
    }

    fn build_minimal_ogg_page(
        serial: u32,
        seq: u32,
        header_type: u8,
        granule: u64,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut segments = Vec::new();
        let mut remaining = payload.len();
        while remaining >= 255 {
            segments.push(255u8);
            remaining -= 255;
        }
        segments.push(remaining as u8);

        let mut page = Vec::with_capacity(27 + segments.len() + payload.len());
        page.extend_from_slice(b"OggS");
        page.push(0); // version
        page.push(header_type);
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&serial.to_le_bytes());
        page.extend_from_slice(&seq.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes()); // CRC placeholder
        page.push(segments.len() as u8);
        page.extend_from_slice(&segments);
        page.extend_from_slice(payload);

        // Ogg CRC32 (poly 0x04C11DB7, MSB-first, init 0, no final xor)
        let mut crc: u32 = 0;
        for &b in &page {
            crc ^= (b as u32) << 24;
            for _ in 0..8 {
                if (crc & 0x8000_0000) != 0 {
                    crc = (crc << 1) ^ 0x04C1_1DB7;
                } else {
                    crc <<= 1;
                }
            }
        }
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        page
    }

    #[test]
    fn rewrite_non_atv_opus_metadata_cleans_tags_and_preserves_cover_art() {
        use lofty::ogg::{OggPictureStorage, OpusFile};
        use lofty::picture::{MimeType, Picture, PictureInformation, PictureType};

        let temp_path = std::env::temp_dir().join(format!("ytm-deck-opus-meta-{}.opus", Uuid::new_v4()));

        // Minimal valid 3-page Ogg/Opus stream (OpusHead, OpusTags, 1 silence packet)
        let mut opus_head = Vec::new();
        opus_head.extend_from_slice(b"OpusHead");
        opus_head.push(1); // version
        opus_head.push(2); // channels
        opus_head.extend_from_slice(&312u16.to_le_bytes()); // pre-skip
        opus_head.extend_from_slice(&48000u32.to_le_bytes()); // sample rate
        opus_head.extend_from_slice(&0i16.to_le_bytes()); // output gain
        opus_head.push(0); // mapping family

        let mut opus_tags = Vec::new();
        opus_tags.extend_from_slice(b"OpusTags");
        opus_tags.extend_from_slice(&4u32.to_le_bytes());
        opus_tags.extend_from_slice(b"test");
        opus_tags.extend_from_slice(&0u32.to_le_bytes());

        let mut stream = Vec::new();
        stream.extend_from_slice(&build_minimal_ogg_page(1, 0, 0x02, 0, &opus_head));
        stream.extend_from_slice(&build_minimal_ogg_page(1, 1, 0x00, 0, &opus_tags));
        stream.extend_from_slice(&build_minimal_ogg_page(1, 2, 0x04, 960, &[0xF8, 0xFF, 0xFE]));
        std::fs::write(&temp_path, &stream).unwrap();

        let cover_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0xFF, 0xD9];
        {
            let mut f = std::fs::File::open(&temp_path).unwrap();
            let mut opus = OpusFile::read_from(&mut f, ParseOptions::new().read_properties(false)).unwrap();
            drop(f);
            let vc = opus.vorbis_comments_mut();
            vc.set_title("Side A - Forevermore (Lyrics)".to_string());
            vc.set_artist("Pinoy Hits".to_string());
            vc.set_album("YouTube Junk".to_string());
            vc.insert("ALBUM_ARTIST".to_string(), "Pinoy Hits".to_string());
            let pic = Picture::unchecked(cover_bytes.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Jpeg)
                .build();
            let _ = vc.insert_picture(pic, Some(PictureInformation::default()));
            opus.save_to_path(&temp_path, WriteOptions::default()).unwrap();
        }

        rewrite_non_atv_opus_metadata_sync(&temp_path, "Side A", "Forevermore (Acoustic)").unwrap();

        {
            let mut f = std::fs::File::open(&temp_path).unwrap();
            let opus = OpusFile::read_from(&mut f, ParseOptions::new().read_properties(false)).unwrap();
            let vc = opus.vorbis_comments();
            assert_eq!(vc.title().as_deref(), Some("Forevermore (Acoustic)"));
            assert_eq!(vc.artist().as_deref(), Some("Side A"));
            assert_eq!(vc.get("ALBUMARTIST"), Some("Side A"));
            assert_eq!(vc.get("ALBUM_ARTIST"), None);
            assert_eq!(vc.album(), None);
            assert_eq!(vc.pictures().len(), 1);
            assert_eq!(vc.pictures()[0].0.data(), cover_bytes.as_slice());
        }

        let _ = std::fs::remove_file(&temp_path);
    }

    #[test]
    fn youtube_rate_limit_error_detector_matches_ytdlp_rate_limit_messages() {
        assert!(is_youtube_rate_limit_error(
            "ERROR: [youtube] 4Nzl61nNZ_g: This content isn't available, try again later. The current session has been rate-limited by YouTube for up to an hour."
        ));
        assert!(is_youtube_rate_limit_error("HTTP Error 429: Too Many Requests"));
        assert!(is_youtube_rate_limit_error("Sign in to confirm you're not a bot"));
        assert!(!is_youtube_rate_limit_error("ERROR: Video unavailable. This video has been removed by the uploader"));
    }
}

fn disambiguate_zip_basename(raw_name: &str, used_lower: &mut HashSet<String>) -> String {
    let sanitized = sanitize_path_component(raw_name, 180);
    if used_lower.insert(sanitized.to_ascii_lowercase()) {
        return sanitized;
    }
    let path = Path::new(&sanitized);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("track");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("opus");
    for n in 2u32..=999 {
        let cand = format!("{stem} ({n}).{ext}");
        if used_lower.insert(cand.to_ascii_lowercase()) {
            return cand;
        }
    }
    format!("{stem} ({}).{ext}", Uuid::new_v4())
}

/// Package all `.opus` files referenced by `m3u8_path` (confined inside `base_dir`) plus a
/// self-contained flat `<playlist>.m3u8` under `<playlist>/` inside a STORE-mode ZIP file.
pub fn build_playlist_zip_to_temp_file(
    playlist_name: &str,
    m3u8_path: &Path,
    base_dir: &Path,
) -> Result<(PathBuf, String, u64), String> {
    use std::io::Write;

    let sanitized = sanitize_path_component(playlist_name, 100);
    let folder_stem = if sanitized == "_" {
        "Playlist".to_string()
    } else {
        sanitized
    };

    let m3u_raw = std::fs::read_to_string(m3u8_path)
        .map_err(|e| format!("Failed reading playlist .m3u8: {e}"))?;
    let m3u_dir = m3u8_path
        .parent()
        .ok_or_else(|| "Invalid playlist .m3u8 parent directory".to_string())?;
    let parsed_entries = parse_existing_m3u8(&m3u_raw);

    let mut used_basenames: HashSet<String> = HashSet::new();
    let mut files: Vec<(String, PathBuf, M3uEntry)> = Vec::new();

    for entry in parsed_entries {
        let rel = normalize_rel_path(&entry.filename);
        if rel.is_empty() {
            continue;
        }
        let Ok(resolved_abs) = resolve_confined_file_in_base(m3u_dir, &rel) else {
            continue;
        };
        if ensure_dir_within_or_equal_base(base_dir, resolved_abs.parent().unwrap_or(base_dir)).is_err() {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&resolved_abs) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let raw_basename = resolved_abs
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("track.opus");
        if raw_basename.starts_with('.') {
            continue;
        }
        let zip_basename = disambiguate_zip_basename(raw_basename, &mut used_basenames);
        files.push((
            zip_basename.clone(),
            resolved_abs,
            M3uEntry {
                filename: zip_basename,
                title: entry.title,
                artist: entry.artist,
                duration_sec: entry.duration_sec,
            },
        ));
    }

    if files.is_empty() {
        return Err("No downloadable files found for playlist".to_string());
    }

    let mut flat_m3u = String::from("#EXTM3U\n");
    let clean_playlist = playlist_name.replace(['\r', '\n'], " ").trim().to_string();
    if !clean_playlist.is_empty() {
        flat_m3u.push_str(&format!("#PLAYLIST:{clean_playlist}\n"));
    }
    for (_, _, e) in &files {
        let dur = e.duration_sec.map(|d| d as i64).unwrap_or(-1);
        let label = if e.artist.trim().is_empty() {
            e.title.trim().to_string()
        } else if e.title.trim().is_empty() {
            e.artist.trim().to_string()
        } else {
            format!("{} - {}", e.artist.trim(), e.title.trim())
        };
        flat_m3u.push_str(&format!("#EXTINF:{dur},{label}\n{}\n", e.filename));
    }

    let temp_path = std::env::temp_dir().join(format!("ytm-deck-archive-{}.zip", Uuid::new_v4()));

    let write_res: Result<u64, String> = (|| {
        let file = std::fs::File::create(&temp_path)
            .map_err(|e| format!("Failed to create temporary ZIP file: {e}"))?;
        let mut zip_writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        for (zip_basename, file_path, _) in &files {
            let entry_name = format!("{folder_stem}/{zip_basename}");
            zip_writer
                .start_file(&entry_name, options)
                .map_err(|e| format!("Failed to add ZIP entry {entry_name}: {e}"))?;
            let mut src = std::fs::File::open(file_path)
                .map_err(|e| format!("Failed to read {zip_basename}: {e}"))?;
            std::io::copy(&mut src, &mut zip_writer)
                .map_err(|e| format!("Failed to write {zip_basename} into ZIP: {e}"))?;
        }

        let m3u_entry_name = format!("{folder_stem}/{}.m3u8", folder_stem);
        zip_writer
            .start_file(&m3u_entry_name, options)
            .map_err(|e| format!("Failed to add ZIP playlist {m3u_entry_name}: {e}"))?;
        zip_writer
            .write_all(flat_m3u.as_bytes())
            .map_err(|e| format!("Failed to write ZIP playlist {m3u_entry_name}: {e}"))?;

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
