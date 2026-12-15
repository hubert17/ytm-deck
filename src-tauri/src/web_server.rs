use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::env;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::ReceiverStream;

use crate::tunnel::TunnelRuntimeSnapshot;
use crate::tunnel_config::{load_tunnel_config, load_tunnel_token, TunnelMode};
use crate::{
    finish_google_oauth_callback, start_google_oauth_flow, spawn_publish_job,
    spawn_resolve_job, spawn_resume_job, AppState,
};
use ytm_deck_core::models::{
    AppSettings, AppendDownloadTracksRequest, DraftPlaylist, PlaylistPrivacy, PublishRequest,
    ResolveRequest, StartDownloadRequest,
};
use ytm_deck_core::{find_video_alternatives, resolve_single_line};

pub(crate) const DEFAULT_WEB_PORT: u16 = 48220;
const SESSION_COOKIE_NAME: &str = "ytmdeck_session";
const SESSION_IDLE_TTL: Duration = Duration::from_secs(90 * 60);
const AUTH_WINDOW: Duration = Duration::from_secs(5 * 60);
const MAX_AUTH_FAILURES: usize = 10;
const MAX_LOG_ENTRIES: usize = 200;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebServerConfig {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_bind_mode")]
    pub bind_mode: String, // "localhost" | "lan"
    #[serde(default = "default_true")]
    pub require_passcode: bool,
    #[serde(default)]
    pub passcode: Option<String>,
    #[serde(default)]
    pub external_url: Option<String>,
}

fn default_port() -> u16 {
    DEFAULT_WEB_PORT
}
fn default_bind_mode() -> String {
    "localhost".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for WebServerConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_WEB_PORT,
            bind_mode: "localhost".to_string(),
            require_passcode: true,
            passcode: None,
            external_url: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebLogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebServerStatus {
    pub running: bool,
    pub port: u16,
    pub bind_mode: String,
    pub require_passcode: bool,
    pub passcode: String,
    pub local_url: Option<String>,
    pub lan_url: Option<String>,
    pub external_url: Option<String>,
    pub effective_tunnel_url: Option<String>,
    pub active_sessions: usize,
    pub has_plugin_access_token: bool,
    pub tunnel: TunnelRuntimeSnapshot,
    pub last_error: Option<String>,
    pub logs: Vec<WebLogEntry>,
}

#[derive(Clone, Debug)]
struct SessionRecord {
    last_seen: Instant,
}

#[derive(Clone, Debug)]
struct AuthFailureRecord {
    count: usize,
    window_start: Instant,
}

struct RunningServer {
    shutdown_tx: oneshot::Sender<()>,
    join_handle: tokio::task::JoinHandle<()>,
}

struct OAuthListenerHandle {
    port: u16,
    shutdown_tx: oneshot::Sender<()>,
    join_handle: tokio::task::JoinHandle<()>,
}

pub struct WebHostController {
    config: Mutex<WebServerConfig>,
    running: AtomicBool,
    generation: AtomicU64,
    active_port: Mutex<u16>,
    active_passcode: Mutex<String>,
    last_error: Mutex<Option<String>>,
    sessions: Mutex<HashMap<String, SessionRecord>>,
    auth_failures: Mutex<HashMap<IpAddr, AuthFailureRecord>>,
    logs: Mutex<VecDeque<WebLogEntry>>,
    server_handle: tokio::sync::Mutex<Option<RunningServer>>,
    oauth_listener: tokio::sync::Mutex<Option<OAuthListenerHandle>>,
}

impl Default for WebHostController {
    fn default() -> Self {
        Self::new()
    }
}

impl WebHostController {
    pub fn new() -> Self {
        Self {
            config: Mutex::new(WebServerConfig::default()),
            running: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            active_port: Mutex::new(DEFAULT_WEB_PORT),
            active_passcode: Mutex::new(generate_passcode()),
            last_error: Mutex::new(None),
            sessions: Mutex::new(HashMap::new()),
            auth_failures: Mutex::new(HashMap::new()),
            logs: Mutex::new(VecDeque::with_capacity(MAX_LOG_ENTRIES)),
            server_handle: tokio::sync::Mutex::new(None),
            oauth_listener: tokio::sync::Mutex::new(None),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn last_config(&self) -> WebServerConfig {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn current_port(&self) -> u16 {
        *self.active_port.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push_log(&self, level: &str, message: impl Into<String>) {
        let mut logs = self.logs.lock().unwrap_or_else(|e| e.into_inner());
        if logs.len() >= MAX_LOG_ENTRIES {
            logs.pop_front();
        }
        logs.push_back(WebLogEntry {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: message.into(),
        });
    }

    pub fn snapshot(&self, tunnel: TunnelRuntimeSnapshot) -> WebServerStatus {
        let cfg = self.last_config();
        let running = self.is_running();
        let port = self.current_port();
        let passcode = self
            .active_passcode
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let local_url = if running {
            Some(format!("http://127.0.0.1:{port}"))
        } else {
            None
        };
        let lan_url = if running && cfg.bind_mode == "lan" {
            detect_lan_ip().map(|ip| format!("http://{ip}:{port}"))
        } else {
            None
        };

        let effective_tunnel_url = match tunnel.mode {
            TunnelMode::QuickTunnel => tunnel.active_url.clone(),
            TunnelMode::ManagedToken => tunnel
                .active_url
                .clone()
                .or_else(|| {
                    let tunnel_cfg = load_tunnel_config();
                    let trimmed = tunnel_cfg.public_tunnel_url.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                }),
            TunnelMode::External => cfg
                .external_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
        };

        let now = Instant::now();
        let active_sessions = {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.retain(|_, rec| now.duration_since(rec.last_seen) < SESSION_IDLE_TTL);
            map.len()
        };

        let logs = self
            .logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();

        WebServerStatus {
            running,
            port,
            bind_mode: cfg.bind_mode,
            require_passcode: cfg.require_passcode,
            passcode,
            local_url,
            lan_url,
            external_url: cfg.external_url,
            effective_tunnel_url,
            active_sessions,
            has_plugin_access_token: false,
            tunnel,
            last_error: self.last_error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            logs,
        }
    }

    pub fn validate_passcode(&self, candidate: &str) -> bool {
        let active = self
            .active_passcode
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let norm_active = active.replace(['-', ' '], "").to_ascii_uppercase();
        let norm_cand = candidate.replace(['-', ' '], "").to_ascii_uppercase();
        if norm_active.is_empty() || norm_active.len() != norm_cand.len() {
            return false;
        }
        norm_active.as_bytes().ct_eq(norm_cand.as_bytes()).into()
    }

    pub fn check_rate_limit(&self, ip: IpAddr) -> bool {
        let map = self.auth_failures.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if let Some(rec) = map.get(&ip) {
            if now.duration_since(rec.window_start) < AUTH_WINDOW && rec.count >= MAX_AUTH_FAILURES
            {
                return false;
            }
        }
        true
    }

    pub fn record_auth_failure(&self, ip: IpAddr) {
        let mut map = self.auth_failures.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        map.retain(|_, r| now.duration_since(r.window_start) < AUTH_WINDOW);
        let entry = map.entry(ip).or_insert(AuthFailureRecord {
            count: 0,
            window_start: now,
        });
        entry.count += 1;
    }

    pub fn clear_auth_failures(&self, ip: IpAddr) {
        let mut map = self.auth_failures.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&ip);
    }

    pub fn create_session(&self) -> String {
        let mut bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut bytes);
        let token = hex::encode(bytes);
        let now = Instant::now();
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, rec| now.duration_since(rec.last_seen) < SESSION_IDLE_TTL);
        map.insert(token.clone(), SessionRecord { last_seen: now });
        token
    }

    pub fn revoke_session_headers(&self, headers: &HeaderMap) {
        if let Some(cookie_token) = extract_session_cookie(headers) {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(&cookie_token);
        }
    }

    pub fn verify_session_headers(&self, headers: &HeaderMap) -> bool {
        let require = self
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .require_passcode;
        if !require {
            return true;
        }
        let Some(cookie_token) = extract_session_cookie(headers) else {
            return false;
        };
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if let Some(rec) = map.get_mut(&cookie_token) {
            if now.duration_since(rec.last_seen) < SESSION_IDLE_TTL {
                rec.last_seen = now;
                return true;
            }
            map.remove(&cookie_token);
        }
        false
    }
}

pub fn generate_passcode() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut bytes);
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!(
        "{}{}{}{}-{}{}{}{}",
        chars[0], chars[1], chars[2], chars[3], chars[4], chars[5], chars[6], chars[7]
    )
}

