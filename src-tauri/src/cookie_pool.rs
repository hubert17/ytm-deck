use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use uuid::Uuid;
use ytm_deck_core::storage::AppStorage;

pub const MAX_COOKIES_FILE_BYTES: usize = 2 * 1024 * 1024;
pub const COOKIE_COOLDOWN_SECONDS: i64 = 90 * 60;
const COOKIES_DIR_NAME: &str = "cookies";
const MANIFEST_FILENAME: &str = "cookie-pool.json";
const LEGACY_COOKIES_FILENAME: &str = "youtube-cookies.txt";

static POOL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock_pool() -> MutexGuard<'static, ()> {
    POOL_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookiePoolEntry {
    pub id: String,
    pub file_name: String,
    pub added_at: String,
    pub content_hash: String,
    #[serde(default)]
    pub cooldown_until: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookiePoolManifest {
    #[serde(default)]
    pub active_id: Option<String>,
    #[serde(default)]
    pub entries: Vec<CookiePoolEntry>,
}

#[derive(Debug, Clone)]
pub struct AcquiredCookie {
    pub id: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub enum PoolAcquireResult {
    Cookie(AcquiredCookie),
    AllCoolingDown,
    Empty,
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

const AUTH_COOKIE_NAMES: &[&str] = &[
    "SAPISID",
    "APISID",
    "SID",
    "HSID",
    "SSID",
    "LOGIN_INFO",
    "__Secure-3PAPISID",
    "__Secure-3PSID",
    "__Secure-1PAPISID",
    "__Secure-1PSID",
];

pub fn validate_and_normalize_cookies_text(raw_text: &str) -> Result<String, String> {
    if raw_text.len() > MAX_COOKIES_FILE_BYTES {
        return Err("Cookies file is too large (max 2 MB).".to_string());
    }

    let cleaned = raw_text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut has_youtube_cookie = false;
    let mut has_auth_cookie = false;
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
            let name = fields[5].trim();
            let value = fields[6].trim();
            if !value.is_empty() && AUTH_COOKIE_NAMES.contains(&name) {
                has_auth_cookie = true;
                break;
            }
        }
    }

    if !has_youtube_cookie {
        return Err(
            "This doesn't look like a valid YouTube cookies.txt file. Make sure you exported cookies while signed in to music.youtube.com using Get cookies.txt LOCALLY."
                .to_string(),
        );
    }

    if !has_auth_cookie {
        return Err(
            "This cookies.txt looks logged out (no YouTube/Google sign-in cookies found). Make sure you're signed in to music.youtube.com before exporting."
                .to_string(),
        );
    }

    let final_text = if cleaned.lstrip_matches_netscape_header() {
        cleaned
    } else {
        format!("# Netscape HTTP Cookie File\n{cleaned}")
    };

    Ok(final_text)
}

fn cookies_dir(storage_dir: &Path) -> PathBuf {
    storage_dir.join(COOKIES_DIR_NAME)
}

fn manifest_path(storage_dir: &Path) -> PathBuf {
    storage_dir.join(MANIFEST_FILENAME)
}

fn compute_sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}

fn set_private_permissions(_path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Failed setting file permissions: {e}"))?;
    }
    Ok(())
}

fn write_atomic_private(target_path: &Path, content: &[u8]) -> Result<(), String> {
    let Some(parent) = target_path.parent() else {
        return Err("Invalid target path".to_string());
    };
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Failed creating directory {}: {e}", parent.display()))?;
    let file_name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("tmp");
    let tmp_path = parent.join(format!("{file_name}.{}.tmp", Uuid::new_v4()));
    std::fs::write(&tmp_path, content)
        .map_err(|e| format!("Failed writing {}: {e}", target_path.display()))?;
    if let Err(e) = set_private_permissions(&tmp_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp_path, target_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed saving {}: {e}", target_path.display()));
    }
    Ok(())
}

