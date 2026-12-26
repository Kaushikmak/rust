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
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectDevice {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub is_active: bool,
    pub volume_percent: Option<u8>,
    pub supports_volume: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatState {
    Off,
    Context,
    Track,
}

#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub track: Option<Track>,
    pub is_playing: bool,
    pub progress_ms: u64,
    pub volume_percent: Option<u8>,
    pub shuffle_state: bool,
    pub repeat_state: RepeatState,
    pub device: Option<ConnectDevice>,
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

    async fn send_ok(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
    ) -> Result<reqwest::Response> {
        let token = self.ensure_token().await?;
        let mut req = self.http.request(method.clone(), url).bearer_auth(&token);
        if let Some(payload) = body {
            req = req.json(payload);
        } else if matches!(method, Method::PUT | Method::POST) {
            req = req.header(reqwest::header::CONTENT_LENGTH, 0);
        }
        let resp = req
            .send()
            .await
            .with_context(|| format!("HTTP request failed: {url}"))?;

        let resp = if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            let new_token = self.force_refresh().await?;
            let mut retry = self.http.request(method.clone(), url).bearer_auth(&new_token);
            if let Some(payload) = body {
                retry = retry.json(payload);
            } else if matches!(method, Method::PUT | Method::POST) {
                retry = retry.header(reqwest::header::CONTENT_LENGTH, 0);
            }
            retry
                .send()
                .await
                .with_context(|| format!("HTTP retry failed: {url}"))?
        } else {
            resp
        };

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            bail!("{}", format_api_error(status, &body));
        }
        Ok(resp)
    }

    async fn request_ok(&self, method: Method, url: &str, body: Option<&Value>) -> Result<()> {
        let _ = self.send_ok(method, url, body).await?;
        Ok(())
    }

    async fn request_json(&self, method: Method, url: &str) -> Result<Value> {
        let resp = self.send_ok(method, url, None).await?;
        if resp.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        let text = resp.text().await.unwrap_or_default();
        if text.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).context("invalid Spotify JSON response")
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
            if pages >= 100 {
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
            if pages >= 100 {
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
            if pages >= 100 {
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
        let mut out = Vec::new();
        let mut next = Some(format!("{API_BASE}/albums/{album_id}/tracks?limit=50"));
        let mut pages = 0;
        while let Some(url) = next.take() {
            if pages >= 100 {
                break;
            }
            pages += 1;
            let json = self.request_json(Method::GET, &url).await?;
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
            next = json["next"].as_str().map(ToOwned::to_owned);
        }
        Ok(out)
    }

    /// Spotify 2026 Dev Mode returns 403 on `/artists/{id}/top-tracks`;
    /// query `/search` by artist name instead so artist tracks stay playable.
    pub async fn artist_tracks(&self, artist_name: &str) -> Result<Vec<Track>> {
        let query = format!("artist:{artist_name}");
        let url = build_search_url_for(&query, "track");
        let json = self.request_json(Method::GET, &url).await?;
        let mut out = Vec::new();
        if let Some(items) = json["tracks"]["items"].as_array() {
            for item in items {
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
                let name = item["name"].as_str().unwrap_or("Unknown").to_string();
                results.artists.push(ArtistSummary { name });
            }
        }
        Ok(results)
    }

    pub async fn save_track(&self, track_uri: &str) -> Result<()> {
        let encoded = crate::auth::percent_encode(track_uri);
        let url = format!("{API_BASE}/me/library?uris={encoded}");
        self.request_ok(Method::PUT, &url, None).await
    }

    pub async fn playback_state(&self) -> Result<Option<PlaybackSnapshot>> {
        let url = format!("{API_BASE}/me/player");
        let json = self.request_json(Method::GET, &url).await?;
        Ok(parse_playback_snapshot(&json))
    }

    pub async fn devices(&self) -> Result<Vec<ConnectDevice>> {
        let url = format!("{API_BASE}/me/player/devices");
        let json = self.request_json(Method::GET, &url).await?;
        Ok(json["devices"]
            .as_array()
            .map(|arr| arr.iter().filter_map(parse_connect_device).collect())
            .unwrap_or_default())
    }

    pub async fn transfer_playback(&self, device_id: &str, play: bool) -> Result<()> {
        let url = format!("{API_BASE}/me/player");
        let body = serde_json::json!({
            "device_ids": [device_id],
            "play": play,
        });
        self.request_ok(Method::PUT, &url, Some(&body)).await
    }

    pub async fn play_uri(
        &self,
        uri: &str,
        position_ms: u32,
        device_id: Option<&str>,
    ) -> Result<()> {
        let url = with_device_id(format!("{API_BASE}/me/player/play"), device_id);
        let body = serde_json::json!({
            "uris": [uri],
            "position_ms": position_ms,
        });
        self.request_ok(Method::PUT, &url, Some(&body)).await
    }

    pub async fn resume(&self, device_id: Option<&str>) -> Result<()> {
        let url = with_device_id(format!("{API_BASE}/me/player/play"), device_id);
        self.request_ok(Method::PUT, &url, None).await
    }

    pub async fn pause(&self, device_id: Option<&str>) -> Result<()> {
        let url = with_device_id(format!("{API_BASE}/me/player/pause"), device_id);
        self.request_ok(Method::PUT, &url, None).await
    }

    pub async fn next_track(&self, device_id: Option<&str>) -> Result<()> {
        let url = with_device_id(format!("{API_BASE}/me/player/next"), device_id);
        self.request_ok(Method::POST, &url, None).await
    }

    pub async fn prev_track(&self, device_id: Option<&str>) -> Result<()> {
        let url = with_device_id(format!("{API_BASE}/me/player/previous"), device_id);
        self.request_ok(Method::POST, &url, None).await
    }

    pub async fn seek(&self, position_ms: u32, device_id: Option<&str>) -> Result<()> {
        let url = with_device_id(
            format!("{API_BASE}/me/player/seek?position_ms={position_ms}"),
            device_id,
        );
        self.request_ok(Method::PUT, &url, None).await
    }

    pub async fn set_volume(&self, pct: u8, device_id: Option<&str>) -> Result<()> {
        let vol = pct.min(100);
        let url = with_device_id(
            format!("{API_BASE}/me/player/volume?volume_percent={vol}"),
            device_id,
        );
        self.request_ok(Method::PUT, &url, None).await
    }

    pub async fn set_shuffle(&self, enabled: bool, device_id: Option<&str>) -> Result<()> {
        let url = with_device_id(
            format!("{API_BASE}/me/player/shuffle?state={enabled}"),
            device_id,
        );
        self.request_ok(Method::PUT, &url, None).await
    }

    pub async fn set_repeat(&self, state: RepeatState, device_id: Option<&str>) -> Result<()> {
        let s = match state {
            RepeatState::Off => "off",
            RepeatState::Context => "context",
            RepeatState::Track => "track",
        };
        let url = with_device_id(
            format!("{API_BASE}/me/player/repeat?state={s}"),
            device_id,
        );
        self.request_ok(Method::PUT, &url, None).await
    }
}

pub fn parse_connect_device(v: &Value) -> Option<ConnectDevice> {
    let id = v["id"].as_str()?.to_string();
    let name = v["name"].as_str().unwrap_or("Unknown Device").to_string();
    let device_type = v["type"].as_str().unwrap_or("Device").to_string();
    let is_active = v["is_active"].as_bool().unwrap_or(false);
    let volume_percent = v["volume_percent"]
        .as_u64()
        .map(|n| n.min(100) as u8);
    let supports_volume = v["supports_volume"].as_bool().unwrap_or(true);
    Some(ConnectDevice {
        id,
        name,
        device_type,
        is_active,
        volume_percent,
        supports_volume,
    })
}

pub fn parse_playback_snapshot(v: &Value) -> Option<PlaybackSnapshot> {
    if v.is_null() || !v.is_object() {
        return None;
    }
    let track = v["item"].is_object().then(|| parse_track_obj(&v["item"])).flatten();
    let is_playing = v["is_playing"].as_bool().unwrap_or(false);
    let progress_ms = v["progress_ms"].as_u64().unwrap_or(0);
    let device = v["device"].is_object().then(|| parse_connect_device(&v["device"])).flatten();
    let volume_percent = device.as_ref().and_then(|d| d.volume_percent);
    let shuffle_state = v["shuffle_state"].as_bool().unwrap_or(false);
    let repeat_state = match v["repeat_state"].as_str() {
        Some("context") => RepeatState::Context,
        Some("track") => RepeatState::Track,
        _ => RepeatState::Off,
    };
    Some(PlaybackSnapshot {
        track,
        is_playing,
        progress_ms,
        volume_percent,
        shuffle_state,
        repeat_state,
        device,
    })
}

fn build_search_url(query: &str) -> String {
    build_search_url_for(query, "track,album,artist")
}

fn build_search_url_for(query: &str, types: &str) -> String {
    let encoded = crate::auth::percent_encode(query.trim());
    format!("{API_BASE}/search?q={encoded}&type={types}&limit={SEARCH_LIMIT}")
}

fn with_device_id(url: String, device_id: Option<&str>) -> String {
    let Some(id) = device_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return url;
    };
    let sep = if url.contains('?') { '&' } else { '?' };
    let encoded = crate::auth::percent_encode(id);
    format!("{url}{sep}device_id={encoded}")
}