fn extract_session_cookie(headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookie_header.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&format!("{SESSION_COOKIE_NAME}=")) {
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn detect_lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let addr = socket.local_addr().ok()?;
    Some(addr.ip())
}

fn resolve_dist_dir(app: Option<&AppHandle>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(app_handle) = app {
        if let Ok(res_dir) = app_handle.path().resource_dir() {
            candidates.push(res_dir.join("dist"));
            candidates.push(res_dir.join("_up_").join("dist"));
            candidates.push(res_dir);
        }
    }
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("dist"));
        candidates.push(cwd.join("..").join("dist"));
    }
    candidates
        .into_iter()
        .find(|p| p.join("index.html").is_file())
}

async fn stop_oauth_listener(state: &AppState) {
    let mut guard = state.web_host.oauth_listener.lock().await;
    if let Some(mut handle) = guard.take() {
        let _ = handle.shutdown_tx.send(());
        if tokio::time::timeout(Duration::from_secs(1), &mut handle.join_handle)
            .await
            .is_err()
        {
            handle.join_handle.abort();
        }
    }
}

pub async fn start_web_server(
    app: AppHandle,
    config: WebServerConfig,
) -> Result<WebServerStatus, String> {
    let state = app.state::<AppState>();
    stop_oauth_listener(&state).await;

    let mut handle_guard = state.web_host.server_handle.lock().await;

    if let Some(mut prev) = handle_guard.take() {
        let _ = prev.shutdown_tx.send(());
        if tokio::time::timeout(Duration::from_secs(2), &mut prev.join_handle)
            .await
            .is_err()
        {
            prev.join_handle.abort();
        }
        state.web_host.running.store(false, Ordering::SeqCst);
    }

    let port = if config.port == 0 {
        DEFAULT_WEB_PORT
    } else {
        config.port
    };
    let bind_ip = if config.bind_mode == "lan" {
        "0.0.0.0"
    } else {
        "127.0.0.1"
    };
    let addr: SocketAddr = format!("{bind_ip}:{port}")
        .parse()
        .map_err(|e| format!("Invalid bind address: {e}"))?;

    if let Some(custom_pass) = config.passcode.as_deref() {
        let cleaned = custom_pass.trim();
        if !cleaned.is_empty() {
            *state
                .web_host
                .active_passcode
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = cleaned.to_string();
        }
    }

    *state
        .web_host
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = config.clone();
    *state
        .web_host
        .active_port
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = port;

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Failed binding web server on {addr}: {e}"))?;

    let dist_dir = resolve_dist_dir(Some(&app));
    let router = build_router(app.clone(), dist_dir);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    let my_gen = state.web_host.generation.fetch_add(1, Ordering::SeqCst) + 1;
    state.web_host.running.store(true, Ordering::SeqCst);
    *state
        .web_host
        .last_error
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    state
        .web_host
        .push_log("info", format!("Web server listening on http://{addr}"));

    let app_for_task = app.clone();
    let join_handle = tokio::spawn(async move {
        let serve_res = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async {
            let _ = shutdown_rx.await;
        })
        .await;

        let st = app_for_task.state::<AppState>();
        if st.web_host.generation.load(Ordering::SeqCst) == my_gen {
            st.web_host.running.store(false, Ordering::SeqCst);
        }
        if let Err(err) = serve_res {
            let msg = format!("Web server error: {err}");
            *st.web_host
                .last_error
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
            st.web_host.push_log("error", msg);
        }
        let _ = app_for_task.emit("web-server-status-changed", st.web_server_status());
    });

    *handle_guard = Some(RunningServer {
        shutdown_tx,
        join_handle,
    });
    drop(handle_guard);

    // Auto-start tunnel if configured
    let tunnel_cfg = load_tunnel_config();
    if tunnel_cfg.auto_start_tunnel && tunnel_cfg.mode != TunnelMode::External {
        let token = if tunnel_cfg.mode == TunnelMode::ManagedToken {
            Some(load_tunnel_token(&state.storage))
        } else {
            None
        };
        let _ = state
            .tunnel
            .start(tunnel_cfg.mode, tunnel_cfg.protocol, port, token)
            .await;
    }

    let status = state.web_server_status();
    let _ = app.emit("web-server-status-changed", &status);
    crate::tray::refresh_tray_menu(&app);
    Ok(status)
}