fn load_manifest_unlocked(storage_dir: &Path) -> CookiePoolManifest {
    let path = manifest_path(storage_dir);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return CookiePoolManifest::default();
    };
    serde_json::from_str::<CookiePoolManifest>(&raw).unwrap_or_default()
}

fn save_manifest_unlocked(storage_dir: &Path, manifest: &CookiePoolManifest) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Failed serializing cookie pool: {e}"))?;
    write_atomic_private(&manifest_path(storage_dir), &bytes)
}

fn prune_missing_files_unlocked(storage_dir: &Path, manifest: &mut CookiePoolManifest) -> bool {
    let dir = cookies_dir(storage_dir);
    let before = manifest.entries.len();
    manifest
        .entries
        .retain(|e| dir.join(&e.file_name).is_file());
    let mut changed = manifest.entries.len() != before;
    if let Some(ref active) = manifest.active_id {
        if !manifest.entries.iter().any(|e| &e.id == active) {
            manifest.active_id = manifest.entries.first().map(|e| e.id.clone());
            changed = true;
        }
    } else if let Some(first) = manifest.entries.first() {
        manifest.active_id = Some(first.id.clone());
        changed = true;
    }
    changed
}

fn parse_cooldown(entry: &CookiePoolEntry, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let raw = entry.cooldown_until.as_deref()?;
    let dt = DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&Utc))?;
    if dt > now {
        Some(dt)
    } else {
        None
    }
}

fn refresh_expired_cooldowns_unlocked(manifest: &mut CookiePoolManifest, now: DateTime<Utc>) -> bool {
    let mut changed = false;
    for entry in &mut manifest.entries {
        if entry.cooldown_until.is_some() && parse_cooldown(entry, now).is_none() {
            entry.cooldown_until = None;
            changed = true;
        }
    }
    changed
}

fn add_text_unlocked(
    storage_dir: &Path,
    raw_text: &str,
    now: DateTime<Utc>,
) -> Result<usize, String> {
    let normalized = validate_and_normalize_cookies_text(raw_text)?;
    let content_hash = compute_sha256_hex(&normalized);
    let dir = cookies_dir(storage_dir);
    let mut manifest = load_manifest_unlocked(storage_dir);
    prune_missing_files_unlocked(storage_dir, &mut manifest);

    if let Some(existing) = manifest
        .entries
        .iter_mut()
        .find(|e| e.content_hash == content_hash)
    {
        existing.cooldown_until = None;
        let existing_id = existing.id.clone();
        let file_path = dir.join(&existing.file_name);
        if !file_path.is_file() {
            write_atomic_private(&file_path, normalized.as_bytes())?;
        }
        manifest.active_id = Some(existing_id);
        save_manifest_unlocked(storage_dir, &manifest)?;
        return Ok(manifest.entries.len());
    }

    let id = Uuid::new_v4().to_string();
    let file_name = format!("cookie-{id}.txt");
    let file_path = dir.join(&file_name);
    write_atomic_private(&file_path, normalized.as_bytes())?;

    manifest.entries.push(CookiePoolEntry {
        id: id.clone(),
        file_name,
        added_at: now.to_rfc3339(),
        content_hash,
        cooldown_until: None,
    });
    manifest.active_id = Some(id);
    save_manifest_unlocked(storage_dir, &manifest)?;
    Ok(manifest.entries.len())
}