fn format_api_error(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = json["error"]["message"].as_str().map(str::trim) {
            if !msg.is_empty() {
                let single_line = msg.split_whitespace().collect::<Vec<_>>().join(" ");
                if let Some(reason) = json["error"]["reason"]
                    .as_str()
                    .map(str::trim)
                    .filter(|r| !r.is_empty() && !single_line.contains(r))
                {
                    return format!("Spotify API {status}: {single_line} ({reason})");
                }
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

/// Picks the ~300px cover image for clean dominant-color k-means extraction.
pub fn pick_cover_url(images: &Value) -> Option<String> {
    let arr = images.as_array()?;
    let medium = arr
        .iter()
        .filter_map(|img| {
            let url = img["url"].as_str().map(str::trim).filter(|s| !s.is_empty())?;
            let width = img["width"].as_u64().unwrap_or(0);
            (width >= 150).then_some((width, url))
        })
        .min_by_key(|(w, _)| *w)
        .map(|(_, url)| url.to_string());
    if medium.is_some() {
        return medium;
    }
    arr.iter().find_map(|img| {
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
        let with_reason = "{\"error\":{\"status\":404,\"message\":\"Not found.\",\"reason\":\"NO_ACTIVE_DEVICE\"}}";
        assert_eq!(
            format_api_error(reqwest::StatusCode::NOT_FOUND, with_reason),
            "Spotify API 404 Not Found: Not found. (NO_ACTIVE_DEVICE)"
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

    #[test]
    fn with_device_id_appends_encoded_param() {
        assert_eq!(
            with_device_id(
                "https://api.spotify.com/v1/me/player/seek?position_ms=1000".to_string(),
                Some("abc 123")
            ),
            "https://api.spotify.com/v1/me/player/seek?position_ms=1000&device_id=abc%20123"
        );
        assert_eq!(
            with_device_id("https://api.spotify.com/v1/me/player/pause".to_string(), Some("id1")),
            "https://api.spotify.com/v1/me/player/pause?device_id=id1"
        );
        assert_eq!(
            with_device_id("https://api.spotify.com/v1/me/player/pause".to_string(), None),
            "https://api.spotify.com/v1/me/player/pause"
        );
    }

    #[test]
    fn parses_connect_playback_snapshot() {
        let payload = json!({
            "is_playing": true,
            "progress_ms": 42000,
            "shuffle_state": true,
            "repeat_state": "context",
            "device": {
                "id": "dev-1",
                "name": "Pixel 9",
                "type": "Smartphone",
                "is_active": true,
                "volume_percent": 65
            },
            "item": {
                "id": "abc",
                "uri": "spotify:track:abc",
                "name": "Synced Song",
                "artists": [{"name": "Daft Punk"}],
                "album": {
                    "name": "Discovery",
                    "images": [{"url": "https://i.scdn.co/small", "width": 64}]
                },
                "duration_ms": 200000
            }
        });
        let snap = parse_playback_snapshot(&payload).expect("snapshot");
        assert!(snap.is_playing);
        assert_eq!(snap.progress_ms, 42_000);
        assert!(snap.shuffle_state);
        assert_eq!(snap.repeat_state, RepeatState::Context);
        assert_eq!(snap.volume_percent, Some(65));
        assert_eq!(snap.device.unwrap().name, "Pixel 9");
        let track = snap.track.unwrap();
        assert_eq!(track.title, "Synced Song");
        assert!(parse_playback_snapshot(&Value::Null).is_none());
    }
}
