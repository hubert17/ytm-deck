pub mod category;
pub mod innertube;
pub mod m3u;
pub mod matcher;
pub mod models;
pub mod navidrome;
pub mod parser;
pub mod quota;
pub mod storage;
pub mod youtube_api;

use crate::innertube::InnerTubeSearchProvider;
use crate::matcher::{match_track, rank_video_alternatives};
use crate::models::{
    DraftPlaylist, GoogleAuthStatus, JobEvent, MatchCacheEntry, ParsedTrackLine,
    PendingResumeTrack, PublishRequest, PublishResult, PublishTarget, PublishTrackResult,
    ResolveRequest, ResolveResult, ResolveSummary, ResolvedTrackRow, RowStatus, RunHistoryEntry,
    SkipReason, TrackCandidate,
};
use crate::parser::{parse_single_line, parse_tracklist};
use crate::storage::{now_epoch_secs, AppStorage};
use crate::youtube_api::{YouTubeApiClient, YouTubeApiError};
use chrono::Utc;
use futures_util::stream::{self, StreamExt};
use rand::Rng;
use std::collections::HashSet;
use std::time::Duration;
use uuid::Uuid;

pub async fn ensure_valid_access_token(
    storage: &AppStorage,
    yt: &YouTubeApiClient,
) -> Result<String, YouTubeApiError> {
    let mut secrets = storage.load_secrets();
    if secrets.google_client_id.trim().is_empty()
        || secrets.google_client_secret.trim().is_empty()
    {
        return Err(YouTubeApiError::AuthConfig(
            "Google Cloud OAuth Client ID and Secret are not configured in Settings.".to_string(),
        ));
    }
    if secrets.google_refresh_token.trim().is_empty() && secrets.google_access_token.trim().is_empty()
    {
        return Err(YouTubeApiError::TokenExpired(
            "Not signed in to Google. Open Settings to connect your account.".to_string(),
        ));
    }

    let now = now_epoch_secs();
    let needs_refresh = secrets.google_access_token.trim().is_empty()
        || secrets
            .google_token_expires_at
            .map(|exp| exp <= now + 120)
            .unwrap_or(true);

    if !needs_refresh {
        return Ok(secrets.google_access_token);
    }

    if secrets.google_refresh_token.trim().is_empty() {
        secrets.google_needs_reconnect = true;
        secrets.google_last_error = Some("Access token expired and no refresh token is stored.".to_string());
        let _ = storage.save_secrets(&secrets);
        return Err(YouTubeApiError::TokenExpired(
            "Google session expired. Please reconnect.".to_string(),
        ));
    }

    match yt
        .refresh_access_token(
            secrets.google_client_id.trim(),
            secrets.google_client_secret.trim(),
            secrets.google_refresh_token.trim(),
        )
        .await
    {
        Ok(tok) => {
            secrets.google_access_token = tok.access_token.clone();
            secrets.google_token_expires_at = Some(now_epoch_secs() + tok.expires_in);
            if let Some(rt) = tok.refresh_token {
                if !rt.trim().is_empty() {
                    secrets.google_refresh_token = rt;
                }
            }
            secrets.google_needs_reconnect = false;
            secrets.google_last_error = None;
            let _ = storage.save_secrets(&secrets);
            Ok(tok.access_token)
        }
        Err(err) => {
            if matches!(err, YouTubeApiError::TokenExpired(_)) {
                secrets.google_needs_reconnect = true;
                secrets.google_last_error = Some(err.to_string());
                let _ = storage.save_secrets(&secrets);
            }
            Err(err)
        }
    }
}

pub fn get_google_auth_status(storage: &AppStorage) -> GoogleAuthStatus {
    let secrets = storage.load_secrets();
    let has_client_credentials = !secrets.google_client_id.trim().is_empty()
        && !secrets.google_client_secret.trim().is_empty();
    let has_tokens =
        !secrets.google_refresh_token.trim().is_empty() || !secrets.google_access_token.trim().is_empty();
    GoogleAuthStatus {
        has_client_credentials,
        connected: has_client_credentials && has_tokens && !secrets.google_needs_reconnect,
        needs_reconnect: secrets.google_needs_reconnect,
        channel: secrets.google_channel,
        token_expires_at: secrets.google_token_expires_at,
        last_error: secrets.google_last_error,
    }
}

