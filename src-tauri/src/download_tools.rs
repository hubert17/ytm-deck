use crate::tunnel::is_newer_version;
use flate2::read::GzDecoder;
use regex::Regex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;
use ytm_deck_core::models::{DownloadToolsStatus, ToolBinaryStatus};
use zip::ZipArchive;

const RELEASE_CHECK_TTL: Duration = Duration::from_secs(15 * 60);

const YTDLP_LATEST_URL: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const FFMPEG_WIN_LATEST_URL: &str =
    "https://api.github.com/repos/yt-dlp/FFmpeg-Builds/releases/latest";
const FFMPEG_MAC_LATEST_URL: &str =
    "https://api.github.com/repos/eugeneware/ffmpeg-static/releases/latest";
const DENO_LATEST_URL: &str = "https://api.github.com/repos/denoland/deno/releases/latest";

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone)]
pub struct ResolvedToolPaths {
    pub ytdlp: PathBuf,
    pub ffmpeg_dir: PathBuf,
    pub deno: PathBuf,
}

#[derive(Debug, Clone)]
struct ToolsInnerState {
    status: DownloadToolsStatus,
    resolved_ytdlp: Option<PathBuf>,
    resolved_ffmpeg: Option<PathBuf>,
    resolved_deno: Option<PathBuf>,
}

impl Default for ToolsInnerState {
    fn default() -> Self {
        Self {
            status: DownloadToolsStatus {
                ytdlp: ToolBinaryStatus {
                    name: "yt-dlp".to_string(),
                    source: "none".to_string(),
                    ..Default::default()
                },
                ffmpeg: ToolBinaryStatus {
                    name: "ffmpeg".to_string(),
                    source: "none".to_string(),
                    ..Default::default()
                },
                deno: ToolBinaryStatus {
                    name: "deno".to_string(),
                    source: "none".to_string(),
                    ..Default::default()
                },
                ready: false,
            },
            resolved_ytdlp: None,
            resolved_ffmpeg: None,
            resolved_deno: None,
        }
    }
}

type ToolsChangeCallback = Arc<dyn Fn(DownloadToolsStatus) + Send + Sync>;

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

pub struct DownloadToolsManager {
    bin_dir: PathBuf,
    http_client: reqwest::Client,
    state: Arc<Mutex<ToolsInnerState>>,
    install_lock: AsyncMutex<()>,
    last_release_check: Arc<Mutex<Option<(Instant, (Option<String>, Option<String>, Option<String>))>>>,
    on_change: Arc<Mutex<Option<ToolsChangeCallback>>>,
}

