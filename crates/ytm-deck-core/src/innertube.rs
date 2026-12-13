use crate::models::{MusicVideoType, RawInnerTubeTrack};
use rand::Rng;
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;
use thiserror::Error;

const INNERTUBE_SEARCH_URL: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const INNERTUBE_SONGS_PARAMS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D";
const INNERTUBE_VIDEOS_PARAMS: &str = "EgWKAQIQAWoKEAkQBRAKEAMQBA%3D%3D";

#[derive(Debug, Error)]
pub enum InnerTubeError {
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("InnerTube returned HTTP {status}: {body}")]
    ApiStatus { status: u16, body: String },
}

pub trait InnerTubeSearchProvider: Send + Sync {
    fn search_songs(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<RawInnerTubeTrack>, InnerTubeError>> + Send;

    fn search_videos(
        &self,
        query: &str,
    ) -> impl Future<Output = Result<Vec<RawInnerTubeTrack>, InnerTubeError>> + Send;
}

#[derive(Clone)]
pub struct InnerTubeClient {
    http: reqwest::Client,
}

impl Default for InnerTubeClient {
    fn default() -> Self {
        Self::new()
    }
}

impl InnerTubeClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http }
    }

    async fn search_with_params_once(
        &self,
        query: &str,
        params: &str,
    ) -> Result<Vec<RawInnerTubeTrack>, InnerTubeError> {
        let payload = json!({
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": "1.20250101.01.00",
                    "hl": "en",
                    "gl": "US"
                }
            },
            "query": query,
            "params": params
        });

        let resp = self
            .http
            .post(INNERTUBE_SEARCH_URL)
            .header("Content-Type", "application/json")
            .header("Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .header("X-Origin", "https://music.youtube.com")
            .json(&payload)
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(InnerTubeError::ApiStatus {
                status: status.as_u16(),
                body: body.chars().take(240).collect(),
            });
        }

        let json: Value = resp.json().await?;
        Ok(parse_innertube_search_response(&json))
    }

    async fn search_with_params(
        &self,
        query: &str,
        params: &str,
    ) -> Result<Vec<RawInnerTubeTrack>, InnerTubeError> {
        let mut attempt = 0u32;
        loop {
            match self.search_with_params_once(query, params).await {
                Ok(tracks) => return Ok(tracks),
                Err(err) => {
                    let retryable = match &err {
                        InnerTubeError::Http(e) => e.is_timeout() || e.is_connect(),
                        InnerTubeError::ApiStatus { status, .. } => {
                            *status == 429 || *status >= 500
                        }
                    };
                    if !retryable || attempt >= 2 {
                        return Err(err);
                    }
                    attempt += 1;
                    let jitter_ms: u64 = rand::thread_rng().gen_range(120..320);
                    let backoff_ms = 400u64 * (1u64 << attempt) + jitter_ms;
                    tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                }
            }
        }
    }
}

impl InnerTubeSearchProvider for InnerTubeClient {
    async fn search_songs(&self, query: &str) -> Result<Vec<RawInnerTubeTrack>, InnerTubeError> {
        self.search_with_params(query, INNERTUBE_SONGS_PARAMS).await
    }

    async fn search_videos(&self, query: &str) -> Result<Vec<RawInnerTubeTrack>, InnerTubeError> {
        self.search_with_params(query, INNERTUBE_VIDEOS_PARAMS).await
    }
}