fn mark_duplicate_in_playlist(row: &mut ResolvedTrackRow, existing_ids: &HashSet<String>) {
    if row.status == RowStatus::Matched {
        if let Some(sel) = row.selected.as_ref() {
            if existing_ids.contains(&sel.video_id) {
                let reason = SkipReason::AlreadyInPlaylist;
                row.status = RowStatus::DuplicateInPlaylist;
                row.included = false;
                row.skip_message = Some(reason.human_message());
                row.skip_reason = Some(reason);
            }
        }
    }
}

async fn fetch_video_alts_for_parsed<P: InnerTubeSearchProvider>(
    line: &ParsedTrackLine,
    provider: &P,
    min_before_lyrics_fallback: usize,
) -> Vec<TrackCandidate> {
    let base_query = format!("{} {}", line.artist, line.title);
    let mut raw = provider.search_videos(&base_query).await.unwrap_or_default();
    let mut ranked = rank_video_alternatives(line, &raw);
    if ranked.len() < min_before_lyrics_fallback {
        let lyrics_query = format!("{} {} lyrics", line.artist, line.title);
        if let Ok(more) = provider.search_videos(&lyrics_query).await {
            raw.extend(more);
            ranked = rank_video_alternatives(line, &raw);
        }
    }
    ranked
}