impl DownloadToolsManager {
    pub fn new(bin_dir: PathBuf) -> Self {
        let http_client = reqwest::Client::builder()
            .user_agent(concat!("YTM-Deck/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let mgr = Self {
            bin_dir,
            http_client,
            state: Arc::new(Mutex::new(ToolsInnerState::default())),
            install_lock: AsyncMutex::new(()),
            last_release_check: Arc::new(Mutex::new(None)),
            on_change: Arc::new(Mutex::new(None)),
        };
        mgr.refresh_sync();
        mgr
    }

    pub fn set_on_change(&self, cb: impl Fn(DownloadToolsStatus) + Send + Sync + 'static) {
        *lock_unpoisoned(&self.on_change) = Some(Arc::new(cb));
    }

    fn notify_change(&self) {
        let snap = self.snapshot();
        let cb = lock_unpoisoned(&self.on_change).clone();
        if let Some(f) = cb {
            f(snap);
        }
    }

    pub fn snapshot(&self) -> DownloadToolsStatus {
        lock_unpoisoned(&self.state).status.clone()
    }

    fn refresh_sync(&self) -> DownloadToolsStatus {
        let cached_latest = lock_unpoisoned(&self.last_release_check)
            .as_ref()
            .map(|(_, tags)| tags.clone())
            .unwrap_or((None, None, None));

        let computed = compute_all_tools(&self.bin_dir, cached_latest);
        let mut st = lock_unpoisoned(&self.state);
        let mut next = computed;
        preserve_progress_flags(&st.status, &mut next.status);
        *st = next;
        st.status.clone()
    }

    pub async fn refresh_all_async(&self) -> DownloadToolsStatus {
        let bin_dir = self.bin_dir.clone();
        let cached_latest = lock_unpoisoned(&self.last_release_check)
            .as_ref()
            .map(|(_, tags)| tags.clone())
            .unwrap_or((None, None, None));

        let computed = tokio::task::spawn_blocking(move || compute_all_tools(&bin_dir, cached_latest))
            .await
            .unwrap_or_default();

        {
            let mut st = lock_unpoisoned(&self.state);
            let mut next = computed;
            preserve_progress_flags(&st.status, &mut next.status);
            *st = next;
        }
        let snap = self.snapshot();
        self.notify_change();
        snap
    }

    pub async fn check_updates(&self, force: bool) -> Result<DownloadToolsStatus, String> {
        let _ = self.refresh_all_async().await;
        if !force {
            if let Some((checked_at, _)) = lock_unpoisoned(&self.last_release_check).as_ref() {
                if checked_at.elapsed() < RELEASE_CHECK_TTL {
                    return Ok(self.snapshot());
                }
            }
        }

        let (yt_res, ff_res, deno_res) = tokio::join!(
            self.fetch_release(YTDLP_LATEST_URL),
            self.fetch_release(ffmpeg_release_url()),
            self.fetch_release(DENO_LATEST_URL),
        );

        let ytdlp_tag = yt_res.ok().map(|r| clean_tag(&r.tag_name));
        let ffmpeg_tag = ff_res.ok().map(|r| clean_tag(&r.tag_name));
        let deno_tag = deno_res.ok().map(|r| clean_tag(&r.tag_name));

        *lock_unpoisoned(&self.last_release_check) =
            Some((Instant::now(), (ytdlp_tag, ffmpeg_tag, deno_tag)));

        Ok(self.refresh_all_async().await)
    }

    pub async fn ensure_ready(&self) -> Result<ResolvedToolPaths, String> {
        let _guard = self.install_lock.lock().await;
        let current = self.refresh_all_async().await;
        let needs_onedir_upgrade = ytdlp_asset_spec().is_ok_and(|(_, is_zip)| is_zip)
            && current.ytdlp.source == "managed"
            && current
                .ytdlp
                .path
                .as_deref()
                .is_some_and(|p| !p.contains("yt-dlp-onedir"));
        if !current.ytdlp.installed || needs_onedir_upgrade {
            self.install_ytdlp().await?;
        }
        if !current.ffmpeg.installed {
            self.install_ffmpeg().await?;
        }
        if !current.deno.installed {
            self.install_deno().await?;
        }

        let final_status = self.refresh_all_async().await;
        if !final_status.ready {
            return Err("Required download tools (yt-dlp, ffmpeg, deno) are not ready.".to_string());
        }

        let st = lock_unpoisoned(&self.state);
        let ytdlp = st
            .resolved_ytdlp
            .clone()
            .ok_or_else(|| "yt-dlp binary path could not be resolved.".to_string())?;
        let ffmpeg = st
            .resolved_ffmpeg
            .clone()
            .ok_or_else(|| "ffmpeg binary path could not be resolved.".to_string())?;
        let ffmpeg_dir = ffmpeg
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "ffmpeg parent directory could not be resolved.".to_string())?;
        let deno = st
            .resolved_deno
            .clone()
            .ok_or_else(|| "deno binary path could not be resolved.".to_string())?;

        Ok(ResolvedToolPaths {
            ytdlp,
            ffmpeg_dir,
            deno,
        })
    }

