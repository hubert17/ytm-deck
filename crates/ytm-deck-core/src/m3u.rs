use crate::models::{DownloadTrackInput, ExistingLibraryPlaylistCheck};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

const MANIFEST_FILENAME: &str = ".ytm-deck-manifest.json";

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_windows_reserved_stem(stem: &str) -> bool {
    let base = stem.split('.').next().unwrap_or(stem).trim();
    WINDOWS_RESERVED_NAMES
        .iter()
        .any(|reserved| base.eq_ignore_ascii_case(reserved))
}

fn trim_utf8_to_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Sanitize a single filename or folder component for Windows/NTFS and macOS/APFS.
///
/// Strips/replaces invalid path characters, neutralizes `..` traversal segments,
/// guards Windows reserved device names, and trims cleanly on UTF-8 boundaries.
pub fn sanitize_path_component(raw: &str, max_bytes: usize) -> String {
    let max_b = max_bytes.max(16);
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => cleaned.push('_'),
            _ => cleaned.push(ch),
        }
    }

    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "_");
    }

    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c.is_whitespace());

    let mut result = trim_utf8_to_bytes(trimmed, max_b)
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();

    if result.is_empty() {
        return "_".to_string();
    }

    if is_windows_reserved_stem(&result) {
        result.insert(0, '_');
        if result.len() > max_b {
            result = trim_utf8_to_bytes(&result, max_b)
                .trim_matches(|c: char| c == '.' || c.is_whitespace())
                .to_string();
        }
    }

    if result.is_empty() {
        "_".to_string()
    } else {
        result
    }
}

/// Sanitize an optional owner username for safe path and display suffixing.
pub fn sanitize_owner_username(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('@').trim();
    if trimmed.is_empty() {
        return None;
    }
    let sanitized = sanitize_path_component(trimmed, 48);
    if sanitized == "_" {
        None
    } else {
        Some(sanitized)
    }
}

/// Format playlist name as `"Name (@username)"` idempotently when an owner is provided.
pub fn format_playlist_name_with_owner(name: &str, owner: Option<&str>) -> String {
    let trimmed = name.trim();
    let Some(user) = sanitize_owner_username(owner) else {
        return trimmed.to_string();
    };
    let base = if trimmed.is_empty() {
        "Playlist"
    } else {
        trimmed
    };
    let expected_suffix = format!("(@{user})").to_ascii_lowercase();
    if base.to_ascii_lowercase().ends_with(&expected_suffix) {
        base.to_string()
    } else {
        format!("{base} (@{user})")
    }
}

fn strip_owner_suffix_from_name(name: &str, owner: Option<&str>) -> String {
    let trimmed = name.trim();
    let Some(user) = sanitize_owner_username(owner) else {
        return trimmed.to_string();
    };
    let suffix = format!(" (@{user})");
    if trimmed.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()) {
        trimmed[..trimmed.len() - suffix.len()].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn count_opus_files_in_dir(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.path().is_file()
                && entry
                    .file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .ends_with(".opus")
        })
        .count()
}

/// Inspect whether a playlist already exists for `(playlist_name, owner_username)` under `base_dir`,
/// returning its track count and the next free `"Name (N)"` suggestion.
pub fn inspect_existing_library_playlist(
    base_dir: &Path,
    playlist_name: &str,
    owner_username: Option<&str>,
) -> Result<ExistingLibraryPlaylistCheck, String> {
    let owner = sanitize_owner_username(owner_username);
    let stripped = strip_owner_suffix_from_name(playlist_name, owner.as_deref());
    let clean_base = if stripped.is_empty() {
        "Playlist".to_string()
    } else {
        stripped
    };

    let effective_name = format_playlist_name_with_owner(&clean_base, owner.as_deref());
    let target_dir = resolve_confined_playlist_dir(base_dir, &effective_name)?;

    let (exists, existing_track_count) = if target_dir.is_dir() {
        let m3u_path = target_dir.join(m3u8_filename_for_playlist(&effective_name));
        if m3u_path.is_file() {
            let count = fs::read_to_string(&m3u_path)
                .map(|raw| parse_existing_m3u8(&raw).len())
                .unwrap_or(0);
            (true, count)
        } else {
            let opus_count = count_opus_files_in_dir(&target_dir);
            (opus_count > 0, opus_count)
        }
    } else {
        (false, 0)
    };

    let suggested_new_name = if !exists {
        clean_base.clone()
    } else {
        let mut chosen = format!("{clean_base} (2)");
        for n in 2u32..=999 {
            let candidate_base = format!("{clean_base} ({n})");
            let candidate_effective =
                format_playlist_name_with_owner(&candidate_base, owner.as_deref());
            if let Ok(candidate_dir) = resolve_confined_playlist_dir(base_dir, &candidate_effective)
            {
                let candidate_m3u =
                    candidate_dir.join(m3u8_filename_for_playlist(&candidate_effective));
                let candidate_exists = candidate_dir.is_dir()
                    && (candidate_m3u.is_file() || count_opus_files_in_dir(&candidate_dir) > 0);
                if !candidate_exists {
                    chosen = candidate_base;
                    break;
                }
            }
        }
        chosen
    };

    Ok(ExistingLibraryPlaylistCheck {
        exists,
        playlist_name: effective_name,
        existing_track_count,
        suggested_new_name,
    })
}