pub fn migrate_legacy_if_needed(storage: &AppStorage) {
    let _guard = lock_pool();
    let storage_dir = storage.dir();
    let mut manifest = load_manifest_unlocked(storage_dir);
    let pruned = prune_missing_files_unlocked(storage_dir, &mut manifest);
    if pruned {
        let _ = save_manifest_unlocked(storage_dir, &manifest);
    }

    let mut settings = storage.load_settings();
    let Some(legacy_path_raw) = settings.download_cookies_path.clone() else {
        return;
    };
    let trimmed = legacy_path_raw.trim();
    if trimmed.is_empty() {
        settings.download_cookies_path = None;
        let _ = storage.save_settings(&settings);
        return;
    }

    if manifest.entries.is_empty() {
        let legacy_path = PathBuf::from(trimmed);
        if legacy_path.is_file() {
            if let Ok(meta) = std::fs::metadata(&legacy_path) {
                if meta.len() as usize <= MAX_COOKIES_FILE_BYTES {
                    if let Ok(content) = std::fs::read_to_string(&legacy_path) {
                        let _ = add_text_unlocked(storage_dir, &content, Utc::now());
                    }
                }
            }
        }
        // Only remove app-managed legacy file, never user-owned files outside storage_dir.
        let app_legacy = storage_dir.join(LEGACY_COOKIES_FILENAME);
        if legacy_path == app_legacy && app_legacy.is_file() {
            let _ = std::fs::remove_file(&app_legacy);
        }
    }

    settings.download_cookies_path = None;
    let _ = storage.save_settings(&settings);
}

pub fn add_text(storage_dir: &Path, raw_text: &str) -> Result<usize, String> {
    let _guard = lock_pool();
    add_text_unlocked(storage_dir, raw_text, Utc::now())
}

pub fn add_from_file(storage_dir: &Path, file_path: &Path) -> Result<usize, String> {
    if !file_path.is_file() {
        return Err(format!("Cookies file does not exist: {}", file_path.display()));
    }
    let meta = std::fs::metadata(file_path)
        .map_err(|e| format!("Failed reading cookies file metadata: {e}"))?;
    if meta.len() as usize > MAX_COOKIES_FILE_BYTES {
        return Err("Cookies file is too large (max 2 MB).".to_string());
    }
    let text = std::fs::read_to_string(file_path)
        .map_err(|e| format!("Failed reading cookies file: {e}"))?;
    add_text(storage_dir, &text)
}

pub fn count(storage_dir: &Path) -> usize {
    let _guard = lock_pool();
    let mut manifest = load_manifest_unlocked(storage_dir);
    if prune_missing_files_unlocked(storage_dir, &mut manifest) && manifest_path(storage_dir).is_file() {
        let _ = save_manifest_unlocked(storage_dir, &manifest);
    }
    manifest.entries.len()
}

pub fn clear(storage_dir: &Path) {
    let _guard = lock_pool();
    let dir = cookies_dir(storage_dir);
    if dir.is_dir() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let mpath = manifest_path(storage_dir);
    if mpath.is_file() {
        let _ = std::fs::remove_file(&mpath);
    }
    let app_legacy = storage_dir.join(LEGACY_COOKIES_FILENAME);
    if app_legacy.is_file() {
        let _ = std::fs::remove_file(&app_legacy);
    }
}

pub fn acquire(storage_dir: &Path, now: DateTime<Utc>) -> PoolAcquireResult {
    let _guard = lock_pool();
    let mut manifest = load_manifest_unlocked(storage_dir);
    let mut changed = prune_missing_files_unlocked(storage_dir, &mut manifest);
    if refresh_expired_cooldowns_unlocked(&mut manifest, now) {
        changed = true;
    }

    if manifest.entries.is_empty() {
        if changed && manifest_path(storage_dir).is_file() {
            let _ = save_manifest_unlocked(storage_dir, &manifest);
        }
        return PoolAcquireResult::Empty;
    }

    let dir = cookies_dir(storage_dir);
    let active_idx = manifest
        .active_id
        .as_deref()
        .and_then(|aid| manifest.entries.iter().position(|e| e.id == aid))
        .unwrap_or(0);

    // Check active first, then rotate circularly.
    let len = manifest.entries.len();
    for offset in 0..len {
        let idx = (active_idx + offset) % len;
        if manifest.entries[idx].cooldown_until.is_none() {
            let entry = &manifest.entries[idx];
            if manifest.active_id.as_deref() != Some(&entry.id) {
                manifest.active_id = Some(entry.id.clone());
                changed = true;
            }
            let acquired = AcquiredCookie {
                id: entry.id.clone(),
                path: dir.join(&entry.file_name),
            };
            if changed {
                let _ = save_manifest_unlocked(storage_dir, &manifest);
            }
            return PoolAcquireResult::Cookie(acquired);
        }
    }

    if changed {
        let _ = save_manifest_unlocked(storage_dir, &manifest);
    }

    PoolAcquireResult::AllCoolingDown
}