    pub async fn install_or_update(&self, tool: Option<&str>) -> Result<DownloadToolsStatus, String> {
        let _guard = self.install_lock.lock().await;
        let target = tool.unwrap_or("all").trim().to_ascii_lowercase();
        match target.as_str() {
            "" | "all" => {
                self.install_ytdlp().await?;
                self.install_ffmpeg().await?;
                self.install_deno().await?;
            }
            "ytdlp" | "yt-dlp" => {
                self.install_ytdlp().await?;
            }
            "ffmpeg" => {
                self.install_ffmpeg().await?;
            }
            "deno" => {
                self.install_deno().await?;
            }
            other => {
                return Err(format!("Unknown download tool '{other}'."));
            }
        }
        Ok(self.refresh_all_async().await)
    }

    fn set_tool_downloading(&self, tool_key: &str, downloading: bool, pct: Option<u8>, err: Option<String>) {
        {
            let mut st = lock_unpoisoned(&self.state);
            let field = match tool_key {
                "ytdlp" => &mut st.status.ytdlp,
                "ffmpeg" => &mut st.status.ffmpeg,
                _ => &mut st.status.deno,
            };
            field.downloading = downloading;
            field.download_progress_pct = pct;
            field.last_error = err;
        }
        self.notify_change();
    }

