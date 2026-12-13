use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::broadcast;
use uuid::Uuid;

use ytm_deck_core::innertube::InnerTubeClient;
use ytm_deck_core::models::{
    AppSettings, DownloadBatchSnapshot, DownloadToolsStatus, DownloadTrackInput, DraftPlaylist,
    ExistingLibraryPlaylistCheck, GoogleAuthStatus, JobEvent, PlaylistPrivacy, PublicSettingsView,
    PublishRequest, QuotaSnapshot, ResolveRequest, ResolvedTrackRow, RunHistoryEntry,
    StartDownloadRequest, TrackCandidate, YouTubePlaylistItemSummary, YouTubePlaylistSummary,
};
use ytm_deck_core::storage::{default_music_download_dir_fallback, now_epoch_secs, AppStorage};
use ytm_deck_core::youtube_api::{
    build_authorization_url, generate_pkce_pair, YouTubeApiClient,
};

mod download_tools;
mod downloader;
mod tray;
mod tunnel;
mod tunnel_config;
mod web_server;
mod window_behavior;

use download_tools::DownloadToolsManager;
use downloader::DownloadManager;
use tunnel::{TunnelBinaryInfo, TunnelManager};
use tunnel_config::{
    app_runtime_dir, load_tunnel_config, load_tunnel_token, save_tunnel_config, save_tunnel_token,
    PersistedTunnelConfig, TunnelMode, TunnelProtocol,
};
use web_server::{WebHostController, WebServerConfig, WebServerStatus};

#[derive(Debug, Clone)]
pub struct PendingOAuthSession {
    pub code_verifier: String,
    pub redirect_uri: String,
    pub created_at: i64,
}

pub struct JobChannel {
    pub tx: broadcast::Sender<JobEvent>,
    pub terminal: Option<JobEvent>,
}

pub struct AppState {
    pub storage: AppStorage,
    pub innertube: InnerTubeClient,
    pub youtube: YouTubeApiClient,
    pub tunnel: TunnelManager,
    pub download_tools: Arc<DownloadToolsManager>,
    pub downloader: Arc<DownloadManager>,
    pub web_host: WebHostController,
    pub jobs: Arc<Mutex<HashMap<String, JobChannel>>>,
    pub pending_oauth: Arc<Mutex<HashMap<String, PendingOAuthSession>>>,
    pub is_quitting: AtomicBool,
}

impl AppState {
    pub fn web_server_status(&self) -> WebServerStatus {
        let mut st = self.web_host.snapshot(self.tunnel.snapshot());
        let secrets = self.storage.load_secrets();
        st.has_plugin_access_token = !secrets.plugin_access_token.trim().is_empty();
        st
    }
}

pub(crate) fn mask_client_id(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let prefix: String = trimmed.chars().take(12).collect();
    let suffix: String = trimmed
        .chars()
        .rev()
        .take(10)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    Some(format!("{prefix}...{suffix}"))
}

pub(crate) fn build_public_settings_view(
    storage: &AppStorage,
    default_music_dir: &Path,
    mask_host_paths: bool,
) -> PublicSettingsView {
    let mut settings = storage.load_settings();
    settings.download_concurrency = settings.download_concurrency.clamp(1, 8);
    let resolved_download_base_dir = settings
        .download_base_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| default_music_dir.to_string_lossy().to_string());
    let has_cookies_file = settings
        .download_cookies_path
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if mask_host_paths {
        settings.download_cookies_path = None;
    }

    let secrets = storage.load_secrets();
    let cache = storage.load_match_cache();
    let has_navidrome_password = !secrets.navidrome_password.trim().is_empty();
    let navidrome_configured = settings
        .navidrome_url
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
        && settings
            .navidrome_username
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        && has_navidrome_password;
    let has_plugin_access_token = !secrets.plugin_access_token.trim().is_empty();

    if mask_host_paths {
        settings.download_base_dir = None;
        settings.download_cookies_path = None;
        settings.navidrome_url = None;
        settings.navidrome_username = None;
    }

    PublicSettingsView {
        settings,
        has_google_client_id: !secrets.google_client_id.trim().is_empty(),
        google_client_id_masked: mask_client_id(&secrets.google_client_id),
        has_google_client_secret: !secrets.google_client_secret.trim().is_empty(),
        match_cache_count: cache.entries.len(),
        resolved_download_base_dir: if mask_host_paths {
            String::new()
        } else {
            resolved_download_base_dir
        },
        default_download_base_dir: if mask_host_paths {
            String::new()
        } else {
            default_music_dir.to_string_lossy().to_string()
        },
        has_cookies_file,
        has_navidrome_password,
        navidrome_configured,
        has_plugin_access_token,
    }
}