pub async fn stop_web_server(app: AppHandle) -> Result<WebServerStatus, String> {
    let state = app.state::<AppState>();
    state.tunnel.stop().await;
    stop_oauth_listener(&state).await;

    let mut handle_guard = state.web_host.server_handle.lock().await;
    if let Some(mut prev) = handle_guard.take() {
        let _ = prev.shutdown_tx.send(());
        if tokio::time::timeout(Duration::from_secs(3), &mut prev.join_handle)
            .await
            .is_err()
        {
            prev.join_handle.abort();
        }
    }
    state.web_host.generation.fetch_add(1, Ordering::SeqCst);
    state.web_host.running.store(false, Ordering::SeqCst);
    state.web_host.push_log("info", "Web server stopped.");

    let status = state.web_server_status();
    let _ = app.emit("web-server-status-changed", &status);
    crate::tray::refresh_tray_menu(&app);
    Ok(status)
}

pub async fn shutdown_web_server_graceful(app: &AppHandle, wait: Duration) {
    let state = app.state::<AppState>();
    stop_oauth_listener(&state).await;
    if let Ok(mut guard) = tokio::time::timeout(wait, state.web_host.server_handle.lock()).await {
        if let Some(mut prev) = guard.take() {
            let _ = prev.shutdown_tx.send(());
            if tokio::time::timeout(wait, &mut prev.join_handle).await.is_err() {
                prev.join_handle.abort();
            }
        }
    }
    state.web_host.generation.fetch_add(1, Ordering::SeqCst);
    state.web_host.running.store(false, Ordering::SeqCst);
}

pub fn shutdown_web_server_sync(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.web_host.oauth_listener.try_lock() {
        if let Some(handle) = guard.take() {
            let _ = handle.shutdown_tx.send(());
            handle.join_handle.abort();
        }
    }
    if let Ok(mut guard) = state.web_host.server_handle.try_lock() {
        if let Some(prev) = guard.take() {
            let _ = prev.shutdown_tx.send(());
            prev.join_handle.abort();
        }
    }
    state.web_host.generation.fetch_add(1, Ordering::SeqCst);
    state.web_host.running.store(false, Ordering::SeqCst);
}

#[derive(Clone)]
struct WebRouterState {
    app: AppHandle,
    dist_dir: Option<PathBuf>,
}

fn build_router(app: AppHandle, dist_dir: Option<PathBuf>) -> Router {
    let canon_dist = dist_dir.and_then(|d| std::fs::canonicalize(d).ok());
    let router_state = WebRouterState {
        app,
        dist_dir: canon_dist,
    };
    Router::new()
        .route("/api/health", get(api_health))
        .route("/api/auth/login", post(api_login))
        .route("/api/auth/plugin-login", post(api_plugin_login))
        .route("/api/auth/logout", post(api_logout))
        .route("/api/auth/google/status", get(api_google_status))
        .route("/api/auth/google/start", post(api_google_start))
        .route("/api/auth/google/callback", get(api_google_callback))
        .route("/api/auth/google/disconnect", post(api_google_disconnect))
        .route("/api/resolve", post(api_resolve))
        .route("/api/resolve/line", post(api_resolve_line))
        .route(
            "/api/resolve/video-alternatives",
            post(api_find_video_alternatives),
        )
        .route("/api/publish", post(api_publish))
        .route("/api/publish/resume/{run_id}", post(api_publish_resume))
        .route("/api/jobs/{job_id}/events", get(api_job_events))
        .route("/api/playlists", get(api_playlists))
        .route("/api/playlists/{id}/items", get(api_playlist_items))
        .route("/api/drafts", get(api_list_drafts).post(api_save_draft))
        .route("/api/drafts/{id}", delete(api_delete_draft))
        .route("/api/history", get(api_list_history))
        .route("/api/history/{id}", delete(api_delete_history))
        .route("/api/quota", get(api_quota))
        .route("/api/settings", get(api_get_settings).put(api_save_settings))
        .route("/api/cookies", post(api_upload_cookies).delete(api_clear_cookies))
        .route("/api/cache/matches", delete(api_clear_match_cache))
        .route("/api/downloads", get(api_list_downloads))
        .route(
            "/api/downloads/check-playlist",
            get(api_check_existing_playlist),
        )
        .route("/api/downloads/start", post(api_start_download))
        .route(
            "/api/downloads/playlist/{id}",
            post(api_start_playlist_download),
        )
        .route("/api/downloads/{batch_id}/cancel", post(api_cancel_download))
        .route("/api/downloads/{batch_id}/retry", post(api_retry_download))
        .route(
            "/api/downloads/{batch_id}/append",
            post(api_append_download_tracks),
        )
        .route(
            "/api/downloads/{batch_id}/auto-resume/cancel",
            post(api_cancel_download_auto_resume),
        )
        .route(
            "/api/downloads/{batch_id}/archive",
            get(api_download_batch_archive),
        )
        .route(
            "/api/downloads/finished",
            delete(api_clear_finished_downloads),
        )
        .route("/api/downloads/{batch_id}", delete(api_remove_download_batch))
        .route("/api/downloads/events", get(api_download_events))
        .route("/api/downloads/tools", get(api_download_tools_status))
        .fallback(get(spa_fallback))
        .with_state(router_state)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    is_ytm_deck_web: bool,
    version: &'static str,
    auth_required: bool,
    authenticated: bool,
}