    async fn fetch_release(&self, url: &str) -> Result<GithubRelease, String> {
        self.http_client
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| format!("Failed querying GitHub release ({url}): {e}"))?
            .error_for_status()
            .map_err(|e| format!("GitHub release request failed ({url}): {e}"))?
            .json::<GithubRelease>()
            .await
            .map_err(|e| format!("Invalid GitHub release JSON ({url}): {e}"))
    }

    async fn download_verified_asset(
        &self,
        tool_key: &str,
        release: &GithubRelease,
        asset_name: &str,
        checksum_asset_candidates: &[&str],
    ) -> Result<Vec<u8>, String> {
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == asset_name)
            .ok_or_else(|| format!("Release asset '{asset_name}' not found."))?;

        let expected_sha = self
            .resolve_expected_sha256(release, asset, checksum_asset_candidates)
            .await?;

        let mut resp = self
            .http_client
            .get(&asset.browser_download_url)
            .timeout(Duration::from_secs(300))
            .send()
            .await
            .map_err(|e| format!("Failed downloading {asset_name}: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Download HTTP error for {asset_name}: {e}"))?;

        let total_bytes = resp.content_length();
        let mut downloaded = Vec::with_capacity(total_bytes.unwrap_or(8 * 1024 * 1024) as usize);
        let mut hasher = Sha256::new();
        let mut last_pct: u8 = 0;

        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Download stream failed for {asset_name}: {e}"))?
        {
            hasher.update(&chunk);
            downloaded.extend_from_slice(&chunk);
            if let Some(total) = total_bytes {
                if total > 0 {
                    let pct = ((downloaded.len() as u128 * 100) / total as u128).min(100) as u8;
                    if pct >= last_pct.saturating_add(10) || pct == 100 {
                        last_pct = pct;
                        self.set_tool_downloading(tool_key, true, Some(pct), None);
                    }
                }
            }
        }

        let actual_sha = hex::encode(hasher.finalize());
        if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
            return Err(format!(
                "SHA-256 verification failed for {asset_name} (expected {expected_sha}, got {actual_sha})."
            ));
        }

        Ok(downloaded)
    }

    async fn resolve_expected_sha256(
        &self,
        release: &GithubRelease,
        asset: &GithubAsset,
        checksum_asset_candidates: &[&str],
    ) -> Result<String, String> {
        if let Some(digest) = asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| is_valid_sha256_hex(s))
        {
            return Ok(digest);
        }

        for candidate_name in checksum_asset_candidates {
            let Some(sum_asset) = release.assets.iter().find(|a| a.name == *candidate_name) else {
                continue;
            };
            let text = self
                .http_client
                .get(&sum_asset.browser_download_url)
                .timeout(Duration::from_secs(30))
                .send()
                .await
                .map_err(|e| format!("Failed downloading checksum file {candidate_name}: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Checksum file HTTP error for {candidate_name}: {e}"))?
                .text()
                .await
                .map_err(|e| format!("Failed reading checksum file {candidate_name}: {e}"))?;

            if let Some(hash) = parse_sha256_sum_file(&text, &asset.name) {
                return Ok(hash);
            }
        }

        Err(format!(
            "Refusing unverified download: SHA-256 checksum for '{}' was not found.",
            asset.name
        ))
    }

    async fn install_ytdlp(&self) -> Result<(), String> {
        self.set_tool_downloading("ytdlp", true, Some(0), None);
        let res = self.install_ytdlp_inner().await;
        match res {
            Ok(()) => {
                self.set_tool_downloading("ytdlp", false, None, None);
                Ok(())
            }
            Err(err) => {
                self.set_tool_downloading("ytdlp", false, None, Some(err.clone()));
                Err(err)
            }
        }
    }

    async fn install_ytdlp_inner(&self) -> Result<(), String> {
        let release = self.fetch_release(YTDLP_LATEST_URL).await?;
        let (asset_name, is_onedir_zip) = ytdlp_asset_spec()?;
        let bytes = self
            .download_verified_asset("ytdlp", &release, asset_name, &["SHA2-256SUMS"])
            .await?;

        std::fs::create_dir_all(&self.bin_dir)
            .map_err(|e| format!("Failed creating bin directory: {e}"))?;

        if is_onedir_zip {
            let onedir = self.bin_dir.join("yt-dlp-onedir");
            let staging = self.bin_dir.join("yt-dlp-onedir.staging");
            let bin_dir_clone = self.bin_dir.clone();
            tokio::task::spawn_blocking(move || -> Result<(), String> {
                if staging.exists() {
                    let _ = std::fs::remove_dir_all(&staging);
                }
                extract_zip_archive(&bytes, &staging)?;
                let exe_inside = find_file_recursive(
                    &staging,
                    &["yt-dlp.exe", "yt-dlp_win_arm64.exe", "yt-dlp_macos", "yt-dlp"],
                )
                .ok_or_else(|| "yt-dlp executable missing inside zip archive.".to_string())?;

                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&exe_inside, std::fs::Permissions::from_mode(0o755));
                }
                #[cfg(not(unix))]
                let _ = exe_inside;

                if onedir.exists() {
                    let _ = std::fs::remove_dir_all(&onedir);
                }
                std::fs::rename(&staging, &onedir)
                    .map_err(|e| format!("Failed finalizing yt-dlp folder: {e}"))?;

                // Clean up legacy onefile/arm64 paths so fast onedir is always used.
                let _ = std::fs::remove_file(bin_dir_clone.join("yt-dlp.exe"));
                let _ = std::fs::remove_file(bin_dir_clone.join("yt-dlp"));
                let _ = std::fs::remove_dir_all(bin_dir_clone.join("yt-dlp-arm64"));
                Ok(())
            })
            .await
            .map_err(|e| format!("yt-dlp extraction task failed: {e}"))??;
        } else {
            let target = managed_ytdlp_path(&self.bin_dir);
            write_executable_atomic(&target, &bytes).await?;
        }

        Ok(())
    }

    async fn install_ffmpeg(&self) -> Result<(), String> {
        self.set_tool_downloading("ffmpeg", true, Some(0), None);
        let res = self.install_ffmpeg_inner().await;
        match res {
            Ok(()) => {
                self.set_tool_downloading("ffmpeg", false, None, None);
                Ok(())
            }
            Err(err) => {
                self.set_tool_downloading("ffmpeg", false, None, Some(err.clone()));
                Err(err)
            }
        }
    }

    async fn install_ffmpeg_inner(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.bin_dir)
            .map_err(|e| format!("Failed creating bin directory: {e}"))?;

        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") | ("windows", "aarch64") => {
                let asset_name = if std::env::consts::ARCH == "aarch64" {
                    "ffmpeg-master-latest-winarm64-gpl.zip"
                } else {
                    "ffmpeg-master-latest-win64-gpl.zip"
                };
                let release = self.fetch_release(FFMPEG_WIN_LATEST_URL).await?;
                let bytes = self
                    .download_verified_asset("ffmpeg", &release, asset_name, &["checksums.sha256"])
                    .await?;
                let bin_dir = self.bin_dir.clone();
                let (ffmpeg_bytes, ffprobe_bytes) = tokio::task::spawn_blocking(move || {
                    let ff = extract_zip_member_by_name(&bytes, "ffmpeg.exe")?;
                    let fp = extract_zip_member_by_name(&bytes, "ffprobe.exe")?;
                    let _ = bin_dir;
                    Ok::<(Vec<u8>, Vec<u8>), String>((ff, fp))
                })
                .await
                .map_err(|e| format!("ffmpeg archive task failed: {e}"))??;

                write_executable_atomic(&self.bin_dir.join("ffmpeg.exe"), &ffmpeg_bytes).await?;
                write_executable_atomic(&self.bin_dir.join("ffprobe.exe"), &ffprobe_bytes).await?;
                Ok(())
            }
            ("macos", arch) => {
                let suffix = if arch == "aarch64" { "arm64" } else { "x64" };
                let release = self.fetch_release(FFMPEG_MAC_LATEST_URL).await?;
                let ff_gz = self
                    .download_verified_asset(
                        "ffmpeg",
                        &release,
                        &format!("ffmpeg-darwin-{suffix}.gz"),
                        &[],
                    )
                    .await?;
                let fp_gz = self
                    .download_verified_asset(
                        "ffmpeg",
                        &release,
                        &format!("ffprobe-darwin-{suffix}.gz"),
                        &[],
                    )
                    .await?;
                let (ff_bytes, fp_bytes) = tokio::task::spawn_blocking(move || {
                    Ok::<(Vec<u8>, Vec<u8>), String>((
                        decompress_gz(&ff_gz)?,
                        decompress_gz(&fp_gz)?,
                    ))
                })
                .await
                .map_err(|e| format!("ffmpeg gz decompression failed: {e}"))??;

                write_executable_atomic(&self.bin_dir.join("ffmpeg"), &ff_bytes).await?;
                write_executable_atomic(&self.bin_dir.join("ffprobe"), &fp_bytes).await?;
                Ok(())
            }
            (os, arch) => Err(format!(
                "Auto-install for ffmpeg is unsupported on {os}/{arch}; install ffmpeg on system PATH."
            )),
        }
    }

    async fn install_deno(&self) -> Result<(), String> {
        self.set_tool_downloading("deno", true, Some(0), None);
        let res = self.install_deno_inner().await;
        match res {
            Ok(()) => {
                self.set_tool_downloading("deno", false, None, None);
                Ok(())
            }
            Err(err) => {
                self.set_tool_downloading("deno", false, None, Some(err.clone()));
                Err(err)
            }
        }
    }

    async fn install_deno_inner(&self) -> Result<(), String> {
        let asset_name = deno_asset_name()?;
        let sum_name = format!("{asset_name}.sha256sum");
        let release = self.fetch_release(DENO_LATEST_URL).await?;
        let bytes = self
            .download_verified_asset("deno", &release, asset_name, &[sum_name.as_str()])
            .await?;

        let exe_name = if cfg!(target_os = "windows") {
            "deno.exe"
        } else {
            "deno"
        };
        let bin_bytes = tokio::task::spawn_blocking(move || extract_zip_member_by_name(&bytes, exe_name))
            .await
            .map_err(|e| format!("deno extraction task failed: {e}"))??;

        std::fs::create_dir_all(&self.bin_dir)
            .map_err(|e| format!("Failed creating bin directory: {e}"))?;
        write_executable_atomic(&self.bin_dir.join(exe_name), &bin_bytes).await?;
        Ok(())
    }
}

