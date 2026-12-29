use crate::{config::Config, spotify::Track};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Serialize, Deserialize)]
enum CachedLyrics {
    Synced(Vec<LyricLine>),
    Plain(Vec<String>),
    NotFound(String),
}

fn cache_file_path(dir: &Path, track_id: &str) -> Option<PathBuf> {
    if track_id.trim().is_empty() {
        return None;
    }
    let sanitized: String = track_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(dir.join(format!("{sanitized}.json")))
}

fn load_cached_lyrics_from(dir: &Path, track_id: &str) -> Option<LyricsState> {
    let path = cache_file_path(dir, track_id)?;
    let raw = fs::read_to_string(path).ok()?;
    let cached: CachedLyrics = serde_json::from_str(&raw).ok()?;
    Some(match cached {
        CachedLyrics::Synced(lines) => LyricsState::Synced(lines),
        CachedLyrics::Plain(lines) => LyricsState::Plain(lines),
        CachedLyrics::NotFound(msg) => LyricsState::NotFound(msg),
    })
}

fn save_cached_lyrics_to(dir: &Path, track_id: &str, state: &LyricsState) {
    let cached = match state {
        LyricsState::Synced(lines) => CachedLyrics::Synced(lines.clone()),
        LyricsState::Plain(lines) => CachedLyrics::Plain(lines.clone()),
        LyricsState::NotFound(msg) => CachedLyrics::NotFound(msg.clone()),
        LyricsState::Idle | LyricsState::Loading(_) | LyricsState::Instrumental => return,
    };
    let Some(path) = cache_file_path(dir, track_id) else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Ok(json) = serde_json::to_string(&cached) {
        let _ = fs::write(path, json);
    }
}

pub fn load_cached_lyrics(track_id: &str) -> Option<LyricsState> {
    load_cached_lyrics_from(&Config::lyrics_cache_dir(), track_id)
}

pub fn save_cached_lyrics(track_id: &str, state: &LyricsState) {
    save_cached_lyrics_to(&Config::lyrics_cache_dir(), track_id, state);
}