pub(crate) fn apply_settings_update(
    storage: &AppStorage,
    default_music_dir: &Path,
    settings: Option<AppSettings>,
    google_client_id: Option<String>,
    google_client_secret: Option<String>,
    navidrome_password: Option<String>,
    clear_navidrome_password: bool,
    allow_host_paths: bool,
) -> PublicSettingsView {
    if let Some(mut s) = settings {
        s.download_concurrency = s.download_concurrency.clamp(1, 8);
        if !allow_host_paths {
            let existing = storage.load_settings();
            s.download_base_dir = existing.download_base_dir;
            s.download_cookies_path = existing.download_cookies_path;
            s.navidrome_url = existing.navidrome_url;
            s.navidrome_username = existing.navidrome_username;
        } else {
            s.download_base_dir = s
                .download_base_dir
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());
            s.download_cookies_path = s
                .download_cookies_path
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());
            s.navidrome_url = s
                .navidrome_url
                .map(|v| v.trim().trim_end_matches('/').to_string())
                .filter(|v| !v.is_empty());
            s.navidrome_username = s
                .navidrome_username
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());
        }
        let _ = storage.save_settings(&s);
    }
    let has_nav_pass_change = allow_host_paths
        && (clear_navidrome_password
            || navidrome_password
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty()));
    if google_client_id.is_some() || google_client_secret.is_some() || has_nav_pass_change {
        let mut secrets = storage.load_secrets();
        if let Some(cid) = google_client_id {
            let trimmed = cid.trim().to_string();
            if !trimmed.is_empty() {
                secrets.google_client_id = trimmed;
            }
        }
        if let Some(csec) = google_client_secret {
            let trimmed = csec.trim().to_string();
            if !trimmed.is_empty() {
                secrets.google_client_secret = trimmed;
            }
        }
        if allow_host_paths {
            if clear_navidrome_password {
                secrets.navidrome_password.clear();
            } else if let Some(np) = navidrome_password {
                if !np.trim().is_empty() {
                    secrets.navidrome_password = np;
                }
            }
        }
        let _ = storage.save_secrets(&secrets);
    }
    build_public_settings_view(storage, default_music_dir, !allow_host_paths)
}

pub(crate) fn playlist_items_to_download_inputs(
    items: Vec<YouTubePlaylistItemSummary>,
) -> Vec<DownloadTrackInput> {
    items
        .into_iter()
        .map(|item| {
            let cleaned_artist = item
                .channel_title
                .trim()
                .strip_suffix(" - Topic")
                .unwrap_or(item.channel_title.trim())
                .to_string();
            DownloadTrackInput {
                video_id: item.video_id,
                title: item.title,
                artist: cleaned_artist,
                album: None,
                duration_sec: None,
                thumbnail_url: item.thumbnail_url,
                category: None,
                music_video_type: None,
            }
        })
        .collect()
}

pub(crate) fn start_google_oauth_flow(
    state: &AppState,
    redirect_uri: &str,
) -> Result<String, String> {
    let secrets = state.storage.load_secrets();
    if secrets.google_client_id.trim().is_empty() || secrets.google_client_secret.trim().is_empty()
    {
        return Err(
            "Enter your Google Cloud OAuth Client ID and Secret in Settings first.".to_string(),
        );
    }

    let pkce = generate_pkce_pair();
    let oauth_state = Uuid::new_v4().to_string();
    let auth_url = build_authorization_url(
        secrets.google_client_id.trim(),
        redirect_uri,
        &oauth_state,
        &pkce.challenge,
    )
    .map_err(|e| e.to_string())?;

    let now = now_epoch_secs();
    let mut map = state.pending_oauth.lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, v| now - v.created_at < 600);
    map.insert(
        oauth_state,
        PendingOAuthSession {
            code_verifier: pkce.verifier,
            redirect_uri: redirect_uri.to_string(),
            created_at: now,
        },
    );

    Ok(auth_url)
}

pub(crate) async fn finish_google_oauth_callback(
    app: &AppHandle,
    state: &AppState,
    oauth_state: &str,
    code: &str,
) -> Result<String, String> {
    let pending = {
        let now = now_epoch_secs();
        let mut map = state.pending_oauth.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| now - v.created_at < 600);
        map.remove(oauth_state)
    }
    .ok_or_else(|| "OAuth state expired or invalid. Please try connecting again.".to_string())?;

    let mut secrets = state.storage.load_secrets();
    let tok = state
        .youtube
        .exchange_authorization_code(
            secrets.google_client_id.trim(),
            secrets.google_client_secret.trim(),
            code,
            &pending.redirect_uri,
            &pending.code_verifier,
        )
        .await
        .map_err(|e| format!("Token exchange failed: {e}"))?;

    let channel = state
        .youtube
        .get_authenticated_channel(&tok.access_token)
        .await
        .map_err(|e| format!("Failed loading YouTube channel profile: {e}"))?;

    secrets.google_access_token = tok.access_token;
    secrets.google_token_expires_at = Some(now_epoch_secs() + tok.expires_in);
    if let Some(rt) = tok.refresh_token {
        if !rt.trim().is_empty() {
            secrets.google_refresh_token = rt;
        }
    }
    secrets.google_needs_reconnect = false;
    secrets.google_last_error = None;
    secrets.google_channel = Some(channel.clone());
    state
        .storage
        .save_secrets(&secrets)
        .map_err(|e| format!("Failed saving Google tokens: {e}"))?;

    let status = ytm_deck_core::get_google_auth_status(&state.storage);
    let _ = app.emit("google-auth-updated", &status);
    Ok(channel.title)
}