fn preserve_progress_flags(prev: &DownloadToolsStatus, next: &mut DownloadToolsStatus) {
    for (p, n) in [
        (&prev.ytdlp, &mut next.ytdlp),
        (&prev.ffmpeg, &mut next.ffmpeg),
        (&prev.deno, &mut next.deno),
    ] {
        n.downloading = p.downloading;
        n.download_progress_pct = p.download_progress_pct;
        if n.last_error.is_none() {
            n.last_error = p.last_error.clone();
        }
    }
}

fn clean_tag(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).to_string()
}

fn ffmpeg_release_url() -> &'static str {
    if cfg!(target_os = "macos") {
        FFMPEG_MAC_LATEST_URL
    } else {
        FFMPEG_WIN_LATEST_URL
    }
}

fn ytdlp_asset_spec() -> Result<(&'static str, bool), String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok(("yt-dlp_win.zip", true)),
        ("windows", "aarch64") => Ok(("yt-dlp_win_arm64.zip", true)),
        ("macos", _) => Ok(("yt-dlp_macos.zip", true)),
        ("linux", "x86_64") => Ok(("yt-dlp_linux", false)),
        ("linux", "aarch64") => Ok(("yt-dlp_linux_aarch64", false)),
        (os, arch) => Err(format!("Unsupported platform for yt-dlp: {os}/{arch}")),
    }
}