#[derive(Debug, Clone, Deserialize)]
struct LrcLibResponse {
    #[serde(default)]
    instrumental: bool,
    #[serde(default, rename = "trackName")]
    track_name: String,
    #[serde(default, rename = "artistName")]
    artist_name: String,
    #[serde(default, rename = "albumName")]
    album_name: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

const VERSION_TAGS: &[&str] = &[
    "live",
    "remix",
    "acoustic",
    "slowed",
    "sped up",
    "nightcore",
    "karaoke",
    "cover",
    "reverb",
    "unplugged",
    "extended",
];

fn normalize_text(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean_title(title: &str) -> String {
    let mut s = title.trim();
    if let Some((base, _)) = s.split_once(" (") {
        s = base.trim();
    }
    if let Some((base, _)) = s.split_once(" - ") {
        s = base.trim();
    }
    s.to_string()
}

fn has_version_mismatch(cand_title: &str, spotify_title: &str) -> bool {
    let c = normalize_text(cand_title);
    let s = normalize_text(spotify_title);
    VERSION_TAGS
        .iter()
        .any(|tag| c.contains(tag) != s.contains(tag))
}

fn score_candidate(cand: &LrcLibResponse, track: &Track) -> i32 {
    let mut score = 0i32;
    let synced_lines = cand
        .synced_lyrics
        .as_deref()
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    let plain_lines = cand
        .plain_lyrics
        .as_deref()
        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    let has_synced = synced_lines > 0;
    let has_plain = plain_lines > 0;

    if has_synced {
        score += 1000;
        // Penalize stub/truncated synced uploads vs full lyrics for normal-length songs.
        if track.duration_ms > 60_000 && synced_lines < 10 {
            score -= 600;
        }
        if plain_lines >= 12 && synced_lines * 2 < plain_lines {
            score -= 450;
        }
        score += (synced_lines.min(40) * 3) as i32;
    } else if has_plain {
        score += 200;
        if track.duration_ms > 60_000 && plain_lines < 8 {
            score -= 200;
        }
        score += (plain_lines.min(40) * 2) as i32;
    } else if cand.instrumental {
        score += 100;
    } else {
        score -= 500;
    }

    if let Some(d) = cand.duration {
        let diff = (d - track.duration_ms as f64 / 1000.0).abs();
        score += if diff <= 0.15 {
            500
        } else if diff <= 0.5 {
            360
        } else if diff <= 1.0 {
            220
        } else if diff <= 2.5 {
            100
        } else if diff <= 5.0 {
            0
        } else if diff <= 12.0 {
            -220
        } else {
            -500
        };
        // Exact sub-second durations (e.g. 306.216 vs 306.0) usually match Spotify masters tighter.
        if (d - d.round()).abs() > 0.01 {
            score += 40;
        }
    }

    let target_title = normalize_text(&track.title);
    let cand_title = normalize_text(&cand.track_name);
    if !cand_title.is_empty() && cand_title == target_title {
        score += 120;
    } else if !cand_title.is_empty()
        && normalize_text(&clean_title(&cand.track_name)) == normalize_text(&clean_title(&track.title))
    {
        score += 70;
    }

    let primary_artist = normalize_text(track.artist.split(',').next().unwrap_or(&track.artist));
    let cand_artist = normalize_text(&cand.artist_name);
    if !primary_artist.is_empty() && cand_artist.contains(&primary_artist) {
        score += 120;
    }

    let target_album = normalize_text(&track.album);
    let cand_album = normalize_text(&cand.album_name);
    if !target_album.is_empty() && !cand_album.is_empty() && cand_album == target_album {
        score += 80;
    }

    if has_version_mismatch(&cand.track_name, &track.title) {
        score -= 350;
    }

    // Prefer lyrics matching the track title's script (avoids unreadable RTL/combining glyphs
    // when a Romanized upload exists for the same song).
    let lyrics_text = cand
        .synced_lyrics
        .as_deref()
        .or(cand.plain_lyrics.as_deref())
        .unwrap_or("");
    if is_mostly_latin(&track.title) && !lyrics_text.is_empty() && is_mostly_latin(lyrics_text) {
        score += 35;
    }

    score
}

fn is_mostly_latin(s: &str) -> bool {
    let mut alpha = 0usize;
    let mut latin = 0usize;
    for c in s.chars() {
        if c.is_alphabetic() {
            alpha += 1;
            if c.is_ascii_alphabetic() {
                latin += 1;
            }
        }
    }
    alpha == 0 || latin * 2 >= alpha
}

fn pick_best_candidate(candidates: Vec<LrcLibResponse>, track: &Track) -> Option<LrcLibResponse> {
    candidates
        .into_iter()
        .max_by_key(|c| score_candidate(c, track))
        .filter(|c| score_candidate(c, track) > -200)
}

pub async fn fetch_lyrics(track: &Track) -> Result<LyricsState> {
    let client = reqwest::Client::builder()
        .user_agent("synthTUI/0.1.0 (https://github.com/tastytaco/synthTUI)")
        .build()?;

    let primary_artist = track.artist.split(',').next().unwrap_or(&track.artist).trim();
    let duration_secs = (track.duration_ms as f64 / 1000.0).round() as u32;
    let mut candidates: Vec<LrcLibResponse> = Vec::new();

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
                candidates.push(data);
            }
        }
    }

    // Always also search so we pick the tightest sub-second master match (not just /get's rounded hit).
    let mut titles_to_try = vec![track.title.clone()];
    let cleaned = clean_title(&track.title);
    if !cleaned.is_empty() && cleaned != track.title.trim() {
        titles_to_try.push(cleaned);
    }

    for q_title in titles_to_try {
        if let Ok(resp) = client
            .get("https://lrclib.net/api/search")
            .query(&[
                ("track_name", q_title.as_str()),
                ("artist_name", primary_artist),
            ])
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(items) = resp.json::<Vec<LrcLibResponse>>().await {
                    candidates.extend(items);
                }
            }
        }
    }

    // Fallback: if no synced lyrics matched (e.g. composer vs singer mismatch), try title + artist via ?q=
    let has_any_synced = candidates.iter().any(|c| {
        c.synced_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    });
    if !has_any_synced {
        let base_title = clean_title(&track.title);
        let q = if base_title.is_empty() {
            track.title.clone()
        } else {
            base_title
        };
        if let Ok(resp) = client
            .get("https://lrclib.net/api/search")
            .query(&[("q", q.as_str())])
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(items) = resp.json::<Vec<LrcLibResponse>>().await {
                    candidates.extend(items);
                }
            }
        }
    }

    if let Some(best) = pick_best_candidate(candidates, track) {
        return Ok(into_state(best, &track.title));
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
        let lines: Vec<String> = plain.lines().map(sanitize_lyric_line).collect();
        if !lines.is_empty() {
            return LyricsState::Plain(lines);
        }
    }
    LyricsState::NotFound(format!("No lyrics found for \"{title}\""))
}

/// Keeps all real language characters (Devanagari, Arabic, CJK, Cyrillic, emoji, etc.)
/// while stripping invisible BiDi/zero-width controls and orphaned leading combining marks
/// that render as dotted-circle ghost glyphs (`◌ा`) in terminals.
pub fn sanitize_lyric_line(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| {
            !matches!(
                c,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
                    | '\u{FFFD}'
            ) && (!c.is_control() || c == ' ')
        })
        .collect();
    let trimmed = cleaned.trim();
    trimmed
        .trim_start_matches(is_combining_mark)
        .trim()
        .to_string()
}