async fn api_health(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
) -> Json<HealthResponse> {
    let app_state = st.app.state::<AppState>();
    let require = app_state
        .web_host
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .require_passcode;
    let authenticated = app_state.web_host.verify_session_headers(&headers);
    Json(HealthResponse {
        is_ytm_deck_web: true,
        version: env!("CARGO_PKG_VERSION"),
        auth_required: require,
        authenticated,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginBody {
    passcode: String,
}

fn is_https_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|proto| {
            proto
                .split(',')
                .next()
                .map(str::trim)
                .is_some_and(|p| p.eq_ignore_ascii_case("https"))
        })
}

fn build_session_cookie_header(value: &str, max_age_zero: bool, secure: bool) -> String {
    let mut parts = vec![
        format!("{SESSION_COOKIE_NAME}={value}"),
        "HttpOnly".to_string(),
        "SameSite=Lax".to_string(),
        "Path=/".to_string(),
    ];
    if max_age_zero {
        parts.push("Max-Age=0".to_string());
    }
    if secure {
        parts.push("Secure".to_string());
    }
    parts.join("; ")
}

async fn api_login(
    State(st): State<WebRouterState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> Response {
    let app_state = st.app.state::<AppState>();
    let ip = addr.ip();
    if !app_state.web_host.check_rate_limit(ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "error": "Too many failed attempts. Try again in 5 minutes." })),
        )
            .into_response();
    }

    if !app_state.web_host.validate_passcode(&body.passcode) {
        app_state.web_host.record_auth_failure(ip);
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Invalid passcode." })),
        )
            .into_response();
    }

    app_state.web_host.clear_auth_failures(ip);
    let token = app_state.web_host.create_session();
    let cookie = build_session_cookie_header(&token, false, is_https_request(&headers));

    let mut resp = Json(serde_json::json!({ "authenticated": true })).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginLoginBody {
    token: String,
}

#[derive(Deserialize)]
struct OwnerQuery {
    owner: Option<String>,
}

fn verify_plugin_token_value(configured: &str, candidate: &str) -> bool {
    let expected = configured.trim();
    let given = candidate.trim();
    if expected.is_empty() || expected.len() != given.len() {
        return false;
    }
    expected.as_bytes().ct_eq(given.as_bytes()).into()
}

fn extract_plugin_token_header(headers: &HeaderMap) -> Option<&str> {
    if let Some(val) = headers.get("x-poordooytify-token").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(bearer) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            let trimmed = bearer.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

async fn api_plugin_login(
    State(st): State<WebRouterState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<PluginLoginBody>,
) -> Response {
    let app_state = st.app.state::<AppState>();
    let ip = addr.ip();
    if !app_state.web_host.check_rate_limit(ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "error": "Too many failed attempts. Try again in 5 minutes." })),
        )
            .into_response();
    }

    let configured = app_state.storage.load_secrets().plugin_access_token;
    if configured.trim().is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Plugin access is not enabled." })),
        )
            .into_response();
    }

    if !verify_plugin_token_value(&configured, &body.token) {
        app_state.web_host.record_auth_failure(ip);
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Invalid plugin access token." })),
        )
            .into_response();
    }

    app_state.web_host.clear_auth_failures(ip);
    let session_token = app_state.web_host.create_session();
    let cookie = build_session_cookie_header(&session_token, false, is_https_request(&headers));

    let mut resp = Json(serde_json::json!({ "authenticated": true })).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

async fn api_logout(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    let app_state = st.app.state::<AppState>();
    app_state.web_host.revoke_session_headers(&headers);
    let cookie = build_session_cookie_header("", true, is_https_request(&headers));
    let mut resp = Json(serde_json::json!({ "authenticated": false })).into_response();
    if let Ok(hv) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

fn require_auth(st: &WebRouterState, headers: &HeaderMap) -> Result<(), Response> {
    let app_state = st.app.state::<AppState>();
    if app_state.web_host.verify_session_headers(headers) {
        return Ok(());
    }
    if let Some(candidate) = extract_plugin_token_header(headers) {
        let configured = app_state.storage.load_secrets().plugin_access_token;
        if verify_plugin_token_value(&configured, candidate) {
            return Ok(());
        }
    }
    Err((
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "Authentication required" })),
    )
        .into_response())
}