fn deno_asset_name() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("deno-x86_64-pc-windows-msvc.zip"),
        ("windows", "aarch64") => Ok("deno-aarch64-pc-windows-msvc.zip"),
        ("macos", "aarch64") => Ok("deno-aarch64-apple-darwin.zip"),
        ("macos", "x86_64") => Ok("deno-x86_64-apple-darwin.zip"),
        ("linux", "x86_64") => Ok("deno-x86_64-unknown-linux-gnu.zip"),
        ("linux", "aarch64") => Ok("deno-aarch64-unknown-linux-gnu.zip"),
        (os, arch) => Err(format!("Unsupported platform for deno: {os}/{arch}")),
    }
}

fn managed_ytdlp_path(bin_dir: &Path) -> PathBuf {
    let onedir = bin_dir.join("yt-dlp-onedir");
    if onedir.is_dir() {
        let candidates: &[&str] = if cfg!(target_os = "windows") {
            &["yt-dlp.exe", "yt-dlp_win_arm64.exe"]
        } else {
            &["yt-dlp_macos", "yt-dlp"]
        };
        if let Some(found) = find_file_recursive(&onedir, candidates) {
            return found;
        }
    }

    #[cfg(target_os = "windows")]
    {
        if std::env::consts::ARCH == "aarch64" {
            let arm_dir = bin_dir.join("yt-dlp-arm64");
            for name in ["yt-dlp_win_arm64.exe", "yt-dlp.exe"] {
                let p = arm_dir.join(name);
                if p.is_file() {
                    return p;
                }
            }
        }
        bin_dir.join("yt-dlp.exe")
    }
    #[cfg(not(target_os = "windows"))]
    {
        bin_dir.join("yt-dlp")
    }
}

fn managed_ffmpeg_path(bin_dir: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        bin_dir.join("ffmpeg.exe")
    } else {
        bin_dir.join("ffmpeg")
    }
}

fn managed_deno_path(bin_dir: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        bin_dir.join("deno.exe")
    } else {
        bin_dir.join("deno")
    }
}