/// Remove orphaned `.opus` files in `dir` that are not in `kept_filenames`, and prune `manifest.tracks`.
pub fn prune_orphaned_opus_files(
    dir: &Path,
    kept_filenames: &HashSet<String>,
    manifest: &mut FolderManifest,
) -> usize {
    let kept_lower: HashSet<String> = kept_filenames
        .iter()
        .map(|f| f.to_ascii_lowercase())
        .collect();

    let mut removed = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let lower_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if lower_name.ends_with(".opus") && !kept_lower.contains(&lower_name) {
                if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
        }
    }

    manifest
        .tracks
        .retain(|_, entry| kept_lower.contains(&entry.filename.to_ascii_lowercase()));

    removed
}

/// Resolve a playlist subfolder strictly inside `base_dir`.
///
/// Used both for default paths and for confining remote web download triggers.
pub fn resolve_confined_playlist_dir(
    base_dir: &Path,
    playlist_name: &str,
) -> Result<PathBuf, String> {
    let sanitized = sanitize_path_component(playlist_name, 120);
    let folder_name = if sanitized == "_" {
        "Playlist".to_string()
    } else {
        sanitized
    };

    let rel = Path::new(&folder_name);
    let mut comps = rel.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => {
            return Err(format!(
                "Invalid playlist folder name after sanitization: '{folder_name}'"
            ));
        }
    }

    let target = base_dir.join(&folder_name);
    ensure_dir_within_base(base_dir, &target)?;
    Ok(target)
}