pub fn has_combining_marks(text: &str) -> bool {
    text.chars().any(is_combining_mark)
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x0900..=0x0903
            | 0x093A..=0x094F
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0981..=0x0983
            | 0x09BC..=0x09CD
            | 0x0A01..=0x0A03
            | 0x0A3C..=0x0A51
            | 0x0B82..=0x0BCD
            | 0x0C00..=0x0C03
            | 0x0C3E..=0x0C56
            | 0x064B..=0x065F
            | 0x0670
    )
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
        let text = sanitize_lyric_line(rest);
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

    #[test]
    fn ranks_exact_studio_duration_over_live_version() {
        let track = Track {
            id: "t1".to_string(),
            uri: "spotify:track:t1".to_string(),
            title: "Midnight City".to_string(),
            artist: "M83".to_string(),
            album: "Hurry Up, We're Dreaming".to_string(),
            duration_ms: 243_000,
            cover_url: None,
        };
        let wrong_live = LrcLibResponse {
            instrumental: false,
            track_name: "Midnight City (Live)".to_string(),
            artist_name: "M83".to_string(),
            album_name: "Live".to_string(),
            duration: Some(265.0),
            synced_lyrics: Some("[00:01.00] Live intro".to_string()),
            plain_lyrics: None,
        };
        let right_studio = LrcLibResponse {
            instrumental: false,
            track_name: "Midnight City".to_string(),
            artist_name: "M83".to_string(),
            album_name: "Hurry Up, We're Dreaming".to_string(),
            duration: Some(243.4),
            synced_lyrics: Some("[00:01.00] Waiting in a car".to_string()),
            plain_lyrics: None,
        };
        let best = pick_best_candidate(vec![wrong_live, right_studio], &track).unwrap();
        assert_eq!(best.track_name, "Midnight City");
        assert!(best.synced_lyrics.unwrap().contains("Waiting in a car"));
    }

    #[test]
    fn prefers_exact_subsecond_duration_master_over_rounded_hit() {
        let track = Track {
            id: "jts".to_string(),
            uri: "spotify:track:jts".to_string(),
            title: "Jo Tere Sang".to_string(),
            artist: "Jeet Gannguli".to_string(),
            album: "Blood Money".to_string(),
            duration_ms: 306_173,
            cover_url: None,
        };
        let rounded = LrcLibResponse {
            instrumental: false,
            track_name: "Jo Tere Sang".to_string(),
            artist_name: "Jeet Gannguli".to_string(),
            album_name: "Blood Money".to_string(),
            duration: Some(306.0),
            synced_lyrics: Some("[00:14.16] Rounded".to_string()),
            plain_lyrics: None,
        };
        let exact = LrcLibResponse {
            instrumental: false,
            track_name: "Jo Tere Sang".to_string(),
            artist_name: "Jeet Gannguli".to_string(),
            album_name: "Blood Money".to_string(),
            duration: Some(306.216),
            synced_lyrics: Some("[00:14.85] Exact".to_string()),
            plain_lyrics: None,
        };
        let best = pick_best_candidate(vec![rounded, exact], &track).unwrap();
        assert!(best.synced_lyrics.unwrap().contains("Exact"));
    }

    #[test]
    fn prefers_full_synced_lyrics_over_truncated_stub() {
        let track = Track {
            id: "full".to_string(),
            uri: "spotify:track:full".to_string(),
            title: "Blinding Lights".to_string(),
            artist: "The Weeknd".to_string(),
            album: "After Hours".to_string(),
            duration_ms: 200_040,
            cover_url: None,
        };
        let stub = LrcLibResponse {
            instrumental: false,
            track_name: "Blinding Lights".to_string(),
            artist_name: "The Weeknd".to_string(),
            album_name: "After Hours".to_string(),
            duration: Some(200.04),
            synced_lyrics: Some("[00:13.0] Line 1\n[00:16.0] Line 2\n[00:20.0] Line 3".to_string()),
            plain_lyrics: None,
        };
        let full_text = (0..30)
            .map(|i| format!("[00:{:02}.00] Full lyric line {}", (i * 2) % 60, i + 1))
            .collect::<Vec<_>>()
            .join("\n");
        let full = LrcLibResponse {
            instrumental: false,
            track_name: "Blinding Lights".to_string(),
            artist_name: "The Weeknd".to_string(),
            album_name: "After Hours".to_string(),
            duration: Some(200.0),
            synced_lyrics: Some(full_text),
            plain_lyrics: None,
        };
        let best = pick_best_candidate(vec![stub, full], &track).unwrap();
        assert_eq!(best.synced_lyrics.unwrap().lines().count(), 30);
    }

    #[test]
    fn prefers_latin_script_lyrics_for_latin_title() {
        let track = Track {
            id: "zt".to_string(),
            uri: "spotify:track:zt".to_string(),
            title: "Zaroori Tha".to_string(),
            artist: "Rahat Fateh Ali Khan".to_string(),
            album: "Back 2 Love".to_string(),
            duration_ms: 342_000,
            cover_url: None,
        };
        let non_latin = LrcLibResponse {
            instrumental: false,
            track_name: "Zaroori Tha".to_string(),
            artist_name: "Rahat Fateh Ali Khan".to_string(),
            album_name: "Back 2 Love".to_string(),
            duration: Some(342.0),
            synced_lyrics: Some((0..15).map(|i| format!("[00:{i:02}.00] لفظ کتنے ہی")).collect::<Vec<_>>().join("\n")),
            plain_lyrics: None,
        };
        let roman = LrcLibResponse {
            instrumental: false,
            track_name: "Zaroori Tha".to_string(),
            artist_name: "Rahat Fateh Ali Khan".to_string(),
            album_name: "Back 2 Love".to_string(),
            duration: Some(342.0),
            synced_lyrics: Some((0..15).map(|i| format!("[00:{i:02}.00] Lafz kitne hi")).collect::<Vec<_>>().join("\n")),
            plain_lyrics: None,
        };
        let best = pick_best_candidate(vec![non_latin, roman], &track).unwrap();
        assert!(best.synced_lyrics.unwrap().contains("Lafz kitne hi"));
    }

    #[test]
    fn sanitize_keeps_multilingual_text_and_strips_orphan_marks() {
        assert_eq!(sanitize_lyric_line("\u{200B}लैला लाई\u{200F}"), "लैला लाई");
        assert_eq!(sanitize_lyric_line("\u{093E}Hello"), "Hello");
        assert_eq!(sanitize_lyric_line("こんにちは 世界"), "こんにちは 世界");
        assert_eq!(sanitize_lyric_line("안녕하세요"), "안녕하세요");
        assert_eq!(sanitize_lyric_line("Привет мир"), "Привет мир");
        assert!(!has_combining_marks("I’m blinded — ♪"));
        assert!(!has_combining_marks("こんにちは 世界"));
        assert!(has_combining_marks("लैला लाई"));
    }

    #[test]
    fn disk_cache_round_trips_cacheable_states_only() {
        let dir = std::env::temp_dir().join(format!(
            "synthtui-lyrics-cache-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let synced = LyricsState::Synced(vec![LyricLine {
            time_ms: 12_340,
            text: "Hello world".to_string(),
        }]);
        save_cached_lyrics_to(&dir, "track:abc/123", &synced);
        match load_cached_lyrics_from(&dir, "track:abc/123") {
            Some(LyricsState::Synced(lines)) => {
                assert_eq!(lines.len(), 1);
                assert_eq!(lines[0].time_ms, 12_340);
                assert_eq!(lines[0].text, "Hello world");
            }
            other => panic!("expected Synced from cache, got {other:?}"),
        }

        let plain = LyricsState::Plain(vec!["Line 1".to_string(), "Line 2".to_string()]);
        save_cached_lyrics_to(&dir, "plain-1", &plain);
        match load_cached_lyrics_from(&dir, "plain-1") {
            Some(LyricsState::Plain(lines)) => assert_eq!(lines, vec!["Line 1", "Line 2"]),
            other => panic!("expected Plain from cache, got {other:?}"),
        }

        let not_found = LyricsState::NotFound("No lyrics".to_string());
        save_cached_lyrics_to(&dir, "missing-1", &not_found);
        match load_cached_lyrics_from(&dir, "missing-1") {
            Some(LyricsState::NotFound(msg)) => assert_eq!(msg, "No lyrics"),
            other => panic!("expected NotFound from cache, got {other:?}"),
        }

        save_cached_lyrics_to(&dir, "idle-1", &LyricsState::Idle);
        save_cached_lyrics_to(&dir, "loading-1", &LyricsState::Loading("Song".to_string()));
        save_cached_lyrics_to(&dir, "inst-1", &LyricsState::Instrumental);
        assert!(load_cached_lyrics_from(&dir, "idle-1").is_none());
        assert!(load_cached_lyrics_from(&dir, "loading-1").is_none());
        assert!(load_cached_lyrics_from(&dir, "inst-1").is_none());

        let path = cache_file_path(&dir, "../evil/id").unwrap();
        assert_eq!(path.parent(), Some(dir.as_path()));
        let _ = fs::remove_dir_all(&dir);
    }
}