fn find_system_binary(names: &[&str]) -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        for name in names {
            let candidate = PathBuf::from(dir).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn compute_all_tools(
    bin_dir: &Path,
    latest: (Option<String>, Option<String>, Option<String>),
) -> ToolsInnerState {
    let (latest_yt, latest_ff, latest_deno) = latest;

    let (ytdlp_status, resolved_ytdlp) = resolve_one_tool(
        "yt-dlp",
        managed_ytdlp_path(bin_dir),
        if cfg!(target_os = "windows") {
            &["yt-dlp.exe", "yt-dlp_win_arm64.exe"]
        } else {
            &["yt-dlp"]
        },
        latest_yt,
        probe_ytdlp_version,
    );

    let (ffmpeg_status, resolved_ffmpeg) = resolve_one_tool(
        "ffmpeg",
        managed_ffmpeg_path(bin_dir),
        if cfg!(target_os = "windows") {
            &["ffmpeg.exe"]
        } else {
            &["ffmpeg"]
        },
        latest_ff,
        probe_ffmpeg_version,
    );

    let (deno_status, resolved_deno) = resolve_one_tool(
        "deno",
        managed_deno_path(bin_dir),
        if cfg!(target_os = "windows") {
            &["deno.exe"]
        } else {
            &["deno"]
        },
        latest_deno,
        probe_deno_version,
    );

    let ready = ytdlp_status.installed && ffmpeg_status.installed && deno_status.installed;

    ToolsInnerState {
        status: DownloadToolsStatus {
            ytdlp: ytdlp_status,
            ffmpeg: ffmpeg_status,
            deno: deno_status,
            ready,
        },
        resolved_ytdlp,
        resolved_ffmpeg,
        resolved_deno,
    }
}

fn resolve_one_tool(
    name: &str,
    managed_path: PathBuf,
    system_names: &[&str],
    latest_version: Option<String>,
    probe_fn: fn(&Path) -> Option<String>,
) -> (ToolBinaryStatus, Option<PathBuf>) {
    let (resolved, source) = if managed_path.is_file() {
        (Some(managed_path), "managed")
    } else if let Some(sys) = find_system_binary(system_names) {
        (Some(sys), "system")
    } else {
        (None, "none")
    };

    match resolved {
        Some(path) => {
            let version = probe_fn(&path);
            let update_available = version
                .as_deref()
                .zip(latest_version.as_deref())
                .is_some_and(|(inst, lat)| is_newer_version(inst, lat));
            let status = ToolBinaryStatus {
                name: name.to_string(),
                installed: true,
                path: Some(path.to_string_lossy().to_string()),
                version,
                source: source.to_string(),
                latest_version,
                update_available,
                downloading: false,
                download_progress_pct: None,
                last_error: None,
            };
            (status, Some(path))
        }
        None => (
            ToolBinaryStatus {
                name: name.to_string(),
                installed: false,
                path: None,
                version: None,
                source: "none".to_string(),
                latest_version,
                update_available: false,
                downloading: false,
                download_progress_pct: None,
                last_error: None,
            },
            None,
        ),
    }
}

fn run_version_cmd(path: &Path, arg: &str) -> Option<String> {
    let mut cmd = std::process::Command::new(path);
    cmd.arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

fn probe_ytdlp_version(path: &Path) -> Option<String> {
    let text = run_version_cmd(path, "--version")?;
    text.split_whitespace()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn probe_ffmpeg_version(path: &Path) -> Option<String> {
    let text = run_version_cmd(path, "-version")?;
    text.split_whitespace()
        .skip_while(|t| *t != "version")
        .nth(1)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn probe_deno_version(path: &Path) -> Option<String> {
    let text = run_version_cmd(path, "--version")?;
    text.split_whitespace()
        .skip_while(|t| *t != "deno")
        .nth(1)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn parse_sha256_sum_file(body: &str, asset_name: &str) -> Option<String> {
    static HEX_RE: OnceLock<Regex> = OnceLock::new();
    let hex_re = HEX_RE.get_or_init(|| Regex::new(r"[0-9a-fA-F]{64}").expect("valid hex regex"));
    let lines: Vec<&str> = body.lines().map(str::trim).filter(|l| !l.is_empty()).collect();

    for line in &lines {
        if line.contains(asset_name) {
            if let Some(m) = hex_re.find(line) {
                return Some(m.as_str().to_ascii_lowercase());
            }
        }
    }

    // Single-line `.sha256sum` files (e.g., deno) sometimes hold only the hash.
    if lines.len() == 1 {
        if let Some(m) = hex_re.find(lines[0]) {
            return Some(m.as_str().to_ascii_lowercase());
        }
    }

    None
}

fn decompress_gz(gz_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(gz_bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Failed decompressing .gz binary: {e}"))?;
    Ok(out)
}

fn extract_zip_member_by_name(zip_bytes: &[u8], target_filename: &str) -> Result<Vec<u8>, String> {
    let reader = Cursor::new(zip_bytes);
    let mut archive =
        ZipArchive::new(reader).map_err(|e| format!("Failed opening zip archive: {e}"))?;

    for idx in 0..archive.len() {
        let mut file = archive
            .by_index(idx)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        if !file.is_file() {
            continue;
        }
        let Some(name) = Path::new(file.name()).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.eq_ignore_ascii_case(target_filename) {
            let mut buf = Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut buf)
                .map_err(|e| format!("Failed extracting {target_filename}: {e}"))?;
            return Ok(buf);
        }
    }

    Err(format!("'{target_filename}' not found inside zip archive."))
}

fn extract_zip_archive(zip_bytes: &[u8], dest_dir: &Path) -> Result<(), String> {
    let reader = Cursor::new(zip_bytes);
    let mut archive =
        ZipArchive::new(reader).map_err(|e| format!("Failed opening zip archive: {e}"))?;
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating staging directory: {e}"))?;

    for idx in 0..archive.len() {
        let mut file = archive
            .by_index(idx)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        let Some(rel_path) = file.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dest_dir.join(rel_path);
        if file.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating extracted directory: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating extracted parent directory: {e}"))?;
            }
            let mut buf = Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut buf)
                .map_err(|e| format!("Failed reading extracted file: {e}"))?;
            std::fs::write(&out_path, &buf)
                .map_err(|e| format!("Failed writing extracted file: {e}"))?;
        }
    }

    Ok(())
}

fn find_file_recursive(root: &Path, candidate_names: &[&str]) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    let mut seen = HashSet::new();
    while let Some(dir) = stack.pop() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if candidate_names.iter().any(|c| name.eq_ignore_ascii_case(c)) {
                    return Some(path);
                }
            }
        }
    }
    None
}

