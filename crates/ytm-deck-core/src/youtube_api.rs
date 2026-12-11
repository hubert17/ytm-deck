use crate::models::{
    ChannelProfile, PlaylistPrivacy, YouTubePlaylistItemSummary, YouTubePlaylistSummary,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use thiserror::Error;
use url::Url;

const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const YOUTUBE_API_BASE: &str = "https://www.googleapis.com/youtube/v3";
pub const YOUTUBE_SCOPE: &str = "https://www.googleapis.com/auth/youtube";

#[derive(Debug, Error)]
pub enum YouTubeApiError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("YouTube API quota exceeded")]
    QuotaExceeded,
    #[error("Google OAuth token expired or revoked ({0})")]
    TokenExpired(String),
    #[error("Google OAuth configuration error: {0}")]
    AuthConfig(String),
    #[error("YouTube API error ({status}): {message}")]
    ApiError { status: u16, message: String },
}

#[derive(Debug, Clone)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub expires_in: i64,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VideoVerificationMeta {
    pub channel_title: String,
    pub is_topic_channel: bool,
    pub is_auto_generated: bool,
}

pub fn generate_pkce_pair() -> PkcePair {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    PkcePair {
        verifier,
        challenge,
    }
}

pub fn build_authorization_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> Result<String, YouTubeApiError> {
    let mut url = Url::parse(GOOGLE_AUTH_ENDPOINT)
        .map_err(|e| YouTubeApiError::AuthConfig(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", YOUTUBE_SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", state)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

#[derive(Clone)]
pub struct YouTubeApiClient {
    http: reqwest::Client,
}

impl Default for YouTubeApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl YouTubeApiClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http }
    }

    pub async fn exchange_authorization_code(
        &self,
        client_id: &str,
        client_secret: &str,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<TokenResponse, YouTubeApiError> {
        let resp = self
            .http
            .post(GOOGLE_TOKEN_ENDPOINT)
            .form(&[
                ("client_id", client_id),
                ("client_secret", client_secret),
                ("code", code),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
                ("code_verifier", code_verifier),
            ])
            .send()
            .await?;

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(YouTubeApiError::ApiError {
                status: status.as_u16(),
                message: body,
            });
        }
        serde_json::from_str(&body).map_err(|e| YouTubeApiError::ApiError {
            status: 500,
            message: format!("Invalid token JSON: {e}"),
        })
    }

    pub async fn refresh_access_token(
        &self,
        client_id: &str,
        client_secret: &str,
        refresh_token: &str,
    ) -> Result<TokenResponse, YouTubeApiError> {
        let resp = self
            .http
            .post(GOOGLE_TOKEN_ENDPOINT)
            .form(&[
                ("client_id", client_id),
                ("client_secret", client_secret),
                ("refresh_token", refresh_token),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await?;

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            if body.contains("invalid_grant") || status.as_u16() == 400 || status.as_u16() == 401 {
                return Err(YouTubeApiError::TokenExpired(
                    "Refresh token expired or revoked. Please reconnect Google.".to_string(),
                ));
            }
            return Err(YouTubeApiError::ApiError {
                status: status.as_u16(),
                message: body,
            });
        }
        serde_json::from_str(&body).map_err(|e| YouTubeApiError::ApiError {
            status: 500,
            message: format!("Invalid refresh JSON: {e}"),
        })
    }

    fn classify_api_error(status: u16, body: &str) -> YouTubeApiError {
        if status == 401 {
            return YouTubeApiError::TokenExpired("Access token unauthorized".to_string());
        }
        if status == 403 && (body.contains("quotaExceeded") || body.contains("dailyLimitExceeded"))
        {
            return YouTubeApiError::QuotaExceeded;
        }
        YouTubeApiError::ApiError {
            status,
            message: body.chars().take(400).collect(),
        }
    }

    pub async fn get_authenticated_channel(
        &self,
        access_token: &str,
    ) -> Result<ChannelProfile, YouTubeApiError> {
        let resp = self
            .http
            .get(format!("{YOUTUBE_API_BASE}/channels"))
            .bearer_auth(access_token)
            .query(&[("part", "snippet"), ("mine", "true")])
            .send()
            .await?;

        let status = resp.status().as_u16();
        let text = resp.text().await?;
        let status_ok = status < 400;
        if !status_ok {
            return Err(Self::classify_api_error(status, &text));
        }
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| YouTubeApiError::ApiError {
                status,
                message: format!("Invalid YouTube API JSON: {e}"),
            })?;

        let Some(first) = json
            .get("items")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
        else {
            return Err(YouTubeApiError::ApiError {
                status: 404,
                message: "No YouTube channel found on this Google account".to_string(),
            });
        };

        let channel_id = first
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let title = first
            .pointer("/snippet/title")
            .and_then(|v| v.as_str())
            .unwrap_or("YouTube Channel")
            .to_string();
        let thumbnail_url = first
            .pointer("/snippet/thumbnails/default/url")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned);

        Ok(ChannelProfile {
            channel_id,
            title,
            thumbnail_url,
        })
    }

    pub async fn verify_art_tracks_batch(
        &self,
        access_token: &str,
        video_ids: &[String],
    ) -> Result<(HashMap<String, VideoVerificationMeta>, u32), YouTubeApiError> {
        let mut out = HashMap::new();
        let mut quota_used = 0u32;

        for chunk in video_ids.chunks(50) {
            let joined = chunk.join(",");
            let resp = self
                .http
                .get(format!("{YOUTUBE_API_BASE}/videos"))
                .bearer_auth(access_token)
                .query(&[("part", "snippet"), ("id", joined.as_str())])
                .send()
                .await?;

            quota_used += 1;
            let status = resp.status().as_u16();
            let text = resp.text().await?;
            if status >= 400 {
                return Err(Self::classify_api_error(status, &text));
            }
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| YouTubeApiError::ApiError {
                    status,
                    message: format!("Invalid YouTube API JSON: {e}"),
                })?;

            if let Some(items) = json.get("items").and_then(|v| v.as_array()) {
                for item in items {
                    let vid = item
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if vid.is_empty() {
                        continue;
                    }
                    let channel_title = item
                        .pointer("/snippet/channelTitle")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let description = item
                        .pointer("/snippet/description")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();

                    let is_topic_channel = channel_title.ends_with(" - Topic");
                    let is_auto_generated = description.contains("Auto-generated by YouTube")
                        || description.contains("Provided to YouTube by");

                    out.insert(
                        vid,
                        VideoVerificationMeta {
                            channel_title,
                            is_topic_channel,
                            is_auto_generated,
                        },
                    );
                }
            }
        }

        Ok((out, quota_used))
    }

    pub async fn list_my_playlists(
        &self,
        access_token: &str,
    ) -> Result<(Vec<YouTubePlaylistSummary>, u32), YouTubeApiError> {
        let mut playlists = Vec::new();
        let mut page_token: Option<String> = None;
        let mut quota_used = 0u32;

        for _ in 0..10 {
            let mut req = self
                .http
                .get(format!("{YOUTUBE_API_BASE}/playlists"))
                .bearer_auth(access_token)
                .query(&[
                    ("part", "snippet,contentDetails,status"),
                    ("mine", "true"),
                    ("maxResults", "50"),
                ]);
            if let Some(tok) = page_token.as_deref() {
                req = req.query(&[("pageToken", tok)]);
            }

            let resp = req.send().await?;
            quota_used += 1;
            let status = resp.status().as_u16();
            let text = resp.text().await?;
            if status >= 400 {
                return Err(Self::classify_api_error(status, &text));
            }
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| YouTubeApiError::ApiError {
                    status,
                    message: format!("Invalid YouTube API JSON: {e}"),
                })?;

            if let Some(items) = json.get("items").and_then(|v| v.as_array()) {
                for item in items {
                    let id = item
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if id.is_empty() {
                        continue;
                    }
                    let title = item
                        .pointer("/snippet/title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Untitled")
                        .to_string();
                    let description = item
                        .pointer("/snippet/description")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let privacy_status = item
                        .pointer("/status/privacyStatus")
                        .and_then(|v| v.as_str())
                        .unwrap_or("private")
                        .to_string();
                    let item_count = item
                        .pointer("/contentDetails/itemCount")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as u32;
                    let thumbnail_url = item
                        .pointer("/snippet/thumbnails/medium/url")
                        .or_else(|| item.pointer("/snippet/thumbnails/default/url"))
                        .and_then(|v| v.as_str())
                        .map(ToOwned::to_owned);
                    let published_at = item
                        .pointer("/snippet/publishedAt")
                        .and_then(|v| v.as_str())
                        .map(ToOwned::to_owned);
                    let url = format!("https://music.youtube.com/playlist?list={id}");

                    playlists.push(YouTubePlaylistSummary {
                        id,
                        title,
                        description,
                        privacy_status,
                        item_count,
                        thumbnail_url,
                        published_at,
                        url,
                    });
                }
            }

            page_token = json
                .get("nextPageToken")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            if page_token.is_none() {
                break;
            }
        }

        Ok((playlists, quota_used))
    }

    pub async fn list_playlist_items(
        &self,
        access_token: &str,
        playlist_id: &str,
    ) -> Result<(Vec<YouTubePlaylistItemSummary>, u32), YouTubeApiError> {
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        let mut quota_used = 0u32;

        for _ in 0..100 {
            let mut req = self
                .http
                .get(format!("{YOUTUBE_API_BASE}/playlistItems"))
                .bearer_auth(access_token)
                .query(&[
                    ("part", "snippet,contentDetails"),
                    ("playlistId", playlist_id),
                    ("maxResults", "50"),
                ]);
            if let Some(tok) = page_token.as_deref() {
                req = req.query(&[("pageToken", tok)]);
            }

            let resp = req.send().await?;
            quota_used += 1;
            let status = resp.status().as_u16();
            let text = resp.text().await?;
            if status >= 400 {
                return Err(Self::classify_api_error(status, &text));
            }
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| YouTubeApiError::ApiError {
                    status,
                    message: format!("Invalid YouTube API JSON: {e}"),
                })?;

            if let Some(items) = json.get("items").and_then(|v| v.as_array()) {
                for item in items {
                    let video_id = item
                        .pointer("/contentDetails/videoId")
                        .or_else(|| item.pointer("/snippet/resourceId/videoId"))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if video_id.is_empty() {
                        continue;
                    }
                    let title = item
                        .pointer("/snippet/title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown")
                        .to_string();
                    let channel_title = item
                        .pointer("/snippet/videoOwnerChannelTitle")
                        .or_else(|| item.pointer("/snippet/channelTitle"))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let thumbnail_url = item
                        .pointer("/snippet/thumbnails/medium/url")
                        .or_else(|| item.pointer("/snippet/thumbnails/default/url"))
                        .and_then(|v| v.as_str())
                        .map(ToOwned::to_owned);
                    let position = item
                        .pointer("/snippet/position")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(out.len() as u64) as u32;

                    out.push(YouTubePlaylistItemSummary {
                        video_id,
                        title,
                        channel_title,
                        thumbnail_url,
                        position,
                    });
                }
            }

            page_token = json
                .get("nextPageToken")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            if page_token.is_none() {
                break;
            }
        }

        Ok((out, quota_used))
    }

    pub async fn list_playlist_video_ids(
        &self,
        access_token: &str,
        playlist_id: &str,
    ) -> Result<(HashSet<String>, u32), YouTubeApiError> {
        let (items, quota) = self.list_playlist_items(access_token, playlist_id).await?;
        let ids = items.into_iter().map(|i| i.video_id).collect();
        Ok((ids, quota))
    }

    pub async fn create_playlist(
        &self,
        access_token: &str,
        title: &str,
        description: &str,
        privacy: PlaylistPrivacy,
    ) -> Result<(String, u32), YouTubeApiError> {
        let body = json!({
            "snippet": {
                "title": title,
                "description": description,
            },
            "status": {
                "privacyStatus": privacy.as_youtube_str(),
            }
        });

        let resp = self
            .http
            .post(format!("{YOUTUBE_API_BASE}/playlists"))
            .bearer_auth(access_token)
            .query(&[("part", "snippet,status")])
            .json(&body)
            .send()
            .await?;

        let status = resp.status().as_u16();
        let text = resp.text().await?;
        let status_ok = status < 400;
        if !status_ok {
            return Err(Self::classify_api_error(status, &text));
        }
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| YouTubeApiError::ApiError {
                status,
                message: format!("Invalid YouTube API JSON: {e}"),
            })?;

        let id = json
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| YouTubeApiError::ApiError {
                status: 500,
                message: "Playlist creation response missing id".to_string(),
            })?
            .to_string();

        Ok((id, 50))
    }

    pub async fn insert_playlist_item(
        &self,
        access_token: &str,
        playlist_id: &str,
        video_id: &str,
    ) -> Result<u32, YouTubeApiError> {
        let body = json!({
            "snippet": {
                "playlistId": playlist_id,
                "resourceId": {
                    "kind": "youtube#video",
                    "videoId": video_id,
                }
            }
        });

        let resp = self
            .http
            .post(format!("{YOUTUBE_API_BASE}/playlistItems"))
            .bearer_auth(access_token)
            .query(&[("part", "snippet")])
            .json(&body)
            .send()
            .await?;

        let status = resp.status().as_u16();
        if status >= 400 {
            let text = resp.text().await.unwrap_or_default();
            return Err(Self::classify_api_error(status, &text));
        }

        Ok(50)
    }
}