pub fn mark_rate_limited(
    storage_dir: &Path,
    cookie_id: &str,
    now: DateTime<Utc>,
) -> (bool, Option<DateTime<Utc>>) {
    let _guard = lock_pool();
    let mut manifest = load_manifest_unlocked(storage_dir);
    prune_missing_files_unlocked(storage_dir, &mut manifest);
    refresh_expired_cooldowns_unlocked(&mut manifest, now);

    let cooldown_target = now + Duration::seconds(COOKIE_COOLDOWN_SECONDS);
    let mut hit_idx: Option<usize> = None;
    for (idx, entry) in manifest.entries.iter_mut().enumerate() {
        if entry.id == cookie_id {
            hit_idx = Some(idx);
            // Idempotent: don't extend an active cooldown from parallel in-flight tracks.
            if parse_cooldown(entry, now).is_none() {
                entry.cooldown_until = Some(cooldown_target.to_rfc3339());
            }
            break;
        }
    }

    let len = manifest.entries.len();
    let start = hit_idx.map(|i| (i + 1) % len.max(1)).unwrap_or(0);
    let mut next_ready_id: Option<String> = None;
    for offset in 0..len {
        let idx = (start + offset) % len;
        if manifest.entries[idx].cooldown_until.is_none() {
            next_ready_id = Some(manifest.entries[idx].id.clone());
            break;
        }
    }

    if let Some(ref next_id) = next_ready_id {
        manifest.active_id = Some(next_id.clone());
        let _ = save_manifest_unlocked(storage_dir, &manifest);
        return (true, None);
    }

    let _ = save_manifest_unlocked(storage_dir, &manifest);
    let earliest = manifest
        .entries
        .iter()
        .filter_map(|e| parse_cooldown(e, now))
        .min();
    (false, earliest)
}

