use crate::auth::{StoredToken, refresh_web_token};
use anyhow::{Context, Result, bail};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;

const API_BASE: &str = "https://api.spotify.com/v1";
// Spotify 2026 Dev Mode caps /v1/search limit at 10 (returns 400 "Invalid limit" above 10).
const SEARCH_LIMIT: u8 = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub is_liked: bool,
}

#[derive(Debug, Clone)]
pub struct AlbumSummary {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub year: String,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ArtistSummary {
    pub id: String,
    pub name: String,
    pub followers: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
}

#[derive(Clone)]
pub struct SpotifyClient {
    http: reqwest::Client,
    client_id: String,
    token: Arc<Mutex<StoredToken>>,
}

impl SpotifyClient {
    pub fn new(client_id: String, token: StoredToken) -> Self {
        Self {
            http: reqwest::Client::new(),
            client_id,
            token: Arc::new(Mutex::new(token)),
        }
    }

    async fn ensure_token(&self) -> Result<String> {
        let mut guard = self.token.lock().await;
        if guard.is_expired() {
            if let Some(refresh) = guard.refresh_token.clone() {
                let refreshed = refresh_web_token(&self.client_id, &refresh).await?;
                *guard = refreshed;
            }
        }
        Ok(guard.access_token.clone())
    }

    async fn force_refresh(&self) -> Result<String> {
        let mut guard = self.token.lock().await;
        let Some(refresh) = guard.refresh_token.clone() else {
            bail!("Session expired and no refresh token available; re-run with --login");
        };
        let refreshed = refresh_web_token(&self.client_id, &refresh).await?;
        *guard = refreshed;
        Ok(guard.access_token.clone())
    }

    async fn request_json(&self, method: Method, url: &str) -> Result<Value> {
        let token = self.ensure_token().await?;
        let resp = self
            .http
            .request(method.clone(), url)
            .bearer_auth(&token)
            .send()
            .await
            .with_context(|| format!("HTTP request failed: {url}"))?;

        let resp = if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            let new_token = self.force_refresh().await?;
            self.http
                .request(method, url)
                .bearer_auth(&new_token)
                .send()
                .await
                .with_context(|| format!("HTTP retry failed: {url}"))?
        } else {
            resp
        };

