use crate::models::{
    AppSettings, DownloadBatchSnapshot, DraftPlaylist, MatchCacheFile, QuotaLedger, QuotaSnapshot,
    RunHistoryEntry, SecretsData,
};
use crate::quota::{normalize_ledger_for_today, snapshot_from_ledger};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

pub fn default_app_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("YTM-Deck");
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            return PathBuf::from(appdata).join("YTM-Deck");
        }
        if let Ok(local) = env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("YTM-Deck");
        }
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("ytm-deck");
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join(".config").join("ytm-deck");
        }
    }

    env::temp_dir().join("YTM-Deck")
}

pub fn default_music_download_dir_fallback() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(profile) = env::var("USERPROFILE") {
            return PathBuf::from(profile).join("Music").join("ytm-deck");
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join("Music").join("ytm-deck");
        }
    }

    default_app_data_dir().join("music")
}

pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct AppStorage {
    dir: PathBuf,
}

impl AppStorage {
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        Self { dir }
    }

    pub fn default_location() -> Self {
        Self::new(default_app_data_dir())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn read_json_or_default<T: DeserializeOwned + Default>(&self, filename: &str) -> T {
        let path = self.dir.join(filename);
        match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => T::default(),
        }
    }

    fn write_json_atomic<T: Serialize>(&self, filename: &str, value: &T, restricted: bool) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(filename);
        let tmp_path = self.dir.join(format!("{filename}.{}.tmp", uuid::Uuid::new_v4()));
        let json = serde_json::to_string_pretty(value)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp_path, json.as_bytes())?;
        #[cfg(unix)]
        if restricted {
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
        }
        #[cfg(not(unix))]
        let _ = restricted;
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }

    pub fn load_settings(&self) -> AppSettings {
        self.read_json_or_default("app-config.json")
    }

    pub fn save_settings(&self, settings: &AppSettings) -> std::io::Result<()> {
        self.write_json_atomic("app-config.json", settings, false)
    }

    pub fn load_secrets(&self) -> SecretsData {
        self.read_json_or_default(".secrets.json")
    }

    pub fn save_secrets(&self, secrets: &SecretsData) -> std::io::Result<()> {
        self.write_json_atomic(".secrets.json", secrets, true)
    }

    pub fn load_drafts(&self) -> Vec<DraftPlaylist> {
        self.read_json_or_default("drafts.json")
    }

    pub fn save_drafts(&self, drafts: &[DraftPlaylist]) -> std::io::Result<()> {
        self.write_json_atomic("drafts.json", &drafts, false)
    }

    pub fn upsert_draft(&self, draft: DraftPlaylist) -> std::io::Result<Vec<DraftPlaylist>> {
        let mut drafts = self.load_drafts();
        if let Some(existing) = drafts.iter_mut().find(|d| d.id == draft.id) {
            *existing = draft;
        } else {
            drafts.insert(0, draft);
        }
        self.save_drafts(&drafts)?;
        Ok(drafts)
    }

    pub fn delete_draft(&self, id: &str) -> std::io::Result<Vec<DraftPlaylist>> {
        let mut drafts = self.load_drafts();
        drafts.retain(|d| d.id != id);
        self.save_drafts(&drafts)?;
        Ok(drafts)
    }

    pub fn load_history(&self) -> Vec<RunHistoryEntry> {
        self.read_json_or_default("history.json")
    }

    pub fn save_history(&self, entries: &[RunHistoryEntry]) -> std::io::Result<()> {
        self.write_json_atomic("history.json", &entries, false)
    }

    pub fn upsert_history(&self, entry: RunHistoryEntry) -> std::io::Result<Vec<RunHistoryEntry>> {
        let mut history = self.load_history();
        if let Some(existing) = history.iter_mut().find(|h| h.id == entry.id) {
            *existing = entry;
        } else {
            history.insert(0, entry);
        }
        history.truncate(200);
        self.save_history(&history)?;
        Ok(history)
    }

    pub fn delete_history(&self, id: &str) -> std::io::Result<Vec<RunHistoryEntry>> {
        let mut history = self.load_history();
        history.retain(|h| h.id != id);
        self.save_history(&history)?;
        Ok(history)
    }

    pub fn load_quota_snapshot(&self) -> QuotaSnapshot {
        let settings = self.load_settings();
        let ledger: QuotaLedger = self.read_json_or_default("quota.json");
        snapshot_from_ledger(&ledger, settings.daily_quota_limit)
    }

    pub fn record_quota_units(&self, units: u32) {
        if units == 0 {
            return;
        }
        static QUOTA_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = QUOTA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut ledger: QuotaLedger = self.read_json_or_default("quota.json");
        normalize_ledger_for_today(&mut ledger);
        ledger.used_units = ledger.used_units.saturating_add(units);
        let _ = self.write_json_atomic("quota.json", &ledger, false);
    }

    pub fn add_quota_units(&self, units: u32) -> QuotaSnapshot {
        self.record_quota_units(units);
        self.load_quota_snapshot()
    }

    pub fn load_match_cache(&self) -> MatchCacheFile {
        let settings = self.load_settings();
        let ttl_secs = (settings.match_cache_ttl_days as i64).saturating_mul(86_400);
        let cutoff = now_epoch_secs().saturating_sub(ttl_secs);
        let mut cache: MatchCacheFile = self.read_json_or_default("match-cache.json");
        cache.entries.retain(|_, v| v.cached_at_epoch >= cutoff);
        cache
    }

    pub fn save_match_cache(&self, cache: &MatchCacheFile) -> std::io::Result<()> {
        self.write_json_atomic("match-cache.json", cache, false)
    }

    pub fn clear_match_cache(&self) -> std::io::Result<()> {
        self.save_match_cache(&MatchCacheFile::default())
    }

    pub fn load_download_batches(&self) -> Vec<DownloadBatchSnapshot> {
        self.read_json_or_default("downloads-history.json")
    }

    pub fn save_download_batches(&self, batches: &[DownloadBatchSnapshot]) -> std::io::Result<()> {
        self.write_json_atomic("downloads-history.json", &batches, false)
    }

    pub fn upsert_download_batch(
        &self,
        batch: DownloadBatchSnapshot,
    ) -> std::io::Result<Vec<DownloadBatchSnapshot>> {
        let mut batches = self.load_download_batches();
        if let Some(existing) = batches.iter_mut().find(|b| b.id == batch.id) {
            *existing = batch;
        } else {
            batches.insert(0, batch);
        }
        batches.truncate(50);
        self.save_download_batches(&batches)?;
        Ok(batches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{MatchCacheEntry, MusicVideoType, TrackCandidate};

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "ytm_deck_storage_test_{}_{}_{}",
            tag,
            std::process::id(),
            now_epoch_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_files_fall_back_to_defaults_and_secrets_round_trip() {
        let dir = temp_test_dir("secrets");
        fs::write(dir.join("app-config.json"), b"{bad json").unwrap();
        let store = AppStorage::new(dir.clone());

        let settings = store.load_settings();
        assert_eq!(settings.daily_quota_limit, 10_000);

        let mut sec = SecretsData::default();
        sec.google_client_id = "client-123".to_string();
        sec.cloudflare_tunnel_token = "eyJ_secret".to_string();
        store.save_secrets(&sec).unwrap();

        let loaded = store.load_secrets();
        assert_eq!(loaded.google_client_id, "client-123");
        assert_eq!(loaded.cloudflare_tunnel_token, "eyJ_secret");

        #[cfg(unix)]
        {
            let mode = fs::metadata(dir.join(".secrets.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn match_cache_prunes_expired_entries() {
        let dir = temp_test_dir("cache");
        let store = AppStorage::new(dir.clone());
        let mut cache = MatchCacheFile::default();
        let dummy_candidate = TrackCandidate {
            video_id: "vid123".to_string(),
            title: "Song".to_string(),
            artists: vec!["Artist".to_string()],
            album: None,
            duration_sec: Some(200),
            thumbnail_url: None,
            is_explicit: false,
            music_video_type: MusicVideoType::Atv,
            channel_title: None,
            is_topic_channel: false,
            auto_generated_verified: None,
            confidence: 0.99,
            view_count: None,
            view_count_text: None,
        };
        cache.entries.insert(
            "fresh|song".to_string(),
            MatchCacheEntry {
                normalized_key: "fresh|song".to_string(),
                cached_at_epoch: now_epoch_secs(),
                selected: dummy_candidate.clone(),
                alternatives: vec![],
            },
        );
        cache.entries.insert(
            "stale|song".to_string(),
            MatchCacheEntry {
                normalized_key: "stale|song".to_string(),
                cached_at_epoch: 1000,
                selected: dummy_candidate,
                alternatives: vec![],
            },
        );
        store.save_match_cache(&cache).unwrap();

        let loaded = store.load_match_cache();
        assert!(loaded.entries.contains_key("fresh|song"));
        assert!(!loaded.entries.contains_key("stale|song"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_add_quota_units_is_lossless() {
        let dir = temp_test_dir("quota-concurrent");
        let store = std::sync::Arc::new(AppStorage::new(dir.clone()));

        let handles: Vec<_> = (0..8)
            .map(|_| {
                let s = store.clone();
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        s.add_quota_units(1);
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(store.load_quota_snapshot().used_units, 400);
        let _ = fs::remove_dir_all(&dir);
    }
}