pub(crate) fn disconnect_google(app: &AppHandle, state: &AppState) -> GoogleAuthStatus {
    let mut secrets = state.storage.load_secrets();
    secrets.google_access_token.clear();
    secrets.google_refresh_token.clear();
    secrets.google_token_expires_at = None;
    secrets.google_needs_reconnect = false;
    secrets.google_last_error = None;
    secrets.google_channel = None;
    let _ = state.storage.save_secrets(&secrets);
    let status = ytm_deck_core::get_google_auth_status(&state.storage);
    let _ = app.emit("google-auth-updated", &status);
    status
}

pub(crate) async fn fetch_my_playlists(
    state: &AppState,
) -> Result<Vec<YouTubePlaylistSummary>, String> {
    let token = ytm_deck_core::ensure_valid_access_token(&state.storage, &state.youtube)
        .await
        .map_err(|e| e.to_string())?;
    let (playlists, quota_used) = state
        .youtube
        .list_my_playlists(&token)
        .await
        .map_err(|e| e.to_string())?;
    state.storage.record_quota_units(quota_used);
    Ok(playlists)
}

pub(crate) async fn fetch_playlist_items(
    state: &AppState,
    playlist_id: &str,
) -> Result<Vec<YouTubePlaylistItemSummary>, String> {
    let token = ytm_deck_core::ensure_valid_access_token(&state.storage, &state.youtube)
        .await
        .map_err(|e| e.to_string())?;
    let (items, quota_used) = state
        .youtube
        .list_playlist_items(&token, playlist_id)
        .await
        .map_err(|e| e.to_string())?;
    state.storage.record_quota_units(quota_used);
    Ok(items)
}

fn register_job_channel(state: &AppState, job_id: &str) -> broadcast::Sender<JobEvent> {
    let (tx, _) = broadcast::channel(256);
    let mut jobs = state.jobs.lock().unwrap_or_else(|e| e.into_inner());
    jobs.insert(
        job_id.to_string(),
        JobChannel {
            tx: tx.clone(),
            terminal: None,
        },
    );
    tx
}

fn emit_terminal_job_event(
    app: &AppHandle,
    jobs: &Mutex<HashMap<String, JobChannel>>,
    tx: &broadcast::Sender<JobEvent>,
    job_id: &str,
    ev: JobEvent,
) {
    {
        let mut map = jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ch) = map.get_mut(job_id) {
            ch.terminal = Some(ev.clone());
        }
    }
    let _ = tx.send(ev.clone());
    let _ = app.emit("job-event", &ev);
}

fn cleanup_job_later(jobs: Arc<Mutex<HashMap<String, JobChannel>>>, job_id: String) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        jobs.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&job_id);
    });
}

pub(crate) fn spawn_resolve_job(app: AppHandle, req: ResolveRequest) -> String {
    let job_id = Uuid::new_v4().to_string();
    let state = app.state::<AppState>();
    let tx = register_job_channel(&state, &job_id);
    let jobs_ref = state.jobs.clone();
    let storage = state.storage.clone();
    let innertube = state.innertube.clone();
    let youtube = state.youtube.clone();
    let jid = job_id.clone();

    tauri::async_runtime::spawn(async move {
        let app_emit = app.clone();
        let tx_emit = tx.clone();
        let result = ytm_deck_core::resolve_tracklist_with_events(
            &jid,
            &req,
            &storage,
            &innertube,
            &youtube,
            move |ev| {
                let _ = tx_emit.send(ev.clone());
                let _ = app_emit.emit("job-event", &ev);
            },
        )
        .await;

        let complete_ev = JobEvent::Complete {
            job_id: jid.clone(),
            result: serde_json::to_value(&result).unwrap_or_default(),
        };
        emit_terminal_job_event(&app, &jobs_ref, &tx, &jid, complete_ev);
        cleanup_job_later(jobs_ref, jid);
    });

    job_id
}

pub(crate) fn spawn_publish_job(app: AppHandle, req: PublishRequest) -> String {
    let job_id = Uuid::new_v4().to_string();
    let state = app.state::<AppState>();
    let tx = register_job_channel(&state, &job_id);
    let jobs_ref = state.jobs.clone();
    let storage = state.storage.clone();
    let youtube = state.youtube.clone();
    let jid = job_id.clone();

    tauri::async_runtime::spawn(async move {
        let app_emit = app.clone();
        let tx_emit = tx.clone();
        match ytm_deck_core::publish_playlist_with_events(
            &jid,
            &req,
            &storage,
            &youtube,
            move |ev| {
                let _ = tx_emit.send(ev.clone());
                let _ = app_emit.emit("job-event", &ev);
            },
        )
        .await
        {
            Ok(result) => {
                let ev = JobEvent::Complete {
                    job_id: jid.clone(),
                    result: serde_json::to_value(&result).unwrap_or_default(),
                };
                emit_terminal_job_event(&app, &jobs_ref, &tx, &jid, ev);
            }
            Err(err) => {
                let ev = JobEvent::Error {
                    job_id: jid.clone(),
                    message: err.to_string(),
                };
                emit_terminal_job_event(&app, &jobs_ref, &tx, &jid, ev);
            }
        }
        cleanup_job_later(jobs_ref, jid);
    });

    job_id
}