async fn api_google_status(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(ytm_deck_core::get_google_auth_status(&app_state.storage)).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleStartBody {
    redirect_uri: Option<String>,
}

async fn api_google_start(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(body): Json<GoogleStartBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let redirect_uri = body.redirect_uri.unwrap_or_else(|| {
        if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
            let proto = headers
                .get("x-forwarded-proto")
                .and_then(|v| v.to_str().ok())
                .unwrap_or(if host.starts_with("127.0.0.1") || host.starts_with("localhost") {
                    "http"
                } else {
                    "https"
                });
            format!("{proto}://{host}/api/auth/google/callback")
        } else {
            format!(
                "http://127.0.0.1:{}/api/auth/google/callback",
                app_state.web_host.current_port()
            )
        }
    });

    match start_google_oauth_flow(&app_state, &redirect_uri) {
        Ok(auth_url) => Json(serde_json::json!({ "authUrl": auth_url, "redirectUri": redirect_uri })).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct GoogleCallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn handle_google_oauth_callback(app: &AppHandle, q: GoogleCallbackQuery) -> Html<String> {
    if let Some(err) = q.error {
        return Html(oauth_result_html(
            false,
            &format!("Google authorization canceled or denied: {err}"),
        ));
    }
    let Some(code) = q.code else {
        return Html(oauth_result_html(false, "Missing authorization code."));
    };
    let Some(oauth_state) = q.state else {
        return Html(oauth_result_html(false, "Missing OAuth state parameter."));
    };

    let app_state = app.state::<AppState>();
    match finish_google_oauth_callback(app, &app_state, &oauth_state, &code).await {
        Ok(channel_name) => Html(oauth_result_html(
            true,
            &format!(
                "Connected to YouTube channel '{channel_name}'. You can close this tab and return to YTM-Deck."
            ),
        )),
        Err(err) => Html(oauth_result_html(false, &err)),
    }
}

async fn api_google_callback(
    State(st): State<WebRouterState>,
    Query(q): Query<GoogleCallbackQuery>,
) -> Html<String> {
    handle_google_oauth_callback(&st.app, q).await
}

async fn api_google_disconnect(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(crate::disconnect_google(&st.app, &app_state)).into_response()
}

async fn api_resolve(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(req): Json<ResolveRequest>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let job_id = spawn_resolve_job(st.app.clone(), req);
    Json(serde_json::json!({ "jobId": job_id })).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveLineBody {
    line_number: usize,
    raw_line: String,
    #[serde(default = "default_true")]
    verify_auto_generated: bool,
}

async fn api_resolve_line(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(body): Json<ResolveLineBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let row = resolve_single_line(
        body.line_number,
        &body.raw_line,
        body.verify_auto_generated,
        &app_state.storage,
        &app_state.innertube,
        &app_state.youtube,
    )
    .await;
    Json(row).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FindVideoAlternativesBody {
    raw_line: String,
}

async fn api_find_video_alternatives(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(body): Json<FindVideoAlternativesBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let alts = find_video_alternatives(&body.raw_line, &app_state.innertube).await;
    Json(alts).into_response()
}

async fn api_publish(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(req): Json<PublishRequest>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let job_id = spawn_publish_job(st.app.clone(), req);
    Json(serde_json::json!({ "jobId": job_id })).into_response()
}

async fn api_publish_resume(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(run_id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let job_id = spawn_resume_job(st.app.clone(), run_id);
    Json(serde_json::json!({ "jobId": job_id })).into_response()
}

async fn api_job_events(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(job_id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let sub = {
        let map = app_state.jobs.lock().unwrap_or_else(|e| e.into_inner());
        map.get(&job_id)
            .map(|ch| (ch.tx.subscribe(), ch.terminal.clone()))
    };
    let Some((mut rx, terminal)) = sub else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Job not found or already closed" })),
        )
            .into_response();
    };

    let (sse_tx, sse_rx) = mpsc::channel::<Result<Event, Infallible>>(256);
    if let Some(term_ev) = terminal {
        let payload = serde_json::to_string(&term_ev).unwrap_or_else(|_| "{}".to_string());
        let _ = sse_tx.try_send(Ok(Event::default().data(payload)));
    } else {
        tauri::async_runtime::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let is_terminal = matches!(
                            ev,
                            ytm_deck_core::models::JobEvent::Complete { .. }
                                | ytm_deck_core::models::JobEvent::Error { .. }
                        );
                        let payload =
                            serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
                        if sse_tx.send(Ok(Event::default().data(payload))).await.is_err() {
                            break;
                        }
                        if is_terminal {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    let stream = ReceiverStream::new(sse_rx);
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}

async fn api_playlists(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match crate::fetch_my_playlists(&app_state).await {
        Ok(list) => Json(list).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_playlist_items(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match crate::fetch_playlist_items(&app_state, &id).await {
        Ok(list) => Json(list).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_list_drafts(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Query(q): Query<OwnerQuery>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let mut drafts = app_state.storage.load_drafts();
    if let Some(owner) = ytm_deck_core::m3u::sanitize_owner_username(q.owner.as_deref()) {
        drafts.retain(|d| {
            d.owner_username
                .as_deref()
                .is_some_and(|do_name| do_name.eq_ignore_ascii_case(&owner))
        });
    }
    Json(drafts).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveDraftBody {
    id: Option<String>,
    name: String,
    description: String,
    #[serde(default)]
    privacy: PlaylistPrivacy,
    append_playlist_id: Option<String>,
    append_playlist_title: Option<String>,
    raw_lines: String,
    #[serde(default)]
    owner_username: Option<String>,
}

async fn api_save_draft(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(body): Json<SaveDraftBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let draft: DraftPlaylist = ytm_deck_core::build_new_draft(
        body.id,
        body.name,
        body.description,
        body.privacy,
        body.append_playlist_id,
        body.append_playlist_title,
        body.raw_lines,
        body.owner_username,
    );
    match app_state.storage.upsert_draft(draft.clone()) {
        Ok(_) => Json(draft).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn api_delete_draft(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let _ = app_state.storage.delete_draft(&id);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn api_list_history(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(app_state.storage.load_history()).into_response()
}

async fn api_delete_history(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let _ = app_state.storage.delete_history(&id);
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn api_quota(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(app_state.storage.load_quota_snapshot()).into_response()
}

async fn api_get_settings(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(crate::build_public_settings_view(
        &app_state.storage,
        &app_state.downloader.default_music_dir(),
        true,
    ))
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettingsBody {
    pub settings: Option<AppSettings>,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
}

async fn api_save_settings(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(body): Json<UpdateSettingsBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let view = crate::apply_settings_update(
        &app_state.storage,
        &app_state.downloader.default_music_dir(),
        body.settings,
        body.google_client_id,
        body.google_client_secret,
        None,
        false,
        false,
    );
    Json(view).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadCookiesBody {
    content: String,
}

async fn api_upload_cookies(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(body): Json<UploadCookiesBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match crate::validate_and_save_cookies_text(
        &app_state.storage,
        &app_state.downloader.default_music_dir(),
        &body.content,
        true,
    ) {
        Ok(view) => {
            app_state.downloader.resume_waiting_now();
            Json(view).into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": err }))).into_response(),
    }
}

async fn api_clear_cookies(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({
            "error": "Clearing the cookie pool is only allowed from the desktop app."
        })),
    )
        .into_response()
}

async fn api_clear_match_cache(State(st): State<WebRouterState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let _ = app_state.storage.clear_match_cache();
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn api_list_downloads(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Query(q): Query<OwnerQuery>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let mut batches = app_state.downloader.list_batches();
    if let Some(owner) = ytm_deck_core::m3u::sanitize_owner_username(q.owner.as_deref()) {
        batches.retain(|b| {
            b.owner_username
                .as_deref()
                .is_some_and(|bo| bo.eq_ignore_ascii_case(&owner))
        });
    }
    Json(batches).into_response()
}

async fn api_start_download(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Json(req): Json<StartDownloadRequest>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state.downloader.start_batch(req, true).await {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckPlaylistQuery {
    playlist_name: String,
    owner: Option<String>,
}

async fn api_check_existing_playlist(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Query(q): Query<CheckPlaylistQuery>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state
        .downloader
        .check_existing_playlist(&q.playlist_name, q.owner.as_deref())
    {
        Ok(res) => Json(res).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartPlaylistDownloadBody {
    playlist_title: String,
}

async fn api_start_playlist_download(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<StartPlaylistDownloadBody>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    let items = match crate::fetch_playlist_items(&app_state, &id).await {
        Ok(items) => items,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": err })),
            )
                .into_response();
        }
    };
    let req = StartDownloadRequest {
        playlist_name: body.playlist_title,
        target_dir_override: None,
        append_mode: false,
        replace_existing: false,
        owner_username: None,
        default_category: None,
        tracks: crate::playlist_items_to_download_inputs(items),
    };
    match app_state.downloader.start_batch(req, true).await {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_cancel_download(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(batch_id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state.downloader.cancel_batch(&batch_id) {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_retry_download(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(batch_id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state.downloader.retry_failed_batch(&batch_id, true) {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_append_download_tracks(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(batch_id): AxumPath<String>,
    Json(body): Json<AppendDownloadTracksRequest>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state
        .downloader
        .append_tracks_to_batch(&batch_id, body.tracks, body.default_category, true)
        .await
    {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_cancel_download_auto_resume(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(batch_id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state.downloader.cancel_auto_resume(&batch_id) {
        Ok(batch) => Json(batch).into_response(),
        Err(err) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn api_remove_download_batch(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(batch_id): AxumPath<String>,
    Query(q): Query<OwnerQuery>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    match app_state
        .downloader
        .remove_batch(&batch_id, q.owner.as_deref())
    {
        Ok(batches) => Json(batches).into_response(),
        Err(err) => {
            let status = if err.starts_with("Forbidden") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::NOT_FOUND
            };
            (status, Json(serde_json::json!({ "error": err }))).into_response()
        }
    }
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn ascii_content_disposition_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim();
    if trimmed.is_empty() {
        "playlist.zip".to_string()
    } else {
        trimmed.to_string()
    }
}

fn encode_rfc5987_filename(name: &str) -> String {
    use std::fmt::Write;

    let mut out = String::with_capacity(name.len());
    for &b in name.as_bytes() {
        let is_attr_char = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
            );
        if is_attr_char {
            out.push(b as char);
        } else {
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

async fn api_download_batch_archive(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    AxumPath(batch_id): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }

    let app_state = st.app.state::<AppState>();
    let (playlist_name, m3u8_path, base_dir) =
        match app_state.downloader.resolve_batch_archive_target(&batch_id) {
            Ok(tuple) => tuple,
            Err((code, msg)) => {
                let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
                return (status, Json(serde_json::json!({ "error": msg }))).into_response();
            }
        };

    let built = tokio::task::spawn_blocking(move || {
        crate::downloader::build_playlist_zip_to_temp_file(&playlist_name, &m3u8_path, &base_dir)
    })
    .await;

    let (temp_path, zip_filename, size_bytes) = match built {
        Ok(Ok(res)) => res,
        Ok(Err(err)) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": err })),
            )
                .into_response();
        }
        Err(join_err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("Archive task failed: {join_err}") })),
            )
                .into_response();
        }
    };

    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(8);
    let stream_path = temp_path.clone();
    tokio::task::spawn_blocking(move || {
        use std::io::Read;

        let _guard = TempFileGuard(stream_path.clone());
        let mut file = match std::fs::File::open(&stream_path) {
            Ok(f) => f,
            Err(err) => {
                let _ = tx.blocking_send(Err(err));
                return;
            }
        };

        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx
                        .blocking_send(Ok(Bytes::copy_from_slice(&buf[..n])))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(err) => {
                    let _ = tx.blocking_send(Err(err));
                    break;
                }
            }
        }
    });

    let ascii_name = ascii_content_disposition_filename(&zip_filename);
    let encoded_name = encode_rfc5987_filename(&zip_filename);
    let content_disposition =
        format!("attachment; filename=\"{ascii_name}\"; filename*=UTF-8''{encoded_name}");

    let mut resp = Response::new(Body::from_stream(ReceiverStream::new(rx)));
    *resp.status_mut() = StatusCode::OK;
    let resp_headers = resp.headers_mut();
    resp_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    if let Ok(len_val) = HeaderValue::from_str(&size_bytes.to_string()) {
        resp_headers.insert(header::CONTENT_LENGTH, len_val);
    }
    if let Ok(cd_val) = HeaderValue::from_str(&content_disposition) {
        resp_headers.insert(header::CONTENT_DISPOSITION, cd_val);
    }
    resp_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    resp
}

async fn api_clear_finished_downloads(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Query(q): Query<OwnerQuery>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(app_state.downloader.clear_finished(q.owner.as_deref())).into_response()
}

async fn api_download_events(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
    Query(q): Query<OwnerQuery>,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let owner_filter = ytm_deck_core::m3u::sanitize_owner_username(q.owner.as_deref());
    let app_state = st.app.state::<AppState>();
    let mut rx = app_state.downloader.subscribe();
    let (sse_tx, sse_rx) = mpsc::channel::<Result<Event, Infallible>>(256);

    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(batch) => {
                    if let Some(ref owner) = owner_filter {
                        let matches = batch
                            .owner_username
                            .as_deref()
                            .is_some_and(|bo| bo.eq_ignore_ascii_case(owner));
                        if !matches {
                            continue;
                        }
                    }
                    let payload =
                        serde_json::to_string(&batch).unwrap_or_else(|_| "{}".to_string());
                    if sse_tx.send(Ok(Event::default().data(payload))).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let stream = ReceiverStream::new(sse_rx);
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}

async fn api_download_tools_status(
    State(st): State<WebRouterState>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = require_auth(&st, &headers) {
        return r;
    }
    let app_state = st.app.state::<AppState>();
    Json(app_state.download_tools.refresh_all_async().await).into_response()
}

fn is_safe_rel_asset_path(req_path: &str) -> bool {
    !req_path.is_empty()
        && !req_path.contains('\\')
        && Path::new(req_path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn normalize_embedded_mime(mime: &str) -> &str {
    match mime {
        "text/html" => "text/html; charset=utf-8",
        "text/css" => "text/css; charset=utf-8",
        "text/javascript" | "application/javascript" => "application/javascript; charset=utf-8",
        "" => "application/octet-stream",
        other => other,
    }
}

fn resolve_safe_asset_path(canon_dist: &Path, req_path: &str) -> Option<PathBuf> {
    if !is_safe_rel_asset_path(req_path) {
        return None;
    }
    let rel = Path::new(req_path);
    let candidate = canon_dist.join(rel);
    let canon_candidate = std::fs::canonicalize(candidate).ok()?;
    if canon_candidate.starts_with(canon_dist) {
        Some(canon_candidate)
    } else {
        None
    }
}

async fn spa_fallback(State(st): State<WebRouterState>, uri: Uri) -> Response {
    let req_path = uri.path().trim_start_matches('/');
    if req_path == "api" || req_path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }

    if let Some(dist_dir) = st.dist_dir.as_ref() {
        if let Some(safe_path) = resolve_safe_asset_path(dist_dir, req_path) {
            if tokio::fs::metadata(&safe_path)
                .await
                .is_ok_and(|m| m.is_file())
            {
                if let Ok(bytes) = tokio::fs::read(&safe_path).await {
                    let mime = guess_mime(&safe_path);
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, mime)
                        .body(Body::from(bytes))
                        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                }
            }
        }

        let index_path = dist_dir.join("index.html");
        return match tokio::fs::read(&index_path).await {
            Ok(bytes) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            Err(_) => (StatusCode::NOT_FOUND, "index.html missing").into_response(),
        };
    }

    let resolver = st.app.asset_resolver();
    let embedded = if is_safe_rel_asset_path(req_path) {
        resolver
            .get(req_path.to_string())
            .or_else(|| resolver.get("index.html".to_string()))
    } else {
        resolver.get("index.html".to_string())
    };

    match embedded {
        Some(asset) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, normalize_embedded_mime(&asset.mime_type))
            .body(Body::from(asset.bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Frontend dist/ bundle not found. Run 'npm run build' first.",
        )
            .into_response(),
    }
}

fn guess_mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

pub async fn ensure_loopback_oauth_listener(app: AppHandle, port: u16) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.web_host.is_running() {
        return Ok(());
    }

    let mut oauth_guard = state.web_host.oauth_listener.lock().await;
    if let Some(existing) = oauth_guard.as_ref() {
        if existing.port == port && !existing.join_handle.is_finished() {
            return Ok(());
        }
    }
    if let Some(mut prev) = oauth_guard.take() {
        let _ = prev.shutdown_tx.send(());
        if tokio::time::timeout(Duration::from_secs(1), &mut prev.join_handle)
            .await
            .is_err()
        {
            prev.join_handle.abort();
        }
    }

    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|e| format!("Invalid loopback address: {e}"))?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Cannot bind OAuth callback listener on {addr}: {e}"))?;

    let (done_tx, done_rx) = oneshot::channel::<()>();
    let done_tx_slot = Arc::new(Mutex::new(Some(done_tx)));
    let app_clone = app.clone();

    let router = Router::new().route(
        "/api/auth/google/callback",
        get(move |Query(q): Query<GoogleCallbackQuery>| {
            let app_inner = app_clone.clone();
            let tx_slot = done_tx_slot.clone();
            async move {
                let html = handle_google_oauth_callback(&app_inner, q).await;
                if let Some(tx) = tx_slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let _ = tx.send(());
                }
                html
            }
        }),
    );

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let join_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                tokio::select! {
                    _ = done_rx => {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    _ = shutdown_rx => {}
                    _ = tokio::time::sleep(Duration::from_secs(300)) => {}
                }
            })
            .await;
    });

    *oauth_guard = Some(OAuthListenerHandle {
        port,
        shutdown_tx,
        join_handle,
    });

    Ok(())
}

fn oauth_result_html(success: bool, message: &str) -> String {
    let title = if success {
        "YTM-Deck Connected"
    } else {
        "YTM-Deck Authorization Failed"
    };
    let accent = if success { "#10b981" } else { "#ef4444" };
    let escaped = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>{title}</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Inter", sans-serif; background:#0f1115; color:#f8fafc; display:flex; align-items:center; justify-content:center; height:100vh; margin:0; }}
  .card {{ max-width:460px; padding:28px; border-radius:16px; background:#181b22; border:1px solid #272b36; text-align:center; }}
  .dot {{ width:12px; height:12px; border-radius:999px; background:{accent}; display:inline-block; margin-right:8px; }}
  h1 {{ font-size:20px; margin:0 0 10px; }}
  p {{ color:#cbd5e1; line-height:1.5; font-size:14px; }}
</style>
</head>
<body>
  <div class="card">
    <h1><span class="dot"></span>{title}</h1>
    <p>{escaped}</p>
  </div>
</body>
</html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn passcode_validation_and_rate_limiter_work() {
        let ctrl = WebHostController::new();
        let active = ctrl
            .active_passcode
            .lock()
            .unwrap()
            .clone()
            .replace('-', "")
            .to_lowercase();
        assert!(ctrl.validate_passcode(&active));
        assert!(!ctrl.validate_passcode("WRONG-CODE"));

        let ip = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1));
        assert!(ctrl.check_rate_limit(ip));
        for _ in 0..MAX_AUTH_FAILURES {
            ctrl.record_auth_failure(ip);
        }
        assert!(!ctrl.check_rate_limit(ip));
        ctrl.clear_auth_failures(ip);
        assert!(ctrl.check_rate_limit(ip));
    }

    #[test]
    fn session_revoke_and_https_cookie_helper_work() {
        let ctrl = WebHostController::new();
        let token = ctrl.create_session();
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("{SESSION_COOKIE_NAME}={token}")).unwrap(),
        );
        assert!(ctrl.verify_session_headers(&headers));
        ctrl.revoke_session_headers(&headers);
        assert!(!ctrl.verify_session_headers(&headers));

        let plain = build_session_cookie_header("abc", false, false);
        assert!(!plain.contains("Secure"));
        let mut https_headers = HeaderMap::new();
        https_headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(is_https_request(&https_headers));
        let secure = build_session_cookie_header("abc", false, is_https_request(&https_headers));
        assert!(secure.contains("; Secure"));
    }

    #[test]
    fn resolve_safe_asset_path_blocks_traversal_and_windows_drive_paths() {
        let base = std::env::temp_dir().join(format!("ytm-deck-dist-{}", uuid::Uuid::new_v4()));
        let assets = base.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let app_js = assets.join("app.js");
        std::fs::write(&app_js, "console.log('ok');").unwrap();

        let canon_base = std::fs::canonicalize(&base).unwrap();
        assert!(resolve_safe_asset_path(&canon_base, "assets/app.js").is_some());
        assert!(resolve_safe_asset_path(&canon_base, "").is_none());
        assert!(resolve_safe_asset_path(&canon_base, "../secret.json").is_none());
        assert!(resolve_safe_asset_path(&canon_base, "assets/../../secret.json").is_none());
        assert!(resolve_safe_asset_path(&canon_base, "C:/Windows/win.ini").is_none());
        assert!(resolve_safe_asset_path(&canon_base, r"\Windows\win.ini").is_none());
        assert!(resolve_safe_asset_path(&canon_base, r"assets\app.js").is_none());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn embedded_asset_helpers_validate_paths_and_normalize_mime() {
        assert!(is_safe_rel_asset_path("assets/index.js"));
        assert!(is_safe_rel_asset_path("theme-init.js"));
        assert!(!is_safe_rel_asset_path(""));
        assert!(!is_safe_rel_asset_path("../secret"));
        assert!(!is_safe_rel_asset_path(r"assets\index.js"));

        assert_eq!(normalize_embedded_mime("text/html"), "text/html; charset=utf-8");
        assert_eq!(
            normalize_embedded_mime("text/javascript"),
            "application/javascript; charset=utf-8"
        );
        assert_eq!(normalize_embedded_mime(""), "application/octet-stream");
        assert_eq!(normalize_embedded_mime("image/png"), "image/png");
    }

    #[test]
    fn rfc5987_and_ascii_filenames_encode_spaces_quotes_and_unicode() {
        assert_eq!(
            encode_rfc5987_filename("Late Night \"Mix\" (90s) ♪.zip"),
            "Late%20Night%20%22Mix%22%20%2890s%29%20%E2%99%AA.zip"
        );
        assert_eq!(
            ascii_content_disposition_filename("Late Night \"Mix\" ♪.zip"),
            "Late Night _Mix_ _.zip"
        );
    }
}