/// Verify that `target` sits strictly inside `base_dir` (even before `target` exists).
pub fn ensure_dir_within_base(base_dir: &Path, target: &Path) -> Result<(), String> {
    if target.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Refusing path containing parent directory traversal ('..')".to_string());
    }

    if base_dir.exists() && target.exists() {
        let canon_base = fs::canonicalize(base_dir)
            .map_err(|e| format!("Failed resolving base directory: {e}"))?;
        let canon_target = fs::canonicalize(target)
            .map_err(|e| format!("Failed resolving target directory: {e}"))?;
        if !canon_target.starts_with(&canon_base) || canon_target == canon_base {
            return Err(format!(
                "Refusing download path outside configured base folder: {}",
                target.display()
            ));
        }
        return Ok(());
    }

    if target.parent() != Some(base_dir) {
        return Err(format!(
            "Refusing download path outside configured base folder: {}",
            target.display()
        ));
    }

    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ManifestTrackEntry {
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_sec: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FolderManifest {
    pub tracks: HashMap<String, ManifestTrackEntry>,
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!("{file_name}.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp_path, bytes)?;
    if let Err(first_err) = fs::rename(&tmp_path, path) {
        #[cfg(target_os = "windows")]
        {
            if path.exists() {
                let _ = fs::remove_file(path);
                if fs::rename(&tmp_path, path).is_ok() {
                    return Ok(());
                }
            }
        }
        let _ = fs::remove_file(&tmp_path);
        return Err(first_err);
    }
    Ok(())
}

pub fn load_manifest(dir: &Path) -> FolderManifest {
    let path = dir.join(MANIFEST_FILENAME);
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => FolderManifest::default(),
    }
}

pub fn save_manifest_atomic(dir: &Path, manifest: &FolderManifest) -> std::io::Result<()> {
    let path = dir.join(MANIFEST_FILENAME);
    let json = serde_json::to_string_pretty(manifest)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_bytes_atomic(&path, json.as_bytes())
}

#[derive(Debug, Clone)]
pub struct PlannedTrackFile {
    pub video_id: String,
    pub stem: String,
    pub filename: String,
    pub already_exists: bool,
}

fn build_track_label(artist: &str, title: &str) -> String {
    let a = artist.trim();
    let t = title.trim();
    if a.is_empty() {
        return t.to_string();
    }
    if t.is_empty() {
        return a.to_string();
    }
    let lower_t = t.to_ascii_lowercase();
    let prefix = format!("{} - ", a.to_ascii_lowercase());
    if lower_t.starts_with(&prefix) {
        t.to_string()
    } else {
        format!("{a} - {t}")
    }
}

/// Plan clean `Artist - Title.opus` filenames with collision disambiguation and
/// idempotent reuse of existing files.
pub fn plan_track_filenames(
    dir: &Path,
    tracks: &[DownloadTrackInput],
    manifest: &FolderManifest,
) -> Vec<PlannedTrackFile> {
    let mut owner_by_lower_filename: HashMap<String, String> = HashMap::new();
    for (vid, entry) in &manifest.tracks {
        if !entry.filename.trim().is_empty() {
            owner_by_lower_filename
                .entry(entry.filename.to_ascii_lowercase())
                .or_insert_with(|| vid.clone());
        }
    }

    let mut planned = Vec::with_capacity(tracks.len());
    let mut planned_by_vid: HashMap<String, PlannedTrackFile> = HashMap::new();

    for track in tracks {
        if let Some(prev) = planned_by_vid.get(&track.video_id) {
            planned.push(prev.clone());
            continue;
        }

        // Reuse existing manifest filename if the file is still on disk.
        if let Some(entry) = manifest.tracks.get(&track.video_id) {
            let safe_name = entry.filename.trim();
            if !safe_name.is_empty() && dir.join(safe_name).is_file() {
                let stem = safe_name
                    .strip_suffix(".opus")
                    .unwrap_or(safe_name)
                    .to_string();
                let item = PlannedTrackFile {
                    video_id: track.video_id.clone(),
                    stem,
                    filename: safe_name.to_string(),
                    already_exists: true,
                };
                owner_by_lower_filename.insert(safe_name.to_ascii_lowercase(), track.video_id.clone());
                planned_by_vid.insert(track.video_id.clone(), item.clone());
                planned.push(item);
                continue;
            }
        }

        let label = build_track_label(&track.artist, &track.title);
        let base_stem = sanitize_path_component(&label, 180);
        let base_filename = format!("{base_stem}.opus");
        let base_lower = base_filename.to_ascii_lowercase();

        let conflict = owner_by_lower_filename
            .get(&base_lower)
            .is_some_and(|owner| owner != &track.video_id);

        let (stem, filename) = if conflict {
            let disambig_stem = format!(
                "{} [{}]",
                sanitize_path_component(&label, 160),
                sanitize_path_component(&track.video_id, 16)
            );
            let disambig_name = format!("{disambig_stem}.opus");
            (disambig_stem, disambig_name)
        } else {
            (base_stem, base_filename)
        };

        let already_exists = dir.join(&filename).is_file();
        owner_by_lower_filename.insert(filename.to_ascii_lowercase(), track.video_id.clone());

        let item = PlannedTrackFile {
            video_id: track.video_id.clone(),
            stem,
            filename,
            already_exists,
        };
        planned_by_vid.insert(track.video_id.clone(), item.clone());
        planned.push(item);
    }

    planned
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M3uEntry {
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<u32>,
}

fn single_line_m3u_text(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_string()
}

pub fn parse_existing_m3u8(content: &str) -> Vec<M3uEntry> {
    let mut entries = Vec::new();
    let mut pending_extinf: Option<(Option<u32>, String, String)> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (dur_str, display) = match rest.split_once(',') {
                Some((d, t)) => (d.trim(), t.trim()),
                None => (rest.trim(), ""),
            };
            let duration_sec = dur_str
                .parse::<i64>()
                .ok()
                .filter(|&d| d >= 0)
                .map(|d| d as u32);
            let (artist, title) = match display.split_once(" - ") {
                Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
                None => (String::new(), display.to_string()),
            };
            pending_extinf = Some((duration_sec, artist, title));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let (duration_sec, artist, title) = pending_extinf.take().unwrap_or_else(|| {
            let stem = Path::new(line)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(line);
            (None, String::new(), stem.to_string())
        });

        entries.push(M3uEntry {
            filename: line.to_string(),
            title,
            artist,
            duration_sec,
        });
    }

    entries
}

pub fn m3u8_filename_for_playlist(playlist_name: &str) -> String {
    let sanitized = sanitize_path_component(playlist_name, 120);
    let base = if sanitized == "_" {
        "Playlist".to_string()
    } else {
        sanitized
    };
    format!("{base}.m3u8")
}

/// Atomically write `<playlist_name>.m3u8` (UTF-8, `#EXTM3U`, `#PLAYLIST`, `#EXTINF`, bare relative filenames).
pub fn write_m3u8_atomic(
    dir: &Path,
    playlist_name: &str,
    entries: &[M3uEntry],
    append_existing: bool,
) -> std::io::Result<PathBuf> {
    let filename = m3u8_filename_for_playlist(playlist_name);
    let path = dir.join(&filename);

    let mut merged: Vec<M3uEntry> = Vec::new();
    let mut seen_lower: HashSet<String> = HashSet::new();

    if append_existing && path.is_file() {
        if let Ok(existing_raw) = fs::read_to_string(&path) {
            let incoming_lower: HashSet<String> = entries
                .iter()
                .map(|e| e.filename.to_ascii_lowercase())
                .collect();
            for prev in parse_existing_m3u8(&existing_raw) {
                let key = prev.filename.to_ascii_lowercase();
                // Keep existing entry if file still exists or is part of this run.
                if (dir.join(&prev.filename).is_file() || incoming_lower.contains(&key))
                    && seen_lower.insert(key)
                {
                    merged.push(prev);
                }
            }
        }
    }

    for entry in entries {
        let key = entry.filename.to_ascii_lowercase();
        if seen_lower.insert(key) {
            merged.push(entry.clone());
        }
    }

    let mut out = String::new();
    out.push_str("#EXTM3U\n");
    let clean_playlist = single_line_m3u_text(playlist_name);
    if !clean_playlist.is_empty() {
        out.push_str(&format!("#PLAYLIST:{clean_playlist}\n"));
    }

    for entry in &merged {
        let dur = entry.duration_sec.map(|d| d as i64).unwrap_or(-1);
        let display = single_line_m3u_text(&build_track_label(&entry.artist, &entry.title));
        out.push_str(&format!("#EXTINF:{dur},{display}\n"));
        out.push_str(&single_line_m3u_text(&entry.filename));
        out.push('\n');
    }

    write_bytes_atomic(&path, out.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "ytm_deck_m3u_test_{}_{}_{}",
            tag,
            std::process::id(),
            Uuid::new_v4()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sanitize_handles_invalid_chars_reserved_names_and_utf8_boundaries() {
        assert_eq!(
            sanitize_path_component("AC/DC: Back*In?Black \"Live\" <2024>|\\", 180),
            "AC_DC_ Back_In_Black _Live_ _2024___"
        );
        assert_eq!(sanitize_path_component("../escape/..", 180), "__escape__");
        assert_eq!(sanitize_path_component("CON", 180), "_CON");
        assert_eq!(sanitize_path_component("nul.opus", 180), "_nul.opus");
        assert_eq!(sanitize_path_component("...", 180), "_");

        // Multi-byte CJK + emoji characters should never split inside a codepoint.
        let long_cjk = "あいうえおかきくけこさしすせそたちつてと🎵🎶";
        let trimmed = sanitize_path_component(long_cjk, 24);
        assert!(trimmed.len() <= 24);
        assert!(!trimmed.is_empty());
    }

    #[test]
    fn confined_playlist_dir_blocks_escapes_and_sanitizes() {
        let base = temp_test_dir("confine");
        let resolved = resolve_confined_playlist_dir(&base, "../../System32").unwrap();
        assert_eq!(resolved.parent().unwrap(), base.as_path());
        assert!(!resolved.to_string_lossy().contains(".."));

        let outside = base.parent().unwrap().join("other");
        assert!(ensure_dir_within_base(&base, &outside).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn plan_track_filenames_disambiguates_case_insensitive_collisions() {
        let dir = temp_test_dir("plan");
        let tracks = vec![
            DownloadTrackInput {
                video_id: "vidAAA".to_string(),
                title: "Dreams".to_string(),
                artist: "Fleetwood Mac".to_string(),
                album: None,
                duration_sec: Some(257),
                thumbnail_url: None,
            },
            DownloadTrackInput {
                video_id: "vidBBB".to_string(),
                title: "dreams".to_string(),
                artist: "fleetwood mac".to_string(),
                album: None,
                duration_sec: Some(260),
                thumbnail_url: None,
            },
        ];

        let manifest = FolderManifest::default();
        let planned = plan_track_filenames(&dir, &tracks, &manifest);
        assert_eq!(planned.len(), 2);
        assert_eq!(planned[0].filename, "Fleetwood Mac - Dreams.opus");
        assert_eq!(planned[1].filename, "fleetwood mac - dreams [vidBBB].opus");
        assert!(!planned[0].already_exists);

        // Create first file on disk + manifest, then re-plan to verify idempotency.
        fs::write(dir.join(&planned[0].filename), b"opus").unwrap();
        let mut manifest2 = FolderManifest::default();
        manifest2.tracks.insert(
            "vidAAA".to_string(),
            ManifestTrackEntry {
                filename: planned[0].filename.clone(),
                title: "Dreams".to_string(),
                artist: "Fleetwood Mac".to_string(),
                album: None,
                duration_sec: Some(257),
            },
        );
        let replanned = plan_track_filenames(&dir, &tracks, &manifest2);
        assert!(replanned[0].already_exists);
        assert!(!replanned[1].already_exists);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_m3u8_atomic_creates_utf8_relative_and_appends_deduped() {
        let dir = temp_test_dir("m3u8");
        let f1 = "Daft Punk - Instant Crush.opus";
        let f2 = "藤井風 - 死ぬのがいいわ.opus";
        let f3 = "Radiohead - Weird Fishes.opus";
        fs::write(dir.join(f1), b"x").unwrap();
        fs::write(dir.join(f2), b"x").unwrap();
        fs::write(dir.join(f3), b"x").unwrap();

        let initial = vec![
            M3uEntry {
                filename: f1.to_string(),
                title: "Instant Crush".to_string(),
                artist: "Daft Punk".to_string(),
                duration_sec: Some(337),
            },
            M3uEntry {
                filename: f2.to_string(),
                title: "死ぬのがいいわ".to_string(),
                artist: "藤井風".to_string(),
                duration_sec: Some(185),
            },
        ];

        let m3u_path = write_m3u8_atomic(&dir, "Late Night: Mix", &initial, false).unwrap();
        assert_eq!(
            m3u_path.file_name().unwrap().to_string_lossy(),
            "Late Night_ Mix.m3u8"
        );
        let content = fs::read_to_string(&m3u_path).unwrap();
        assert!(content.starts_with("#EXTM3U\n#PLAYLIST:Late Night: Mix\n"));
        assert!(content.contains("#EXTINF:337,Daft Punk - Instant Crush\nDaft Punk - Instant Crush.opus\n"));
        assert!(content.contains("#EXTINF:185,藤井風 - 死ぬのがいいわ\n藤井風 - 死ぬのがいいわ.opus\n"));

        // Append f3 + duplicate f1 (different case should still dedupe).
        let append = vec![
            M3uEntry {
                filename: f1.to_string(),
                title: "Instant Crush".to_string(),
                artist: "Daft Punk".to_string(),
                duration_sec: Some(337),
            },
            M3uEntry {
                filename: f3.to_string(),
                title: "Weird Fishes".to_string(),
                artist: "Radiohead".to_string(),
                duration_sec: Some(318),
            },
        ];
        write_m3u8_atomic(&dir, "Late Night: Mix", &append, true).unwrap();
        let parsed = parse_existing_m3u8(&fs::read_to_string(&m3u_path).unwrap());
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].filename, f1);
        assert_eq!(parsed[1].filename, f2);
        assert_eq!(parsed[2].filename, f3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_and_format_owner_playlist_names_are_idempotent() {
        assert_eq!(sanitize_owner_username(None), None);
        assert_eq!(sanitize_owner_username(Some("   ")), None);
        assert_eq!(sanitize_owner_username(Some("@@hubert17")), Some("hubert17".to_string()));
        assert_eq!(sanitize_owner_username(Some("a/b")), Some("a_b".to_string()));

        assert_eq!(
            format_playlist_name_with_owner("Late Night Mix", Some("hubert17")),
            "Late Night Mix (@hubert17)"
        );
        assert_eq!(
            format_playlist_name_with_owner("Late Night Mix (@HUBERT17)", Some("hubert17")),
            "Late Night Mix (@HUBERT17)"
        );
        assert_eq!(
            format_playlist_name_with_owner("Late Night Mix", Some("  @hubert17 ")),
            "Late Night Mix (@hubert17)"
        );
        assert_eq!(
            format_playlist_name_with_owner("Late Night Mix", None),
            "Late Night Mix"
        );
        assert_eq!(
            format_playlist_name_with_owner("  Late Night Mix  ", Some("   ")),
            "Late Night Mix"
        );
    }

    #[test]
    fn inspect_existing_library_playlist_detects_collisions_counts_tracks_and_increments_suffix() {
        let base = temp_test_dir("inspect_existing");

        let miss = inspect_existing_library_playlist(&base, "Late Night Mix", Some("hubert17"))
            .unwrap();
        assert!(!miss.exists);
        assert_eq!(miss.playlist_name, "Late Night Mix (@hubert17)");
        assert_eq!(miss.existing_track_count, 0);
        assert_eq!(miss.suggested_new_name, "Late Night Mix");

        let dir1 = resolve_confined_playlist_dir(&base, "Late Night Mix (@hubert17)").unwrap();
        fs::create_dir_all(&dir1).unwrap();
        fs::write(dir1.join("Artist - One.opus"), b"a").unwrap();
        fs::write(dir1.join("Artist - Two.opus"), b"b").unwrap();
        let entries1 = vec![
            M3uEntry {
                filename: "Artist - One.opus".to_string(),
                title: "One".to_string(),
                artist: "Artist".to_string(),
                duration_sec: Some(180),
            },
            M3uEntry {
                filename: "Artist - Two.opus".to_string(),
                title: "Two".to_string(),
                artist: "Artist".to_string(),
                duration_sec: Some(200),
            },
        ];
        write_m3u8_atomic(&dir1, "Late Night Mix (@hubert17)", &entries1, false).unwrap();

        let hit1 = inspect_existing_library_playlist(&base, "Late Night Mix", Some("hubert17"))
            .unwrap();
        assert!(hit1.exists);
        assert_eq!(hit1.existing_track_count, 2);
        assert_eq!(hit1.suggested_new_name, "Late Night Mix (2)");

        // Different user remains isolated
        let other_user =
            inspect_existing_library_playlist(&base, "Late Night Mix", Some("alice")).unwrap();
        assert!(!other_user.exists);

        // If (2) also exists, suggest (3)
        let dir2 = resolve_confined_playlist_dir(&base, "Late Night Mix (2) (@hubert17)").unwrap();
        fs::create_dir_all(&dir2).unwrap();
        fs::write(dir2.join("Artist - Three.opus"), b"c").unwrap();
        let hit2 = inspect_existing_library_playlist(&base, "Late Night Mix", Some("hubert17"))
            .unwrap();
        assert!(hit2.exists);
        assert_eq!(hit2.suggested_new_name, "Late Night Mix (3)");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn prune_orphaned_opus_files_deletes_removed_tracks_and_keeps_overlapping_and_non_opus() {
        let dir = temp_test_dir("prune_opus");
        fs::write(dir.join("Keep - Track.opus"), b"keep").unwrap();
        fs::write(dir.join("Old - Removed.opus"), b"old").unwrap();
        fs::write(dir.join("Playlist.m3u8"), b"#EXTM3U\n").unwrap();

        let mut manifest = FolderManifest::default();
        manifest.tracks.insert(
            "v1".to_string(),
            ManifestTrackEntry {
                filename: "Keep - Track.opus".to_string(),
                title: "Track".to_string(),
                artist: "Keep".to_string(),
                album: None,
                duration_sec: Some(180),
            },
        );
        manifest.tracks.insert(
            "v2".to_string(),
            ManifestTrackEntry {
                filename: "Old - Removed.opus".to_string(),
                title: "Removed".to_string(),
                artist: "Old".to_string(),
                album: None,
                duration_sec: Some(200),
            },
        );

        let mut kept = HashSet::new();
        kept.insert("keep - track.opus".to_string());

        let removed = prune_orphaned_opus_files(&dir, &kept, &mut manifest);
        assert_eq!(removed, 1);
        assert!(dir.join("Keep - Track.opus").is_file());
        assert!(!dir.join("Old - Removed.opus").exists());
        assert!(dir.join("Playlist.m3u8").is_file());
        assert!(manifest.tracks.contains_key("v1"));
        assert!(!manifest.tracks.contains_key("v2"));

        let _ = fs::remove_dir_all(&dir);
    }
}