pub async fn resolve_tracklist_with_events<P, F>(
    job_id: &str,
    req: &ResolveRequest,
    storage: &AppStorage,
    provider: &P,
    yt: &YouTubeApiClient,
    emit: F,
) -> ResolveResult
where
    P: InnerTubeSearchProvider,
    F: Fn(JobEvent) + Send + Sync,
{
    let parsed_lines = parse_tracklist(&req.raw_lines);
    let total = parsed_lines.len();

    emit(JobEvent::Queued {
        job_id: job_id.to_string(),
        total,
        message: format!("Resolving {total} tracks via YouTube Music InnerTube..."),
    });

    // Optional pre-fetch of existing playlist video IDs when appending
    let mut existing_playlist_ids: HashSet<String> = HashSet::new();
    if let Some(pid) = req.append_playlist_id.as_deref() {
        if !pid.trim().is_empty() {
            if let Ok(token) = ensure_valid_access_token(storage, yt).await {
                if let Ok((ids, quota_cost)) = yt.list_playlist_video_ids(&token, pid).await {
                    existing_playlist_ids = ids;
                    storage.record_quota_units(quota_cost);
                }
            }
        }
    }

    let mut cache = if req.use_cache {
        storage.load_match_cache()
    } else {
        Default::default()
    };

    enum Prep {
        Ready(ResolvedTrackRow),
        Search(ParsedTrackLine),
    }

    let mut cache_hits = 0usize;
    let mut parsed_by_line: std::collections::HashMap<usize, ParsedTrackLine> =
        std::collections::HashMap::with_capacity(total);
    let mut prepped: Vec<Prep> = Vec::with_capacity(total);
    for line in parsed_lines {
        parsed_by_line.insert(line.line_number, line.clone());
        if line.warning.is_some() || line.is_input_duplicate {
            prepped.push(Prep::Ready(match_track(&line, &[])));
            continue;
        }

        if req.use_cache {
            if let Some(cached) = cache.entries.get(&line.normalized_key) {
                cache_hits += 1;
                let mut row = ResolvedTrackRow {
                    line_number: line.line_number,
                    raw: line.raw.clone(),
                    artist: line.artist.clone(),
                    title: line.title.clone(),
                    normalized_key: line.normalized_key.clone(),
                    status: RowStatus::Matched,
                    selected: Some(cached.selected.clone()),
                    alternatives: cached.alternatives.clone(),
                    skip_reason: None,
                    skip_message: None,
                    top_rejected: None,
                    included: true,
                    from_cache: true,
                    category: line.category.clone(),
                    video_alternatives: vec![],
                };
                mark_duplicate_in_playlist(&mut row, &existing_playlist_ids);
                prepped.push(Prep::Ready(row));
                continue;
            }
        }

        prepped.push(Prep::Search(line));
    }

    let mut rows: Vec<ResolvedTrackRow> = Vec::with_capacity(total);
    let existing = &existing_playlist_ids;
    let mut resolved_stream = stream::iter(prepped.into_iter().enumerate().map(|(idx, item)| {
        // Compute jitter outside async block because ThreadRng is !Send.
        let jitter_ms: u64 = if idx == 0 {
            0
        } else {
            rand::thread_rng().gen_range(120..240)
        };
        async move {
            let row = match item {
                Prep::Ready(r) => r,
                Prep::Search(line) => {
                    if jitter_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(jitter_ms)).await;
                    }
                    let query = format!("{} {}", line.artist, line.title);
                    let mut row = match provider.search_songs(&query).await {
                        Ok(candidates) => match_track(&line, &candidates),
                        Err(err) => {
                            let reason = SkipReason::SearchError(err.to_string());
                            ResolvedTrackRow {
                                line_number: line.line_number,
                                raw: line.raw.clone(),
                                artist: line.artist.clone(),
                                title: line.title.clone(),
                                normalized_key: line.normalized_key.clone(),
                                status: RowStatus::Skipped,
                                selected: None,
                                alternatives: vec![],
                                skip_message: Some(reason.human_message()),
                                skip_reason: Some(reason),
                                top_rejected: None,
                                included: false,
                                from_cache: false,
                                category: line.category.clone(),
                                video_alternatives: vec![],
                            }
                        }
                    };
                    if row.status == RowStatus::Skipped
                        && !matches!(
                            row.skip_reason,
                            Some(SkipReason::MissingSeparator | SkipReason::InputDuplicate)
                        )
                    {
                        row.video_alternatives =
                            fetch_video_alts_for_parsed(&line, provider, 2).await;
                    }
                    mark_duplicate_in_playlist(&mut row, existing);
                    row
                }
            };
            (idx, row)
        }
    }))
    .buffered(4);

    while let Some((idx, row)) = resolved_stream.next().await {
        emit(JobEvent::LineResolved {
            job_id: job_id.to_string(),
            completed: idx + 1,
            total,
            row: row.clone(),
        });
        rows.push(row);
    }

    // Optional 1-unit-per-50-tracks batch verification via YouTube Data API v3
    let mut verification_quota_used = 0u32;
    if req.verify_auto_generated {
        let mut ids_to_verify: Vec<String> = Vec::new();
        for row in &rows {
            if row.status == RowStatus::Matched {
                if let Some(sel) = &row.selected {
                    if sel.auto_generated_verified.is_none() {
                        ids_to_verify.push(sel.video_id.clone());
                    }
                }
            }
        }

        if !ids_to_verify.is_empty() {
            if let Ok(token) = ensure_valid_access_token(storage, yt).await {
                emit(JobEvent::VerifyingBatch {
                    job_id: job_id.to_string(),
                    count: ids_to_verify.len(),
                    message: format!(
                        "Verifying {} matched tracks against YouTube Data API...",
                        ids_to_verify.len()
                    ),
                });
                if let Ok((meta_map, used)) = yt.verify_art_tracks_batch(&token, &ids_to_verify).await
                {
                    verification_quota_used = used;
                    storage.record_quota_units(used);
                    for row in &mut rows {
                        if row.status != RowStatus::Matched {
                            continue;
                        }
                        if let Some(sel) = row.selected.as_mut() {
                            if let Some(meta) = meta_map.get(&sel.video_id) {
                                sel.channel_title = Some(meta.channel_title.clone());
                                sel.is_topic_channel = meta.is_topic_channel;
                                sel.auto_generated_verified = Some(meta.is_auto_generated);

                                if !meta.is_auto_generated && !meta.is_topic_channel {
                                    let reason = SkipReason::FailedAutoGeneratedCheck;
                                    row.status = RowStatus::Skipped;
                                    row.included = false;
                                    row.skip_message = Some(reason.human_message());
                                    row.skip_reason = Some(reason);
                                    if row.video_alternatives.is_empty() {
                                        if let Some(parsed) = parsed_by_line.get(&row.line_number) {
                                            row.video_alternatives =
                                                fetch_video_alts_for_parsed(parsed, provider, 2)
                                                    .await;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Update match cache with verified/matched entries and evict stale failing entries
    if req.use_cache {
        let now = now_epoch_secs();
        for row in &rows {
            if row.status == RowStatus::Matched && !row.from_cache {
                if let Some(sel) = &row.selected {
                    cache.entries.insert(
                        row.normalized_key.clone(),
                        MatchCacheEntry {
                            normalized_key: row.normalized_key.clone(),
                            cached_at_epoch: now,
                            selected: sel.clone(),
                            alternatives: row.alternatives.clone(),
                        },
                    );
                }
            } else if row.from_cache && row.status == RowStatus::Skipped {
                cache.entries.remove(&row.normalized_key);
            }
        }
        let _ = storage.save_match_cache(&cache);
    }

    let matched_count = rows.iter().filter(|r| r.status == RowStatus::Matched).count();
    let duplicate_in_playlist_count = rows
        .iter()
        .filter(|r| r.status == RowStatus::DuplicateInPlaylist)
        .count();
    let skipped_count = rows.iter().filter(|r| r.status == RowStatus::Skipped).count();

    ResolveResult {
        rows,
        summary: ResolveSummary {
            total_lines: total,
            matched_count,
            skipped_count,
            duplicate_in_playlist_count,
            cache_hits,
            verification_quota_used,
        },
    }
}

pub async fn resolve_single_line<P: InnerTubeSearchProvider>(
    line_number: usize,
    raw_line: &str,
    verify_auto_generated: bool,
    storage: &AppStorage,
    provider: &P,
    yt: &YouTubeApiClient,
) -> ResolvedTrackRow {
    let Some(parsed) = parse_single_line(line_number, raw_line) else {
        let reason = SkipReason::MissingSeparator;
        return ResolvedTrackRow {
            line_number,
            raw: raw_line.to_string(),
            artist: String::new(),
            title: raw_line.to_string(),
            normalized_key: String::new(),
            status: RowStatus::Skipped,
            selected: None,
            alternatives: vec![],
            skip_message: Some(reason.human_message()),
            skip_reason: Some(reason),
            top_rejected: None,
            included: false,
            from_cache: false,
            category: None,
            video_alternatives: vec![],
        };
    };

    if parsed.warning.is_some() {
        return match_track(&parsed, &[]);
    }

    let query = format!("{} {}", parsed.artist, parsed.title);
    let mut row = match provider.search_songs(&query).await {
        Ok(cands) => match_track(&parsed, &cands),
        Err(err) => {
            let reason = SkipReason::SearchError(err.to_string());
            ResolvedTrackRow {
                line_number: parsed.line_number,
                raw: parsed.raw.clone(),
                artist: parsed.artist.clone(),
                title: parsed.title.clone(),
                normalized_key: parsed.normalized_key.clone(),
                status: RowStatus::Skipped,
                selected: None,
                alternatives: vec![],
                skip_message: Some(reason.human_message()),
                skip_reason: Some(reason),
                top_rejected: None,
                included: false,
                from_cache: false,
                category: parsed.category.clone(),
                video_alternatives: vec![],
            }
        }
    };

    if verify_auto_generated && row.status == RowStatus::Matched {
        if let Some(sel) = row.selected.as_mut() {
            if let Ok(token) = ensure_valid_access_token(storage, yt).await {
                if let Ok((map, used)) = yt
                    .verify_art_tracks_batch(&token, &[sel.video_id.clone()])
                    .await
                {
                    storage.record_quota_units(used);
                    if let Some(meta) = map.get(&sel.video_id) {
                        sel.channel_title = Some(meta.channel_title.clone());
                        sel.is_topic_channel = meta.is_topic_channel;
                        sel.auto_generated_verified = Some(meta.is_auto_generated);
                        if !meta.is_auto_generated && !meta.is_topic_channel {
                            let reason = SkipReason::FailedAutoGeneratedCheck;
                            row.status = RowStatus::Skipped;
                            row.included = false;
                            row.skip_message = Some(reason.human_message());
                            row.skip_reason = Some(reason);
                        }
                    }
                }
            }
        }
    }

    if row.status == RowStatus::Skipped {
        row.video_alternatives = fetch_video_alts_for_parsed(&parsed, provider, 2).await;
    }

    row
}

pub async fn find_video_alternatives<P: InnerTubeSearchProvider>(
    raw_line: &str,
    provider: &P,
) -> Vec<TrackCandidate> {
    let Some(parsed) = parse_single_line(1, raw_line) else {
        return Vec::new();
    };
    if parsed.warning.is_some() {
        return Vec::new();
    }
    fetch_video_alts_for_parsed(&parsed, provider, 3).await
}

pub async fn publish_playlist_with_events<F>(
    job_id: &str,
    req: &PublishRequest,
    storage: &AppStorage,
    yt: &YouTubeApiClient,
    emit: F,
) -> Result<PublishResult, YouTubeApiError>
where
    F: Fn(JobEvent) + Send + Sync,
{
    let token = ensure_valid_access_token(storage, yt).await?;
    let total = req.tracks.len();
    let mut quota_used = 0u32;

    emit(JobEvent::Queued {
        job_id: job_id.to_string(),
        total,
        message: "Preparing target playlist on YouTube...".to_string(),
    });

    let (playlist_id, playlist_title, mode_str, privacy_str, mut existing_ids) = match &req.target {
        PublishTarget::NewPlaylist {
            title,
            description,
            privacy,
        } => {
            let clean_title = if title.trim().is_empty() {
                "YTM-Deck Playlist"
            } else {
                title.trim()
            };
            let (id, cost) = yt
                .create_playlist(&token, clean_title, description.trim(), *privacy)
                .await?;
            quota_used += cost;
            storage.record_quota_units(cost);
            (
                id,
                clean_title.to_string(),
                "new".to_string(),
                privacy.as_youtube_str().to_string(),
                HashSet::new(),
            )
        }
        PublishTarget::AppendExisting {
            playlist_id,
            playlist_title,
        } => {
            let (ids, cost) = yt.list_playlist_video_ids(&token, playlist_id).await?;
            quota_used += cost;
            storage.record_quota_units(cost);
            (
                playlist_id.clone(),
                playlist_title.clone(),
                "append".to_string(),
                "existing".to_string(),
                ids,
            )
        }
    };

    let run_id = Uuid::new_v4().to_string();
    let playlist_url = format!("https://music.youtube.com/playlist?list={playlist_id}");
    let mut track_results = Vec::with_capacity(total);
    let mut pending_tracks = Vec::new();
    let mut added_count = 0usize;
    let mut duplicate_skipped_count = 0usize;
    let mut quota_exhausted = false;

    for (idx, track) in req.tracks.iter().enumerate() {
        if quota_exhausted {
            pending_tracks.push(PendingResumeTrack {
                line_number: track.line_number,
                raw: track.raw.clone(),
                video_id: track.video_id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
            });
            track_results.push(PublishTrackResult {
                line_number: track.line_number,
                video_id: track.video_id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                status: "pending".to_string(),
                error: Some("Paused due to YouTube daily quota limit".to_string()),
            });
            continue;
        }

        if existing_ids.contains(&track.video_id) {
            duplicate_skipped_count += 1;
            emit(JobEvent::TrackDuplicateSkipped {
                job_id: job_id.to_string(),
                completed: idx + 1,
                total,
                video_id: track.video_id.clone(),
                title: track.title.clone(),
            });
            track_results.push(PublishTrackResult {
                line_number: track.line_number,
                video_id: track.video_id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                status: "duplicate_skipped".to_string(),
                error: None,
            });
            continue;
        }

        match yt
            .insert_playlist_item(&token, &playlist_id, &track.video_id)
            .await
        {
            Ok(cost) => {
                quota_used += cost;
                storage.record_quota_units(cost);
                existing_ids.insert(track.video_id.clone());
                added_count += 1;
                emit(JobEvent::TrackAdded {
                    job_id: job_id.to_string(),
                    completed: idx + 1,
                    total,
                    video_id: track.video_id.clone(),
                    title: track.title.clone(),
                });
                track_results.push(PublishTrackResult {
                    line_number: track.line_number,
                    video_id: track.video_id.clone(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    status: "added".to_string(),
                    error: None,
                });
                tokio::time::sleep(Duration::from_millis(140)).await;
            }
            Err(YouTubeApiError::QuotaExceeded) => {
                quota_exhausted = true;
                pending_tracks.push(PendingResumeTrack {
                    line_number: track.line_number,
                    raw: track.raw.clone(),
                    video_id: track.video_id.clone(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                });
                track_results.push(PublishTrackResult {
                    line_number: track.line_number,
                    video_id: track.video_id.clone(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    status: "pending".to_string(),
                    error: Some("YouTube daily quota exceeded".to_string()),
                });
            }
            Err(err) => {
                quota_used += 50;
                storage.record_quota_units(50);
                track_results.push(PublishTrackResult {
                    line_number: track.line_number,
                    video_id: track.video_id.clone(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    status: "failed".to_string(),
                    error: Some(err.to_string()),
                });
            }
        }
    }

    let pending_count = pending_tracks.len();
    let history_entry = RunHistoryEntry {
        id: run_id.clone(),
        created_at: Utc::now().to_rfc3339(),
        mode: mode_str,
        playlist_id: playlist_id.clone(),
        playlist_title: playlist_title.clone(),
        playlist_url: playlist_url.clone(),
        privacy: privacy_str,
        total_input_lines: total + req.skipped_lines.len(),
        added_count,
        duplicate_skipped_count,
        skipped_lines: req.skipped_lines.clone(),
        pending_tracks,
        quota_used,
        status: if quota_exhausted {
            "partial_quota".to_string()
        } else {
            "completed".to_string()
        },
    };
    let _ = storage.upsert_history(history_entry);

    if let Some(draft_id) = req.draft_id.as_deref() {
        if !quota_exhausted {
            let _ = storage.delete_draft(draft_id);
        }
    }

    if quota_exhausted {
        emit(JobEvent::QuotaExceeded {
            job_id: job_id.to_string(),
            added_count,
            pending_count,
            run_id: run_id.clone(),
            message: format!(
                "YouTube daily quota reached after adding {added_count} tracks. {pending_count} remaining tracks saved in History for resume."
            ),
        });
    }

    Ok(PublishResult {
        run_id,
        playlist_id,
        playlist_title,
        playlist_url,
        added_count,
        duplicate_skipped_count,
        pending_count,
        quota_used,
        quota_exhausted,
        track_results,
    })
}

pub async fn resume_publish_run<F>(
    job_id: &str,
    run_id: &str,
    storage: &AppStorage,
    yt: &YouTubeApiClient,
    emit: F,
) -> Result<PublishResult, YouTubeApiError>
where
    F: Fn(JobEvent) + Send + Sync,
{
    let history = storage.load_history();
    let entry = history
        .into_iter()
        .find(|h| h.id == run_id)
        .ok_or_else(|| YouTubeApiError::ApiError {
            status: 404,
            message: format!("Run '{run_id}' not found in history"),
        })?;

    let tracks: Vec<crate::models::PublishTrackInput> = entry
        .pending_tracks
        .iter()
        .map(|p| crate::models::PublishTrackInput {
            line_number: p.line_number,
            raw: p.raw.clone(),
            video_id: p.video_id.clone(),
            title: p.title.clone(),
            artist: p.artist.clone(),
        })
        .collect();

    let req = PublishRequest {
        target: PublishTarget::AppendExisting {
            playlist_id: entry.playlist_id,
            playlist_title: entry.playlist_title,
        },
        tracks,
        skipped_lines: entry.skipped_lines,
        draft_id: None,
    };

    publish_playlist_with_events(job_id, &req, storage, yt, emit).await
}

pub fn build_new_draft(
    id: Option<String>,
    name: String,
    description: String,
    privacy: crate::models::PlaylistPrivacy,
    append_playlist_id: Option<String>,
    append_playlist_title: Option<String>,
    raw_lines: String,
    owner_username: Option<String>,
) -> DraftPlaylist {
    DraftPlaylist {
        id: id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        name,
        description,
        privacy,
        append_playlist_id,
        append_playlist_title,
        raw_lines,
        updated_at: Utc::now().to_rfc3339(),
        owner_username: m3u::sanitize_owner_username(owner_username.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::innertube::InnerTubeError;
    use crate::models::{MusicVideoType, RawInnerTubeTrack};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    struct MockSlowProvider {
        in_flight: AtomicUsize,
        peak_in_flight: AtomicUsize,
    }

    impl InnerTubeSearchProvider for MockSlowProvider {
        async fn search_songs(&self, query: &str) -> Result<Vec<RawInnerTubeTrack>, InnerTubeError> {
            let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak_in_flight.fetch_max(cur, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            let title = query.split(' ').skip(2).collect::<Vec<_>>().join(" ");
            Ok(vec![RawInnerTubeTrack {
                video_id: format!("vid_{}", query.len()),
                title,
                artists: vec!["Daft Punk".to_string()],
                album: Some("Discovery".to_string()),
                duration_sec: Some(210),
                thumbnail_url: None,
                is_explicit: false,
                music_video_type: MusicVideoType::Atv,
                view_count: None,
                view_count_text: None,
            }])
        }

        async fn search_videos(&self, _query: &str) -> Result<Vec<RawInnerTubeTrack>, InnerTubeError> {
            Ok(Vec::new())
        }
    }

    #[tokio::test]
    async fn resolve_tracklist_runs_with_bounded_concurrency_and_ordered_output() {
        let dir = std::env::temp_dir().join(format!("ytm-deck-resolve-{}", Uuid::new_v4()));
        let storage = AppStorage::new(dir.clone());
        let provider = MockSlowProvider {
            in_flight: AtomicUsize::new(0),
            peak_in_flight: AtomicUsize::new(0),
        };
        let yt = YouTubeApiClient::new();
        let req = ResolveRequest {
            raw_lines: [
                "Daft Punk - One More Time",
                "Daft Punk - Aerodynamic",
                "Daft Punk - Digital Love",
                "Daft Punk - Harder Better Faster Stronger",
                "Daft Punk - Crescendolls",
                "Daft Punk - One More Time",
                "Missing Separator Line",
                "Daft Punk - Superheroes",
            ]
            .join("\n"),
            verify_auto_generated: false,
            use_cache: false,
            append_playlist_id: None,
        };

        let completed_seq: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        let res = resolve_tracklist_with_events("job-test", &req, &storage, &provider, &yt, |ev| {
            if let JobEvent::LineResolved { completed, .. } = ev {
                completed_seq.lock().unwrap().push(completed);
            }
        })
        .await;

        let peak = provider.peak_in_flight.load(Ordering::SeqCst);
        assert!(peak >= 2 && peak <= 4, "expected bounded concurrency 2..=4, got {peak}");
        assert_eq!(*completed_seq.lock().unwrap(), vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let line_numbers: Vec<usize> = res.rows.iter().map(|r| r.line_number).collect();
        assert_eq!(line_numbers, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(res.rows[5].skip_reason, Some(SkipReason::InputDuplicate));
        assert_eq!(res.rows[6].skip_reason, Some(SkipReason::MissingSeparator));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