        let status = resp.status();
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            bail!("{}", format_api_error(status, &body));
        }
        let text = resp.text().await.unwrap_or_default();
        if text.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).context("invalid Spotify JSON response")
    }

    pub async fn me_display_name(&self) -> Result<String> {
        let json = self.request_json(Method::GET, &format!("{API_BASE}/me")).await?;
        Ok(json["display_name"]
            .as_str()
            .or_else(|| json["id"].as_str())
            .unwrap_or("Spotify User")
            .to_string())
    }

    pub async fn playlists(&self) -> Result<Vec<PlaylistSummary>> {
        let mut out = vec![PlaylistSummary {
            id: "__liked__".to_string(),
            name: "♥ Liked Songs".to_string(),
            is_liked: true,
        }];

        let mut next = Some(format!("{API_BASE}/me/playlists?limit=50"));
        let mut pages = 0;
        while let Some(url) = next.take() {
            if pages >= 5 {
                break;
            }
            pages += 1;
            let json = self.request_json(Method::GET, &url).await?;
            if let Some(items) = json["items"].as_array() {
                for item in items {
                    let Some(id) = item["id"].as_str() else {
                        continue;
                    };
                    let name = item["name"].as_str().unwrap_or("Untitled").to_string();
                    out.push(PlaylistSummary {
                        id: id.to_string(),
                        name,
                        is_liked: false,
                    });
                }
            }
            next = json["next"].as_str().map(ToOwned::to_owned);
        }
        Ok(out)
    }

    pub async fn liked_tracks(&self) -> Result<Vec<Track>> {
        let mut out = Vec::new();
        let mut next = Some(format!("{API_BASE}/me/tracks?limit=50"));
        let mut pages = 0;
        while let Some(url) = next.take() {
            if pages >= 4 {
                break;
            }
            pages += 1;
            let json = self.request_json(Method::GET, &url).await?;
            out.extend(parse_playlist_items(&json));
            next = json["next"].as_str().map(ToOwned::to_owned);
        }
        Ok(out)
    }

    pub async fn playlist_tracks(&self, playlist_id: &str) -> Result<Vec<Track>> {
        // Spotify 2026 API prefers /items; fall back to /tracks if needed.
        let primary = format!("{API_BASE}/playlists/{playlist_id}/items?limit=50");
        let json = match self.request_json(Method::GET, &primary).await {
            Ok(v) => v,
            Err(e) if e.to_string().contains("404") || e.to_string().contains("400") => {
                let fallback = format!("{API_BASE}/playlists/{playlist_id}/tracks?limit=50");
                self.request_json(Method::GET, &fallback).await?
            }
            Err(e) => return Err(e),
        };

        let mut out = parse_playlist_items(&json);
        let mut next = json["next"].as_str().map(ToOwned::to_owned);
        let mut pages = 1;
        while let Some(url) = next.take() {
            if pages >= 4 {
                break;
            }
            pages += 1;
            let page = self.request_json(Method::GET, &url).await?;
            out.extend(parse_playlist_items(&page));
            next = page["next"].as_str().map(ToOwned::to_owned);
        }
        Ok(out)
    }

    pub async fn album_tracks(
        &self,
        album_id: &str,
        album_name: &str,
        cover_url: Option<&str>,
    ) -> Result<Vec<Track>> {
        let url = format!("{API_BASE}/albums/{album_id}/tracks?limit=50");
        let json = self.request_json(Method::GET, &url).await?;
        let mut out = Vec::new();
        if let Some(items) = json["items"].as_array() {
            for item in items {
                if let Some(mut track) = parse_track_obj(item) {
                    if track.album.is_empty() {
                        track.album = album_name.to_string();
                    }
                    if track.cover_url.is_none() {
                        track.cover_url = cover_url.map(ToOwned::to_owned);
                    }
                    out.push(track);
                }
            }
        }
        Ok(out)
    }

    pub async fn artist_top_tracks(&self, artist_id: &str) -> Result<Vec<Track>> {
        let url = format!("{API_BASE}/artists/{artist_id}/top-tracks");
        let json = self.request_json(Method::GET, &url).await?;
        let mut out = Vec::new();
        if let Some(tracks) = json["tracks"].as_array() {
            for item in tracks {
                if let Some(t) = parse_track_obj(item) {
                    out.push(t);
                }
            }
        }
        Ok(out)
    }

    pub async fn search(&self, query: &str) -> Result<SearchResults> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(SearchResults::default());
        }
        let url = build_search_url(trimmed);
        let json = self.request_json(Method::GET, &url).await?;

        let mut results = SearchResults::default();
        if let Some(items) = json["tracks"]["items"].as_array() {
            for item in items {
                if let Some(track) = parse_track_obj(item) {
                    results.tracks.push(track);
                }
            }
        }
        if let Some(items) = json["albums"]["items"].as_array() {
            for item in items {
                let Some(id) = item["id"].as_str() else {
                    continue;
                };
                let name = item["name"].as_str().unwrap_or("Untitled").to_string();
                let artist = join_artists(&item["artists"]);
                let year = item["release_date"]
                    .as_str()
                    .and_then(|s| s.get(..4))
                    .unwrap_or("")
                    .to_string();
                let cover_url = pick_cover_url(&item["images"]);
                results.albums.push(AlbumSummary {
                    id: id.to_string(),
                    name,
                    artist,
                    year,
                    cover_url,
                });
            }
        }
        if let Some(items) = json["artists"]["items"].as_array() {
            for item in items {
                let Some(id) = item["id"].as_str() else {
                    continue;
                };
                let name = item["name"].as_str().unwrap_or("Unknown").to_string();
                let followers = item["followers"]["total"].as_u64().unwrap_or(0);
                results.artists.push(ArtistSummary {
                    id: id.to_string(),
                    name,
                    followers,
                });
            }
        }
        Ok(results)
    }

    pub async fn save_track(&self, track_uri: &str) -> Result<()> {
        let encoded = crate::auth::percent_encode(track_uri);
        let url = format!("{API_BASE}/me/library?uris={encoded}");
        self.request_json(Method::PUT, &url).await?;
        Ok(())
    }
}

fn build_search_url(query: &str) -> String {
    let encoded = crate::auth::percent_encode(query);
    format!("{API_BASE}/search?q={encoded}&type=track,album,artist&limit={SEARCH_LIMIT}")
}

fn format_api_error(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = json["error"]["message"].as_str().map(str::trim) {
            if !msg.is_empty() {
                let single_line = msg.split_whitespace().collect::<Vec<_>>().join(" ");
                return format!("Spotify API {status}: {single_line}");
            }
        }
    }
    let single_line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.is_empty() {
        format!("Spotify API {status}")
    } else {
        format!("Spotify API {status}: {single_line}")
    }
}

pub fn parse_playlist_items(json: &Value) -> Vec<Track> {
    let mut out = Vec::new();
    if let Some(items) = json["items"].as_array() {
        for entry in items {
            // 2026 `/items` schema may wrap under `item`; legacy `/tracks` wraps under `track`.
            let inner = if entry["item"].is_object() {
                &entry["item"]
            } else if entry["track"].is_object() {
                &entry["track"]
            } else {
                entry
            };
            if let Some(track) = parse_track_obj(inner) {
                out.push(track);
            }
        }
    }
    out
}

