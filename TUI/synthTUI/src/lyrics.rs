use crate::spotify::Track;
use anyhow::Result;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum LyricsState {
    Idle,
    Loading(String),
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
    Instrumental,
    NotFound(String),
}

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(default)]
    instrumental: bool,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

pub async fn fetch_lyrics(track: &Track) -> Result<LyricsState> {
    let client = reqwest::Client::builder()
        .user_agent("synthTUI/0.1.0 (https://github.com/tastytaco/synthTUI)")
        .build()?;

    let primary_artist = track.artist.split(',').next().unwrap_or(&track.artist).trim();
    let duration_secs = track.duration_ms / 1000;

    let get_resp = client
        .get("https://lrclib.net/api/get")
        .query(&[
            ("track_name", track.title.as_str()),
            ("artist_name", primary_artist),
            ("album_name", track.album.as_str()),
            ("duration", &duration_secs.to_string()),
        ])
        .send()
        .await;

    if let Ok(resp) = get_resp {
        if resp.status().is_success() {
            if let Ok(data) = resp.json::<LrcLibResponse>().await {
                return Ok(into_state(data, &track.title));
            }
        }
    }

    // Fallback fuzzy search on LRCLIB when exact match misses.
    let search_resp = client
        .get("https://lrclib.net/api/search")
        .query(&[
            ("track_name", track.title.as_str()),
            ("artist_name", primary_artist),
        ])
        .send()
        .await?;

    if search_resp.status().is_success() {
        let items: Vec<LrcLibResponse> = search_resp.json().await.unwrap_or_default();
        if let Some(best) = items
            .into_iter()
            .find(|i| i.synced_lyrics.is_some())
            .or_else(|| None)
        {
            return Ok(into_state(best, &track.title));
        }
    }

    Ok(LyricsState::NotFound(format!(
        "No lyrics found for \"{}\"",
        track.title
    )))
}

fn into_state(data: LrcLibResponse, title: &str) -> LyricsState {
    if data.instrumental {
        return LyricsState::Instrumental;
    }
    if let Some(synced) = data.synced_lyrics {
        let parsed = parse_lrc(&synced);
        if !parsed.is_empty() {
            return LyricsState::Synced(parsed);
        }
    }
    if let Some(plain) = data.plain_lyrics {
        let lines: Vec<String> = plain.lines().map(ToOwned::to_owned).collect();
        if !lines.is_empty() {
            return LyricsState::Plain(lines);
        }
    }
    LyricsState::NotFound(format!("No lyrics found for \"{title}\""))
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(ms) = parse_timestamp(tag) {
                timestamps.push(ms);
                rest = &rest[close + 1..];
            } else {
                break;
            }
        }
        let text = rest.trim().to_string();
        for time_ms in timestamps {
            lines.push(LyricLine {
                time_ms,
                text: text.clone(),
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

fn parse_timestamp(tag: &str) -> Option<u64> {
    let (min_s, sec_s) = tag.split_once(':')?;
    let mins: u64 = min_s.parse().ok()?;
    let (secs, frac_ms) = if let Some((s, f)) = sec_s.split_once('.') {
        let secs: u64 = s.parse().ok()?;
        let ms = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        };
        (secs, ms)
    } else {
        (sec_s.parse().ok()?, 0)
    };
    Some(mins * 60_000 + secs * 1_000 + frac_ms)
}

pub fn active_lyric_index(lines: &[LyricLine], position_ms: u64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let idx = lines.partition_point(|l| l.time_ms <= position_ms);
    idx.checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_syncs_lrc_timestamps() {
        let sample = "[00:12.34] Hello world\n[00:05.5] Intro\n[00:20.123] Chorus\n[ar:Artist]";
        let parsed = parse_lrc(sample);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].time_ms, 5_500);
        assert_eq!(parsed[0].text, "Intro");
        assert_eq!(parsed[1].time_ms, 12_340);
        assert_eq!(parsed[2].time_ms, 20_123);

        assert_eq!(active_lyric_index(&parsed, 1_000), None);
        assert_eq!(active_lyric_index(&parsed, 5_500), Some(0));
        assert_eq!(active_lyric_index(&parsed, 15_000), Some(1));
        assert_eq!(active_lyric_index(&parsed, 99_000), Some(2));
    }
}