pub(crate) fn spawn_resume_job(app: AppHandle, run_id: String) -> String {
    let job_id = Uuid::new_v4().to_string();
    let state = app.state::<AppState>();
    let tx = register_job_channel(&state, &job_id);
    let jobs_ref = state.jobs.clone();
    let storage = state.storage.clone();
    let youtube = state.youtube.clone();
    let jid = job_id.clone();

    tauri::async_runtime::spawn(async move {
        let app_emit = app.clone();
        let tx_emit = tx.clone();
        match ytm_deck_core::resume_publish_run(
            &jid,
            &run_id,
            &storage,
            &youtube,
            move |ev| {
                let _ = tx_emit.send(ev.clone());
                let _ = app_emit.emit("job-event", &ev);
            },
        )
        .await
        {
            Ok(result) => {
                let ev = JobEvent::Complete {
                    job_id: jid.clone(),
                    result: serde_json::to_value(&result).unwrap_or_default(),
                };
                emit_terminal_job_event(&app, &jobs_ref, &tx, &jid, ev);
            }
            Err(err) => {
                let ev = JobEvent::Error {
                    job_id: jid.clone(),
                    message: err.to_string(),
                };
                emit_terminal_job_event(&app, &jobs_ref, &tx, &jid, ev);
            }
        }
        cleanup_job_later(jobs_ref, jid);
    });

    job_id
}

#[tauri::command]
fn get_google_auth_status_cmd(state: tauri::State<'_, AppState>) -> GoogleAuthStatus {
    ytm_deck_core::get_google_auth_status(&state.storage)
}

#[tauri::command]
async fn start_google_oauth_cmd(app: AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    let port = state.web_host.current_port();
    web_server::ensure_loopback_oauth_listener(app.clone(), port).await?;
    let redirect_uri = format!("http://127.0.0.1:{port}/api/auth/google/callback");
    let auth_url = start_google_oauth_flow(&state, &redirect_uri)?;
    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|e| format!("Failed opening browser for Google sign-in: {e}"))?;
    Ok(auth_url)
}

#[tauri::command]
fn disconnect_google_cmd(app: AppHandle, state: tauri::State<'_, AppState>) -> GoogleAuthStatus {
    disconnect_google(&app, &state)
}

#[tauri::command]
fn start_resolve_job_cmd(app: AppHandle, request: ResolveRequest) -> String {
    spawn_resolve_job(app, request)
}

#[tauri::command]
async fn resolve_single_line_cmd(
    state: tauri::State<'_, AppState>,
    line_number: usize,
    raw_line: String,
    verify_auto_generated: bool,
) -> Result<ResolvedTrackRow, String> {
    Ok(ytm_deck_core::resolve_single_line(
        line_number,
        &raw_line,
        verify_auto_generated,
        &state.storage,
        &state.innertube,
        &state.youtube,
    )
    .await)
}

#[tauri::command]
async fn find_video_alternatives_cmd(
    state: tauri::State<'_, AppState>,
    raw_line: String,
) -> Result<Vec<TrackCandidate>, String> {
    Ok(ytm_deck_core::find_video_alternatives(&raw_line, &state.innertube).await)
}

#[tauri::command]
fn start_publish_job_cmd(app: AppHandle, request: PublishRequest) -> String {
    spawn_publish_job(app, request)
}

#[tauri::command]
fn start_resume_job_cmd(app: AppHandle, run_id: String) -> String {
    spawn_resume_job(app, run_id)
}