fn parse_track_obj(v: &Value) -> Option<Track> {
    let id = v["id"].as_str()?;
    let uri = v["uri"].as_str().unwrap_or("").to_string();
    let uri = if uri.is_empty() {
        format!("spotify:track:{id}")
    } else {
        uri
    };
    if !uri.starts_with("spotify:track:") {
        return None;
    }
    let title = v["name"].as_str().unwrap_or("Unknown Track").to_string();
    let artist = join_artists(&v["artists"]);
    let album = v["album"]["name"].as_str().unwrap_or("").to_string();
    let duration_ms = v["duration_ms"].as_u64().unwrap_or(0) as u32;
    let cover_url = pick_cover_url(&v["album"]["images"]);
    Some(Track {
        id: id.to_string(),
        uri,
        title,
        artist,
        album,
        duration_ms,
        cover_url,
    })
}

/// Picks the smallest image with width >= 150px (typically 300x300 from Spotify's
/// `[640, 300, 64]` list), falling back to the last non-empty URL.
pub fn pick_cover_url(images: &Value) -> Option<String> {
    let arr = images.as_array()?;
    let best = arr
        .iter()
        .filter_map(|img| {
            let url = img["url"].as_str().map(str::trim).filter(|s| !s.is_empty())?;
            let width = img["width"].as_u64().unwrap_or(0);
            (width >= 150).then_some((width, url))
        })
        .min_by_key(|(w, _)| *w)
        .map(|(_, url)| url.to_string());
    if best.is_some() {
        return best;
    }
    arr.iter().rev().find_map(|img| {
        img["url"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    })
}

fn join_artists(v: &Value) -> String {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a["name"].as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_both_2026_item_and_legacy_track_wrappers() {
        let payload = json!({
            "items": [
                {
                    "item": {
                        "id": "111",
                        "uri": "spotify:track:111",
                        "name": "New Schema Song",
                        "artists": [{"name": "Alice"}, {"name": "Bob"}],
                        "album": {
                            "name": "Future",
                            "images": [
                                {"url": "https://i.scdn.co/image/640", "width": 640},
                                {"url": "https://i.scdn.co/image/300", "width": 300},
                                {"url": "https://i.scdn.co/image/64", "width": 64}
                            ]
                        },
                        "duration_ms": 200000
                    }
                },
                {
                    "track": {
                        "id": "222",
                        "uri": "spotify:track:222",
                        "name": "Legacy Schema Song",
                        "artists": [{"name": "Carol"}],
                        "album": {"name": "Past"},
                        "duration_ms": 180000
                    }
                }
            ]
        });

        let tracks = parse_playlist_items(&payload);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "New Schema Song");
        assert_eq!(tracks[0].artist, "Alice, Bob");
        assert_eq!(tracks[1].title, "Legacy Schema Song");
        assert_eq!(tracks[1].duration_ms, 180000);
        assert_eq!(
            tracks[0].cover_url.as_deref(),
            Some("https://i.scdn.co/image/300")
        );
        assert_eq!(tracks[1].cover_url, None);
    }

    #[test]
    fn pick_cover_url_prefers_smallest_ge_150_with_fallback() {
        let images = json!([
            {"url": "https://example.com/640.jpg", "width": 640},
            {"url": "https://example.com/300.jpg", "width": 300},
            {"url": "https://example.com/64.jpg", "width": 64}
        ]);
        assert_eq!(
            pick_cover_url(&images).as_deref(),
            Some("https://example.com/300.jpg")
        );

        let small_only = json!([
            {"url": "https://example.com/64a.jpg", "width": 64},
            {"url": "https://example.com/64b.jpg", "width": 64}
        ]);
        assert_eq!(
            pick_cover_url(&small_only).as_deref(),
            Some("https://example.com/64b.jpg")
        );

        assert_eq!(pick_cover_url(&json!([])), None);
    }

    #[test]
    fn search_url_caps_limit_at_ten() {
        let url = build_search_url("daft punk");
        assert!(url.contains("q=daft%20punk"));
        assert!(url.contains("type=track,album,artist"));
        assert!(url.ends_with("&limit=10"));
    }

    #[test]
    fn api_error_formatter_extracts_message_single_line() {
        let json_body = "{\n  \"error\": {\n    \"status\": 400,\n    \"message\": \"Invalid limit\"\n  }\n}";
        assert_eq!(
            format_api_error(reqwest::StatusCode::BAD_REQUEST, json_body),
            "Spotify API 400 Bad Request: Invalid limit"
        );
        assert_eq!(
            format_api_error(reqwest::StatusCode::BAD_GATEWAY, "upstream\n  timeout"),
            "Spotify API 502 Bad Gateway: upstream timeout"
        );
        assert_eq!(
            format_api_error(reqwest::StatusCode::NOT_FOUND, "   "),
            "Spotify API 404 Not Found"
        );
    }
}