async fn write_executable_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("binary");
    let tmp = target.with_file_name(format!("{file_name}.tmp"));

    tokio::fs::write(&tmp, bytes)
        .await
        .map_err(|e| format!("Failed writing binary {}: {e}", target.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }

    #[cfg(target_os = "windows")]
    if let Err(first_err) = tokio::fs::rename(&tmp, target).await {
        let _ = tokio::fs::remove_file(target).await;
        tokio::fs::rename(&tmp, target)
            .await
            .map_err(|_| format!("Failed installing binary {}: {first_err}", target.display()))?;
    }

    #[cfg(not(target_os = "windows"))]
    tokio::fs::rename(&tmp, target)
        .await
        .map_err(|e| format!("Failed installing binary {}: {e}", target.display()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sha256_sum_file_handles_multi_and_single_line_formats() {
        let multi = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  SHA2-256SUMS\n\
AC8ABEF21E2C2A6A341CFF7969B05497AAD40390B22BEB5AB1BD1CDCF8792DF5  yt-dlp.exe\n";
        assert_eq!(
            parse_sha256_sum_file(multi, "yt-dlp.exe").as_deref(),
            Some("ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5")
        );
        assert_eq!(parse_sha256_sum_file(multi, "missing.zip"), None);

        let single = "02fac4ac52fd3c6387d9c618e8c2c12d5b3ff8e470da5cea0c00112233445566";
        assert_eq!(
            parse_sha256_sum_file(single, "deno-x86_64-pc-windows-msvc.zip").as_deref(),
            Some(single)
        );
    }
}