#[tauri::command]
async fn list_playlists_cmd(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<YouTubePlaylistSummary>, String> {
    fetch_my_playlists(&state).await
}

#[tauri::command]
async fn list_playlist_items_cmd(
    state: tauri::State<'_, AppState>,
    playlist_id: String,
) -> Result<Vec<YouTubePlaylistItemSummary>, String> {
    fetch_playlist_items(&state, &playlist_id).await
}

#[tauri::command]
fn list_drafts_cmd(state: tauri::State<'_, AppState>) -> Vec<DraftPlaylist> {
    state.storage.load_drafts()
}

#[tauri::command]
fn save_draft_cmd(
    state: tauri::State<'_, AppState>,
    id: Option<String>,
    name: String,
    description: String,
    privacy: PlaylistPrivacy,
    append_playlist_id: Option<String>,
    append_playlist_title: Option<String>,
    raw_lines: String,
    owner_username: Option<String>,
) -> Result<DraftPlaylist, String> {
    let draft = ytm_deck_core::build_new_draft(
        id,
        name,
        description,
        privacy,
        append_playlist_id,
        append_playlist_title,
        raw_lines,
        owner_username,
    );
    state
        .storage
        .upsert_draft(draft.clone())
        .map_err(|e| e.to_string())?;
    Ok(draft)
}

#[tauri::command]
fn delete_draft_cmd(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.storage.delete_draft(&id).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_history_cmd(state: tauri::State<'_, AppState>) -> Vec<RunHistoryEntry> {
    state.storage.load_history()
}

#[tauri::command]
fn delete_history_cmd(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    state.storage.delete_history(&id).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_quota_snapshot_cmd(state: tauri::State<'_, AppState>) -> QuotaSnapshot {
    state.storage.load_quota_snapshot()
}

#[tauri::command]
fn get_settings_cmd(state: tauri::State<'_, AppState>) -> PublicSettingsView {
    build_public_settings_view(
        &state.storage,
        &state.downloader.default_music_dir(),
        false,
    )
}

#[tauri::command]
fn save_settings_cmd(
    state: tauri::State<'_, AppState>,
    settings: Option<AppSettings>,
    google_client_id: Option<String>,
    google_client_secret: Option<String>,
    navidrome_password: Option<String>,
    clear_navidrome_password: Option<bool>,
) -> PublicSettingsView {
    apply_settings_update(
        &state.storage,
        &state.downloader.default_music_dir(),
        settings,
        google_client_id,
        google_client_secret,
        navidrome_password,
        clear_navidrome_password.unwrap_or(false),
        true,
    )
}

#[tauri::command]
async fn trigger_navidrome_scan_cmd(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let settings = state.storage.load_settings();
    let secrets = state.storage.load_secrets();
    let url = settings.navidrome_url.as_deref().unwrap_or("");
    let user = settings.navidrome_username.as_deref().unwrap_or("");
    match ytm_deck_core::navidrome::trigger_quick_scan(url, user, &secrets.navidrome_password).await
    {
        ytm_deck_core::navidrome::NavidromeScanOutcome::Triggered => {
            Ok("Navidrome quick scan started.".to_string())
        }
        ytm_deck_core::navidrome::NavidromeScanOutcome::NotConfigured => {
            Err("Enter Navidrome URL, admin username, and password first.".to_string())
        }
        ytm_deck_core::navidrome::NavidromeScanOutcome::Failed(err) => Err(err),
    }
}

#[tauri::command]
fn get_plugin_access_token_cmd(state: tauri::State<'_, AppState>) -> String {
    state.storage.load_secrets().plugin_access_token
}

#[tauri::command]
fn set_plugin_access_token_cmd(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    token: Option<String>,
) -> Result<WebServerStatus, String> {
    let mut secrets = state.storage.load_secrets();
    secrets.plugin_access_token = token.unwrap_or_default().trim().to_string();
    state
        .storage
        .save_secrets(&secrets)
        .map_err(|e| e.to_string())?;
    let status = state.web_server_status();
    let _ = app.emit("web-server-status-changed", &status);
    Ok(status)
}

#[tauri::command]
async fn get_download_tools_status_cmd(
    state: tauri::State<'_, AppState>,
) -> Result<DownloadToolsStatus, String> {
    Ok(state.download_tools.refresh_all_async().await)
}

#[tauri::command]
async fn install_download_tools_cmd(
    state: tauri::State<'_, AppState>,
    tool: Option<String>,
) -> Result<DownloadToolsStatus, String> {
    state
        .download_tools
        .install_or_update(tool.as_deref())
        .await
}

#[tauri::command]
async fn check_download_tools_updates_cmd(
    state: tauri::State<'_, AppState>,
    force: bool,
) -> Result<DownloadToolsStatus, String> {
    state.download_tools.check_updates(force).await
}

#[tauri::command]
async fn pick_download_folder_cmd(
    app: AppHandle,
    default_path: Option<String>,
) -> Result<Option<String>, String> {
    let mut dialog = app.dialog().file();
    if let Some(dir) = default_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let path = Path::new(dir);
        if path.is_dir() {
            dialog = dialog.set_directory(path);
        } else if let Some(parent) = path.parent() {
            if parent.is_dir() {
                dialog = dialog.set_directory(parent);
            }
        }
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    dialog.pick_folder(move |selected| {
        let _ = tx.send(selected.map(|fp| fp.to_string()));
    });
    rx.await
        .map_err(|_| "Folder dialog was closed unexpectedly.".to_string())
}

#[tauri::command]
async fn pick_cookies_file_cmd(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Cookies Text", &["txt"])
        .pick_file(move |selected| {
            let _ = tx.send(selected.map(|fp| fp.to_string()));
        });
    rx.await
        .map_err(|_| "File dialog was closed unexpectedly.".to_string())
}

const MAX_COOKIES_FILE_BYTES: usize = 2 * 1024 * 1024;
const COOKIES_FILENAME: &str = "youtube-cookies.txt";

pub(crate) fn validate_and_save_cookies_text(
    storage: &AppStorage,
    default_music_dir: &Path,
    raw_text: &str,
    mask_host_paths: bool,
) -> Result<PublicSettingsView, String> {
    if raw_text.len() > MAX_COOKIES_FILE_BYTES {
        return Err("Cookies file is too large (max 2 MB).".to_string());
    }

    let cleaned = raw_text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut has_youtube_cookie = false;
    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let is_http_only = line.starts_with("#HttpOnly_");
        if line.starts_with('#') && !is_http_only {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 7 {
            continue;
        }
        let domain = fields[0]
            .trim()
            .strip_prefix("#HttpOnly_")
            .unwrap_or(fields[0].trim())
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if domain == "youtube.com"
            || domain.ends_with(".youtube.com")
            || domain == "google.com"
            || domain.ends_with(".google.com")
        {
            has_youtube_cookie = true;
            break;
        }
    }

    if !has_youtube_cookie {
        return Err(
            "This doesn't look like a valid YouTube cookies.txt file. Make sure you exported cookies while signed in to music.youtube.com using Get cookies.txt LOCALLY."
                .to_string(),
        );
    }

    let final_text = if cleaned.lstrip_matches_netscape_header() {
        cleaned
    } else {
        format!("# Netscape HTTP Cookie File\n{cleaned}")
    };

    let dir = storage.dir();
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed creating app config directory: {e}"))?;
    let target_path = dir.join(COOKIES_FILENAME);
    let tmp_path = dir.join(format!("{COOKIES_FILENAME}.{}.tmp", Uuid::new_v4()));
    std::fs::write(&tmp_path, final_text.as_bytes())
        .map_err(|e| format!("Failed writing cookies file: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Failed setting cookies file permissions: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&tmp_path, &target_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed saving cookies file: {e}"));
    }

    let mut settings = storage.load_settings();
    settings.download_cookies_path = Some(target_path.to_string_lossy().to_string());
    storage
        .save_settings(&settings)
        .map_err(|e| format!("Failed saving settings: {e}"))?;

    Ok(build_public_settings_view(
        storage,
        default_music_dir,
        mask_host_paths,
    ))
}

trait NetscapeHeaderCheck {
    fn lstrip_matches_netscape_header(&self) -> bool;
}

impl NetscapeHeaderCheck for str {
    fn lstrip_matches_netscape_header(&self) -> bool {
        let trimmed = self.trim_start();
        trimmed.starts_with("# Netscape HTTP Cookie File")
            || trimmed.starts_with("# HTTP Cookie File")
    }
}

pub(crate) fn clear_saved_cookies(
    storage: &AppStorage,
    default_music_dir: &Path,
    mask_host_paths: bool,
) -> PublicSettingsView {
    let target_path = storage.dir().join(COOKIES_FILENAME);
    if target_path.is_file() {
        let _ = std::fs::remove_file(&target_path);
    }
    let mut settings = storage.load_settings();
    settings.download_cookies_path = None;
    let _ = storage.save_settings(&settings);
    build_public_settings_view(storage, default_music_dir, mask_host_paths)
}

#[tauri::command]
fn upload_cookies_text_cmd(
    app: AppHandle,
    content: String,
) -> Result<PublicSettingsView, String> {
    let state = app.state::<AppState>();
    validate_and_save_cookies_text(
        &state.storage,
        &state.downloader.default_music_dir(),
        &content,
        false,
    )
}

#[tauri::command]
fn clear_cookies_cmd(app: AppHandle) -> PublicSettingsView {
    let state = app.state::<AppState>();
    clear_saved_cookies(
        &state.storage,
        &state.downloader.default_music_dir(),
        false,
    )
}

#[tauri::command]
fn reveal_download_folder_cmd(app: AppHandle, path: String) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_dir() {
        return Err(format!("Folder does not exist yet: {}", p.display()));
    }
    app.opener()
        .open_path(p.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("Failed opening folder: {e}"))
}

#[tauri::command]
fn list_downloads_cmd(state: tauri::State<'_, AppState>) -> Vec<DownloadBatchSnapshot> {
    state.downloader.list_batches()
}

#[tauri::command]
fn check_existing_library_playlist_cmd(
    state: tauri::State<'_, AppState>,
    playlist_name: String,
    owner_username: Option<String>,
) -> Result<ExistingLibraryPlaylistCheck, String> {
    state
        .downloader
        .check_existing_playlist(&playlist_name, owner_username.as_deref())
}

#[tauri::command]
fn start_download_batch_cmd(
    state: tauri::State<'_, AppState>,
    request: StartDownloadRequest,
) -> Result<DownloadBatchSnapshot, String> {
    state.downloader.start_batch(request, false)
}

#[tauri::command]
async fn start_playlist_download_cmd(
    state: tauri::State<'_, AppState>,
    playlist_id: String,
    playlist_title: String,
    target_dir_override: Option<String>,
) -> Result<DownloadBatchSnapshot, String> {
    let items = fetch_playlist_items(&state, &playlist_id).await?;
    let tracks = playlist_items_to_download_inputs(items);
    let req = StartDownloadRequest {
        playlist_name: playlist_title,
        target_dir_override,
        append_mode: false,
        replace_existing: false,
        owner_username: None,
        default_category: None,
        tracks,
    };
    state.downloader.start_batch(req, false)
}

#[tauri::command]
fn cancel_download_batch_cmd(
    state: tauri::State<'_, AppState>,
    batch_id: String,
) -> Result<DownloadBatchSnapshot, String> {
    state.downloader.cancel_batch(&batch_id)
}

#[tauri::command]
fn retry_failed_downloads_cmd(
    state: tauri::State<'_, AppState>,
    batch_id: String,
) -> Result<DownloadBatchSnapshot, String> {
    state.downloader.retry_failed_batch(&batch_id, false)
}

#[tauri::command]
fn clear_finished_downloads_cmd(state: tauri::State<'_, AppState>) -> Vec<DownloadBatchSnapshot> {
    state.downloader.clear_finished(None)
}

#[tauri::command]
fn clear_match_cache_cmd(state: tauri::State<'_, AppState>) -> Result<(), String> {
    state.storage.clear_match_cache().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_web_server_status(state: tauri::State<'_, AppState>) -> WebServerStatus {
    state.web_server_status()
}

#[tauri::command]
async fn start_web_server_cmd(
    app: AppHandle,
    config: WebServerConfig,
) -> Result<WebServerStatus, String> {
    web_server::start_web_server(app, config).await
}

#[tauri::command]
async fn stop_web_server_cmd(app: AppHandle) -> Result<WebServerStatus, String> {
    web_server::stop_web_server(app).await
}

#[tauri::command]
fn get_tunnel_config_cmd(state: tauri::State<'_, AppState>) -> serde_json::Value {
    let cfg = load_tunnel_config();
    let has_token = !load_tunnel_token(&state.storage).trim().is_empty();
    serde_json::json!({
        "config": cfg,
        "hasToken": has_token,
    })
}

#[tauri::command]
async fn update_tunnel_config_cmd(
    app: AppHandle,
    mode: TunnelMode,
    protocol: TunnelProtocol,
    auto_start_tunnel: bool,
    public_tunnel_url: String,
    tunnel_token: Option<String>,
) -> Result<WebServerStatus, String> {
    let state = app.state::<AppState>();
    let cfg = PersistedTunnelConfig {
        mode,
        protocol,
        auto_start_tunnel,
        public_tunnel_url,
    };
    save_tunnel_config(&cfg);
    if let Some(tok) = tunnel_token {
        save_tunnel_token(&state.storage, &tok);
    }
    state.tunnel.set_mode_and_protocol(mode, protocol);
    let status = state.web_server_status();
    let _ = app.emit("web-server-status-changed", &status);
    tray::refresh_tray_menu(&app);
    Ok(status)
}

#[tauri::command]
async fn start_tunnel_cmd(app: AppHandle) -> Result<WebServerStatus, String> {
    let state = app.state::<AppState>();
    let cfg = load_tunnel_config();
    let port = state.web_host.current_port();
    let token = if cfg.mode == TunnelMode::ManagedToken {
        Some(load_tunnel_token(&state.storage))
    } else {
        None
    };
    state
        .tunnel
        .start(cfg.mode, cfg.protocol, port, token)
        .await?;
    let status = state.web_server_status();
    let _ = app.emit("web-server-status-changed", &status);
    tray::refresh_tray_menu(&app);
    Ok(status)
}

#[tauri::command]
async fn stop_tunnel_cmd(app: AppHandle) -> Result<WebServerStatus, String> {
    let state = app.state::<AppState>();
    state.tunnel.stop().await;
    let status = state.web_server_status();
    let _ = app.emit("web-server-status-changed", &status);
    tray::refresh_tray_menu(&app);
    Ok(status)
}

#[tauri::command]
async fn install_cloudflared_cmd(app: AppHandle) -> Result<TunnelBinaryInfo, String> {
    let state = app.state::<AppState>();
    let info = state.tunnel.install_or_update().await?;
    let _ = app.emit("web-server-status-changed", state.web_server_status());
    Ok(info)
}

#[tauri::command]
async fn check_cloudflared_update_cmd(
    app: AppHandle,
    force: bool,
) -> Result<TunnelBinaryInfo, String> {
    let state = app.state::<AppState>();
    let info = state.tunnel.check_latest_release(force).await?;
    let _ = app.emit("web-server-status-changed", state.web_server_status());
    Ok(info)
}

fn should_hide_to_tray_on_close(web_host_running: bool) -> bool {
    web_host_running
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let storage = AppStorage::default_location();
    let tunnel_cfg = load_tunnel_config();
    let bin_dir = app_runtime_dir().join("bin");
    let tunnel = TunnelManager::new(bin_dir.clone(), tunnel_cfg.mode, tunnel_cfg.protocol);
    let download_tools = Arc::new(DownloadToolsManager::new(bin_dir));
    let downloader = Arc::new(DownloadManager::new(
        storage.clone(),
        download_tools.clone(),
        default_music_download_dir_fallback(),
    ));

    let app_state = AppState {
        storage,
        innertube: InnerTubeClient::new(),
        youtube: YouTubeApiClient::new(),
        tunnel,
        download_tools,
        downloader,
        web_host: WebHostController::new(),
        jobs: Arc::new(Mutex::new(HashMap::new())),
        pending_oauth: Arc::new(Mutex::new(HashMap::new())),
        is_quitting: AtomicBool::new(false),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .setup(|app| {
            let app_handle = app.handle().clone();
            let state = app.state::<AppState>();

            if let Ok(audio_dir) = app.path().audio_dir() {
                state.downloader.set_default_music_dir(audio_dir.join("ytm-deck"));
            }

            let handle_for_tools = app_handle.clone();
            state.download_tools.set_on_change(move |status| {
                let _ = handle_for_tools.emit("download-tools-updated", &status);
            });

            let handle_for_dl = app_handle.clone();
            state.downloader.set_on_update(move |batch| {
                let _ = handle_for_dl.emit("download-updated", &batch);
            });

            let handle_for_change = app_handle.clone();
            state.tunnel.set_on_change(move || {
                let st = handle_for_change.state::<AppState>();
                let _ = handle_for_change.emit("web-server-status-changed", st.web_server_status());
                tray::refresh_tray_menu(&handle_for_change);
            });

            let handle_for_log = app_handle.clone();
            state.tunnel.set_on_log(move |level, msg| {
                let st = handle_for_log.state::<AppState>();
                st.web_host.push_log(level, msg);
            });

            tray::setup_tray(app)?;

            if let Some(win) = app.get_webview_window("main") {
                window_behavior::setup_main_window(&win);
                let win_app = app_handle.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        let st = win_app.state::<AppState>();
                        if !st.is_quitting.load(Ordering::SeqCst) {
                            api.prevent_close();
                            if should_hide_to_tray_on_close(st.web_host.is_running()) {
                                tray::hide_main_window(&win_app);
                            } else {
                                tray::quit_app_cleanly(win_app.clone());
                            }
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_google_auth_status_cmd,
            start_google_oauth_cmd,
            disconnect_google_cmd,
            start_resolve_job_cmd,
            resolve_single_line_cmd,
            find_video_alternatives_cmd,
            start_publish_job_cmd,
            start_resume_job_cmd,
            list_playlists_cmd,
            list_playlist_items_cmd,
            list_drafts_cmd,
            save_draft_cmd,
            delete_draft_cmd,
            list_history_cmd,
            delete_history_cmd,
            get_quota_snapshot_cmd,
            get_settings_cmd,
            save_settings_cmd,
            trigger_navidrome_scan_cmd,
            get_plugin_access_token_cmd,
            set_plugin_access_token_cmd,
            clear_match_cache_cmd,
            get_web_server_status,
            start_web_server_cmd,
            stop_web_server_cmd,
            get_tunnel_config_cmd,
            update_tunnel_config_cmd,
            start_tunnel_cmd,
            stop_tunnel_cmd,
            install_cloudflared_cmd,
            check_cloudflared_update_cmd,
            get_download_tools_status_cmd,
            install_download_tools_cmd,
            check_download_tools_updates_cmd,
            pick_download_folder_cmd,
            pick_cookies_file_cmd,
            upload_cookies_text_cmd,
            clear_cookies_cmd,
            reveal_download_folder_cmd,
            list_downloads_cmd,
            check_existing_library_playlist_cmd,
            start_download_batch_cmd,
            start_playlist_download_cmd,
            cancel_download_batch_cmd,
            retry_failed_downloads_cmd,
            clear_finished_downloads_cmd
        ])
        .build(tauri::generate_context!())
        .expect("error while building YTM-Deck tauri application");

    app.run(|app_handle, event| {
        match event {
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => {
                tray::show_main_window(app_handle);
            }
            RunEvent::Exit => {
                let st = app_handle.state::<AppState>();
                st.downloader.force_kill_all_sync();
                st.tunnel.force_kill_sync();
                web_server::shutdown_web_server_sync(app_handle);
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{clear_saved_cookies, should_hide_to_tray_on_close, validate_and_save_cookies_text};
    use std::path::PathBuf;
    use uuid::Uuid;
    use ytm_deck_core::storage::AppStorage;

    #[test]
    fn close_hides_to_tray_only_when_web_host_is_running() {
        assert!(should_hide_to_tray_on_close(true));
        assert!(!should_hide_to_tray_on_close(false));
    }

    #[test]
    fn validate_save_and_clear_cookies_text_works() {
        let dir = std::env::temp_dir().join(format!("ytm-deck-cookies-test-{}", Uuid::new_v4()));
        let storage = AppStorage::new(dir.clone());
        let music_dir = PathBuf::from("/tmp/music");

        let err = validate_and_save_cookies_text(&storage, &music_dir, "not a cookie file", true)
            .unwrap_err();
        assert!(err.contains("valid YouTube cookies.txt"));

        let sample = "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tHSID\tabcdef123\n";
        let view = validate_and_save_cookies_text(&storage, &music_dir, sample, true).unwrap();
        assert!(view.has_cookies_file);
        assert_eq!(view.settings.download_cookies_path, None);
        let saved_file = dir.join("youtube-cookies.txt");
        assert!(saved_file.is_file());
        let saved_contents = std::fs::read_to_string(&saved_file).unwrap();
        assert!(saved_contents.starts_with("# Netscape HTTP Cookie File\n"));
        assert!(saved_contents.contains("#HttpOnly_.youtube.com"));

        let cleared = clear_saved_cookies(&storage, &music_dir, true);
        assert!(!cleared.has_cookies_file);
        assert!(!saved_file.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