pub fn parse_innertube_search_response(root: &Value) -> Vec<RawInnerTubeTrack> {
    let mut results = Vec::new();

    let Some(tabs) = root
        .pointer("/contents/tabbedSearchResultsRenderer/tabs")
        .and_then(Value::as_array)
    else {
        return results;
    };

    for tab in tabs {
        let Some(sections) = tab
            .pointer("/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array)
        else {
            continue;
        };

        for section in sections {
            let Some(items) = section
                .pointer("/musicShelfRenderer/contents")
                .and_then(Value::as_array)
            else {
                continue;
            };

            for item in items {
                if let Some(renderer) = item.get("musicResponsiveListItemRenderer") {
                    if let Some(track) = parse_responsive_item(renderer) {
                        results.push(track);
                    }
                }
            }
        }
    }

    results
}

fn parse_responsive_item(renderer: &Value) -> Option<RawInnerTubeTrack> {
    let video_id = renderer
        .pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId")
        .and_then(Value::as_str)
        .or_else(|| {
            renderer
                .pointer("/playlistItemData/videoId")
                .and_then(Value::as_str)
        })
        .or_else(|| {
            renderer
                .pointer("/navigationEndpoint/watchEndpoint/videoId")
                .and_then(Value::as_str)
        })?
        .trim()
        .to_string();

    if video_id.is_empty() {
        return None;
    }

    let video_type_str = renderer
        .pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")
        .and_then(Value::as_str)
        .or_else(|| {
            renderer
                .pointer("/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")
                .and_then(Value::as_str)
        })
        .unwrap_or("");

    let music_video_type = MusicVideoType::from_api_str(video_type_str);

    let flex_columns = renderer.get("flexColumns").and_then(Value::as_array)?;
    let title = flex_columns
        .first()
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array)
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .collect::<String>()
        })
        .unwrap_or_default()
        .trim()
        .to_string();

    if title.is_empty() {
        return None;
    }

    let mut artists: Vec<String> = Vec::new();
    let mut album: Option<String> = None;
    let mut duration_sec: Option<u32> = None;
    let mut view_count: Option<u64> = None;
    let mut view_count_text: Option<String> = None;

    if let Some(meta_runs) = flex_columns
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array)
    {
        for run in meta_runs {
            let text = run.get("text").and_then(Value::as_str).unwrap_or("").trim();
            if text.is_empty()
                || text == "•"
                || text == ","
                || text == "&"
                || text == "Song"
                || text == "Video"
            {
                continue;
            }

            if let Some(page_type) = run
                .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
                .and_then(Value::as_str)
            {
                match page_type {
                    "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" => {
                        if !artists.iter().any(|a| a.eq_ignore_ascii_case(text)) {
                            artists.push(text.to_string());
                        }
                        continue;
                    }
                    "MUSIC_PAGE_TYPE_ALBUM" => {
                        album = Some(text.to_string());
                        continue;
                    }
                    _ => {}
                }
            }

            if let Some(views) = parse_view_count_text(text) {
                view_count = Some(views);
                view_count_text = Some(text.to_string());
                continue;
            }

            if let Some(parsed_dur) = parse_duration_text(text) {
                duration_sec = Some(parsed_dur);
                continue;
            }
        }

        // Fallback when InnerTube returns unlinked plain artist text in runs[0]
        if artists.is_empty() {
            let candidates: Vec<String> = meta_runs
                .iter()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|t| {
                    !t.is_empty()
                        && *t != "•"
                        && *t != ","
                        && *t != "&"
                        && *t != "Song"
                        && *t != "Video"
                        && parse_view_count_text(t).is_none()
                        && parse_duration_text(t).is_none()
                })
                .map(ToOwned::to_owned)
                .collect();
            if let Some(first) = candidates.first() {
                artists.push(first.clone());
            }
            if album.is_none() && candidates.len() >= 2 {
                album = Some(candidates[1].clone());
            }
        }
    }

    let thumbnail_url = renderer
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url").and_then(Value::as_str))
        .map(ToOwned::to_owned);

    let is_explicit = renderer
        .get("badges")
        .and_then(Value::as_array)
        .map(|badges| {
            badges.iter().any(|b| {
                b.pointer("/musicInlineBadgeRenderer/icon/iconType")
                    .and_then(Value::as_str)
                    == Some("MUSIC_EXPLICIT_BADGE")
            })
        })
        .unwrap_or(false);

    Some(RawInnerTubeTrack {
        video_id,
        title,
        artists,
        album,
        duration_sec,
        thumbnail_url,
        is_explicit,
        music_video_type,
        view_count,
        view_count_text,
    })
}