pub fn pool_status(
    storage_dir: &Path,
    now: DateTime<Utc>,
) -> (usize, bool, Option<DateTime<Utc>>) {
    let _guard = lock_pool();
    let mut manifest = load_manifest_unlocked(storage_dir);
    let mut changed = prune_missing_files_unlocked(storage_dir, &mut manifest);
    if refresh_expired_cooldowns_unlocked(&mut manifest, now) {
        changed = true;
    }
    if changed && manifest_path(storage_dir).is_file() {
        let _ = save_manifest_unlocked(storage_dir, &manifest);
    }

    let total = manifest.entries.len();
    if total == 0 {
        return (0, false, None);
    }
    let has_ready = manifest.entries.iter().any(|e| e.cooldown_until.is_none());
    let next_ready = if has_ready {
        None
    } else {
        manifest
            .entries
            .iter()
            .filter_map(|e| parse_cooldown(e, now))
            .min()
    };
    (total, has_ready, next_ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("ytm-deck-cookie-test-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample_cookie(val: &str) -> String {
        format!(
            "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t2147483647\tSAPISID\t{val}\n"
        )
    }

    #[test]
    fn add_validates_dedupes_and_sets_active() {
        let tmp = TempDirGuard::new();
        assert!(add_text(&tmp.0, "not a cookie").is_err());

        let c1 = sample_cookie("abc123");
        let c2 = sample_cookie("def456");
        assert_eq!(add_text(&tmp.0, &c1).unwrap(), 1);
        assert_eq!(add_text(&tmp.0, &c2).unwrap(), 2);
        assert_eq!(count(&tmp.0), 2);

        // Re-adding c1 deduplicates and switches active back to c1.
        assert_eq!(add_text(&tmp.0, &c1).unwrap(), 2);
        let acquired = match acquire(&tmp.0, Utc::now()) {
            PoolAcquireResult::Cookie(c) => c,
            other => panic!("Expected Cookie, got {other:?}"),
        };
        let text = std::fs::read_to_string(&acquired.path).unwrap();
        assert!(text.contains("abc123"));
    }

    #[test]
    fn rotation_cooldown_and_expiry_work() {
        let tmp = TempDirGuard::new();
        let now = Utc::now();
        add_text(&tmp.0, &sample_cookie("first")).unwrap();
        add_text(&tmp.0, &sample_cookie("second")).unwrap();

        // Active is "second"
        let first_acq = match acquire(&tmp.0, now) {
            PoolAcquireResult::Cookie(c) => c,
            other => panic!("Expected Cookie, got {other:?}"),
        };
        assert!(std::fs::read_to_string(&first_acq.path)
            .unwrap()
            .contains("second"));

        // Rate-limit "second" -> rotates to "first"
        let (has_next, _) = mark_rate_limited(&tmp.0, &first_acq.id, now);
        assert!(has_next);

        let second_acq = match acquire(&tmp.0, now + Duration::seconds(5)) {
            PoolAcquireResult::Cookie(c) => c,
            other => panic!("Expected Cookie, got {other:?}"),
        };
        assert_ne!(second_acq.id, first_acq.id);
        assert!(std::fs::read_to_string(&second_acq.path)
            .unwrap()
            .contains("first"));

        // Rate-limit "first" -> all cooling down
        let (has_next, earliest) = mark_rate_limited(&tmp.0, &second_acq.id, now + Duration::seconds(10));
        assert!(!has_next);
        assert!(earliest.is_some());

        match acquire(&tmp.0, now + Duration::minutes(30)) {
            PoolAcquireResult::AllCoolingDown => {}
            other => panic!("Expected AllCoolingDown, got {other:?}"),
        }

        // After 91 minutes, cookies are ready again
        match acquire(&tmp.0, now + Duration::minutes(91)) {
            PoolAcquireResult::Cookie(_) => {}
            other => panic!("Expected Cookie after cooldown, got {other:?}"),
        }
    }

    #[test]
    fn clear_wipes_pool_and_legacy_migration_imports() {
        let tmp = TempDirGuard::new();
        let storage = AppStorage::new(tmp.0.clone());
        let legacy_file = tmp.0.join(LEGACY_COOKIES_FILENAME);
        std::fs::write(&legacy_file, sample_cookie("legacy_val")).unwrap();
        let mut settings = storage.load_settings();
        settings.download_cookies_path = Some(legacy_file.to_string_lossy().to_string());
        storage.save_settings(&settings).unwrap();

        migrate_legacy_if_needed(&storage);
        assert_eq!(count(storage.dir()), 1);
        assert!(storage.load_settings().download_cookies_path.is_none());
        assert!(!legacy_file.exists());

        clear(storage.dir());
        assert_eq!(count(storage.dir()), 0);
        assert!(matches!(acquire(storage.dir(), Utc::now()), PoolAcquireResult::Empty));
    }

    #[test]
    fn logged_out_youtube_cookies_are_rejected_and_signed_in_accepted() {
        let tmp = TempDirGuard::new();
        let logged_out = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t2147483647\tPREF\ttz=UTC\n.youtube.com\tTRUE\t/\tTRUE\t2147483647\tVISITOR_INFO1_LIVE\tabc\n";
        let err = add_text(&tmp.0, logged_out).unwrap_err();
        assert!(err.contains("logged out"));

        let signed_in_login_info = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t2147483647\tLOGIN_INFO\tAFmmF2swRQIh\n";
        assert_eq!(add_text(&tmp.0, signed_in_login_info).unwrap(), 1);

        let signed_in_3papisid = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t2147483647\t__Secure-3PAPISID\txyz\n";
        assert_eq!(add_text(&tmp.0, signed_in_3papisid).unwrap(), 2);
    }
}