pub fn parse_view_count_text(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let num_part = lower
        .strip_suffix(" views")
        .or_else(|| lower.strip_suffix(" view"))
        .or_else(|| lower.strip_suffix(" plays"))
        .or_else(|| lower.strip_suffix(" play"))?
        .trim();
    if num_part.is_empty() {
        return None;
    }

    let (digits_raw, multiplier) = if let Some(prefix) = num_part.strip_suffix('b') {
        (prefix.trim(), 1_000_000_000.0_f64)
    } else if let Some(prefix) = num_part.strip_suffix('m') {
        (prefix.trim(), 1_000_000.0_f64)
    } else if let Some(prefix) = num_part.strip_suffix('k') {
        (prefix.trim(), 1_000.0_f64)
    } else {
        let plain = num_part.replace(',', "");
        return plain.parse::<u64>().ok();
    };

    let clean = digits_raw.replace(',', "");
    let val = clean.parse::<f64>().ok()?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    Some((val * multiplier).round() as u64)
}

pub fn parse_duration_text(raw: &str) -> Option<u32> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    if parts.len() == 2 {
        let m: u32 = parts[0].parse().ok()?;
        let s: u32 = parts[1].parse().ok()?;
        if s < 60 {
            return m.checked_mul(60)?.checked_add(s);
        }
    } else if parts.len() == 3 {
        let h: u32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        let s: u32 = parts[2].parse().ok()?;
        if m < 60 && s < 60 {
            return h
                .checked_mul(3600)?
                .checked_add(m.checked_mul(60)?)?
                .checked_add(s);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_atv_and_omv_from_innertube_fixture() {
        let fixture = json!({
            "contents": {
                "tabbedSearchResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [
                                                {
                                                    "musicResponsiveListItemRenderer": {
                                                        "playlistItemData": { "videoId": "atv_vid_1" },
                                                        "thumbnail": {
                                                            "musicThumbnailRenderer": {
                                                                "thumbnail": {
                                                                    "thumbnails": [
                                                                        { "url": "https://lh3.googleusercontent.com/small" },
                                                                        { "url": "https://lh3.googleusercontent.com/large" }
                                                                    ]
                                                                }
                                                            }
                                                        },
                                                        "overlay": {
                                                            "musicItemThumbnailOverlayRenderer": {
                                                                "content": {
                                                                    "musicPlayButtonRenderer": {
                                                                        "playNavigationEndpoint": {
                                                                            "watchEndpoint": {
                                                                                "videoId": "atv_vid_1",
                                                                                "watchEndpointMusicSupportedConfigs": {
                                                                                    "watchEndpointMusicConfig": {
                                                                                        "musicVideoType": "MUSIC_VIDEO_TYPE_ATV"
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        "flexColumns": [
                                                            {
                                                                "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": { "runs": [{ "text": "Instant Crush" }] }
                                                                }
                                                            },
                                                            {
                                                                "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": {
                                                                        "runs": [
                                                                            {
                                                                                "text": "Daft Punk",
                                                                                "navigationEndpoint": {
                                                                                    "browseEndpoint": {
                                                                                        "browseEndpointContextSupportedConfigs": {
                                                                                            "browseEndpointContextMusicConfig": {
                                                                                                "pageType": "MUSIC_PAGE_TYPE_ARTIST"
                                                                                            }
                                                                                        }
                                                                                    }
                                                                                }
                                                                            },
                                                                            { "text": " • " },
                                                                            {
                                                                                "text": "Random Access Memories",
                                                                                "navigationEndpoint": {
                                                                                    "browseEndpoint": {
                                                                                        "browseEndpointContextSupportedConfigs": {
                                                                                            "browseEndpointContextMusicConfig": {
                                                                                                "pageType": "MUSIC_PAGE_TYPE_ALBUM"
                                                                                            }
                                                                                        }
                                                                                    }
                                                                                }
                                                                            },
                                                                            { "text": " • " },
                                                                            { "text": "5:37" }
                                                                        ]
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                },
                                                {
                                                    "musicResponsiveListItemRenderer": {
                                                        "playlistItemData": { "videoId": "omv_vid_2" },
                                                        "overlay": {
                                                            "musicItemThumbnailOverlayRenderer": {
                                                                "content": {
                                                                    "musicPlayButtonRenderer": {
                                                                        "playNavigationEndpoint": {
                                                                            "watchEndpoint": {
                                                                                "videoId": "omv_vid_2",
                                                                                "watchEndpointMusicSupportedConfigs": {
                                                                                    "watchEndpointMusicConfig": {
                                                                                        "musicVideoType": "MUSIC_VIDEO_TYPE_OMV"
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        "flexColumns": [
                                                            {
                                                                "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": { "runs": [{ "text": "Instant Crush (Video)" }] }
                                                                }
                                                            },
                                                            {
                                                                "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": { "runs": [{ "text": "Daft Punk" }, { "text": " • " }, { "text": "5:40" }] }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                }
                                            ]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });

        let parsed = parse_innertube_search_response(&fixture);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].video_id, "atv_vid_1");
        assert_eq!(parsed[0].music_video_type, MusicVideoType::Atv);
        assert_eq!(parsed[0].artists, vec!["Daft Punk"]);
        assert_eq!(parsed[0].album.as_deref(), Some("Random Access Memories"));
        assert_eq!(parsed[0].duration_sec, Some(337));
        assert_eq!(
            parsed[0].thumbnail_url.as_deref(),
            Some("https://lh3.googleusercontent.com/large")
        );

        assert_eq!(parsed[1].video_id, "omv_vid_2");
        assert_eq!(parsed[1].music_video_type, MusicVideoType::Omv);
    }

    #[test]
    fn parse_duration_text_handles_overflow_without_panicking() {
        assert_eq!(parse_duration_text("3:45"), Some(225));
        assert_eq!(parse_duration_text("1:02:03"), Some(3723));
        assert_eq!(parse_duration_text("99999999:00"), None);
        assert_eq!(parse_duration_text("9999999:00:00"), None);
    }

    #[test]
    fn parses_view_counts_and_video_tab_items() {
        assert_eq!(parse_view_count_text("42M views"), Some(42_000_000));
        assert_eq!(parse_view_count_text("1.8M views"), Some(1_800_000));
        assert_eq!(parse_view_count_text("350K views"), Some(350_000));
        assert_eq!(parse_view_count_text("12,345 views"), Some(12_345));
        assert_eq!(parse_view_count_text("45M plays"), Some(45_000_000));
        assert_eq!(parse_view_count_text("3:45"), None);

        let fixture = json!({
            "contents": {
                "tabbedSearchResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [
                                                {
                                                    "musicResponsiveListItemRenderer": {
                                                        "playlistItemData": { "videoId": "omv_vid_99" },
                                                        "overlay": {
                                                            "musicItemThumbnailOverlayRenderer": {
                                                                "content": {
                                                                    "musicPlayButtonRenderer": {
                                                                        "playNavigationEndpoint": {
                                                                            "watchEndpoint": {
                                                                                "videoId": "omv_vid_99",
                                                                                "watchEndpointMusicSupportedConfigs": {
                                                                                    "watchEndpointMusicConfig": {
                                                                                        "musicVideoType": "MUSIC_VIDEO_TYPE_OMV"
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        },
                                                        "flexColumns": [
                                                            {
                                                                "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": { "runs": [{ "text": "Don't Know What To Do (Official Video)" }] }
                                                                }
                                                            },
                                                            {
                                                                "musicResponsiveListItemFlexColumnRenderer": {
                                                                    "text": {
                                                                        "runs": [
                                                                            { "text": "Ric Segreto" },
                                                                            { "text": " • " },
                                                                            { "text": "14M views" },
                                                                            { "text": " • " },
                                                                            { "text": "4:02" }
                                                                        ]
                                                                    }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                }
                                            ]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });

        let parsed = parse_innertube_search_response(&fixture);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].video_id, "omv_vid_99");
        assert_eq!(parsed[0].music_video_type, MusicVideoType::Omv);
        assert_eq!(parsed[0].artists, vec!["Ric Segreto"]);
        assert_eq!(parsed[0].view_count, Some(14_000_000));
        assert_eq!(parsed[0].view_count_text.as_deref(), Some("14M views"));
        assert_eq!(parsed[0].duration_sec, Some(242));
        assert_eq!(parsed[0].album, None);
    }
}
