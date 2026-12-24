use crate::config::{Config, LIBRESPOT_CLIENT_ID, LIBRESPOT_REDIRECT_URI, write_private};
use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use librespot_core::{
    authentication::Credentials,
    cache::Cache,
    config::SessionConfig,
    session::Session,
};
use librespot_oauth::OAuthClientBuilder;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

pub const WEB_API_SCOPES: &str =
    "user-read-private playlist-read-private playlist-read-collaborative user-library-read user-library-modify";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredToken {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_unix: u64,
}

impl StoredToken {
    pub fn is_expired(&self) -> bool {
        now_unix().saturating_add(60) >= self.expires_at_unix
    }

    pub fn load() -> Option<Self> {
        let raw = fs::read_to_string(Config::token_path()).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save(&self) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        write_private(&Config::token_path(), &json)
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn generate_pkce_pair() -> (String, String) {
    let mut bytes = [0u8; 48];
    rand::rng().fill_bytes(&mut bytes);
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

fn generate_state() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn open_browser(url: &str) {
    let _ = Command::new("xdg-open").arg(url).spawn();
}

pub fn build_authorize_url(client_id: &str, redirect_uri: &str, challenge: &str, state: &str) -> String {
    let encoded_redirect = percent_encode(redirect_uri);
    let encoded_scopes = percent_encode(WEB_API_SCOPES);
    format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}&redirect_uri={}&state={}&code_challenge_method=S256&code_challenge={}",
        percent_encode(client_id),
        encoded_scopes,
        encoded_redirect,
        percent_encode(state),
        percent_encode(challenge),
    )
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn parse_query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        if k == key { Some(v.to_string()) } else { None }
    })
}

pub async fn login_web_api(config: &Config) -> Result<StoredToken> {
    let client_id = config.client_id.trim();
    if client_id.is_empty() {
        bail!("Spotify Client ID is required");
    }

    let redirect_uri = config.redirect_uri();
    let (verifier, challenge) = generate_pkce_pair();
    let state = generate_state();
    let auth_url = build_authorize_url(client_id, &redirect_uri, &challenge, &state);

    let addr = format!("127.0.0.1:{}", config.redirect_port);
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("failed to bind OAuth callback listener on {addr}"))?;

    println!("\n[Web API login] Opening browser for Spotify authorization...");
    println!("If it doesn't open, visit:\n{auth_url}\n");
    open_browser(&auth_url);

    let code = wait_for_oauth_code(&listener, &state).await?;
    let http = reqwest::Client::new();
    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("client_id", client_id),
            ("code_verifier", verifier.as_str()),
        ])
        .send()
        .await
        .context("token exchange request failed")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        bail!("Spotify token exchange failed ({status}): {body}");
    }

    let body: TokenResponse = resp.json().await.context("invalid token response JSON")?;
    let token = StoredToken {
        access_token: body.access_token,
        refresh_token: body.refresh_token,
        expires_at_unix: now_unix() + body.expires_in,
    };
    token.save()?;
    Ok(token)
}

pub async fn refresh_web_token(client_id: &str, refresh_token: &str) -> Result<StoredToken> {
    let http = reqwest::Client::new();
    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
        ])
        .send()
        .await
        .context("token refresh request failed")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        bail!("Spotify token refresh failed ({status}): {body}");
    }

    let body: TokenResponse = resp.json().await.context("invalid refresh response JSON")?;
    let token = StoredToken {
        access_token: body.access_token,
        refresh_token: body.refresh_token.or_else(|| Some(refresh_token.to_string())),
        expires_at_unix: now_unix() + body.expires_in,
    };
    token.save()?;
    Ok(token)
}

async fn wait_for_oauth_code(listener: &TcpListener, expected_state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).await?;
        let req = String::from_utf8_lossy(&buf[..n]);
        let first_line = req.lines().next().unwrap_or("");
        let path = first_line.split_whitespace().nth(1).unwrap_or("");

        // Ignore favicon / unrelated browser probes.
        let Some((_, query)) = path.split_once('?') else {
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
            continue;
        };

        if let Some(err) = parse_query_param(query, "error") {
            let body = format!("<html><body><h3>Authorization failed: {err}</h3></body></html>");
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            bail!("Spotify authorization denied: {err}");
        }

        let got_state = parse_query_param(query, "state");
        if got_state.as_deref() != Some(expected_state) {
            let _ = stream
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
                .await;
            bail!("OAuth state mismatch");
        }

        if let Some(code) = parse_query_param(query, "code") {
            let body = "<html><body style='font-family:sans-serif;background:#121212;color:#1db954;text-align:center;padding-top:4rem'><h2>synthTUI authorized!</h2><p style='color:#ccc'>You can close this tab and return to the terminal.</p></body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            return Ok(code);
        }
    }
}

/// Connects a librespot Session using cached reusable credentials when available,
/// otherwise runs Spotify Desktop OAuth (required because custom dev Client IDs are
/// rejected by Spotify's internal streaming keymaster).
pub async fn connect_librespot(interactive_login: bool) -> Result<Session> {
    let cache_dir = Config::librespot_cache_dir();
    let cache = Cache::new(
        Some(cache_dir.clone()),
        Some(cache_dir.clone()),
        Some(cache_dir.join("audio")),
        Some(256 * 1024 * 1024),
    )
    .context("failed to initialize librespot cache")?;

    let tmp_dir = cache_dir.join("tmp");
    fs::create_dir_all(&tmp_dir)
        .with_context(|| format!("failed to create librespot tmp dir {}", tmp_dir.display()))?;

    let session_cfg = SessionConfig {
        tmp_dir,
        ..SessionConfig::default()
    };

    if let Some(creds) = cache.credentials() {
        let session = Session::new(session_cfg.clone(), Some(cache.clone()));
        if session.connect(creds, true).await.is_ok() {
            return Ok(session);
        }
    }

    if !interactive_login {
        bail!("librespot credentials missing or expired; run with --login to authorize playback");
    }

    println!("\n[Playback login] Authorizing built-in librespot streaming...");
    let oauth_client = OAuthClientBuilder::new(
        LIBRESPOT_CLIENT_ID,
        LIBRESPOT_REDIRECT_URI,
        vec!["streaming"],
    )
    .open_in_browser()
    .with_custom_message("synthTUI playback authorized! Return to your terminal.")
    .build()
    .context("failed to build librespot OAuth client")?;

    let token = tokio::task::spawn_blocking(move || oauth_client.get_access_token())
        .await
        .context("librespot OAuth task panicked")?
        .context("librespot OAuth failed")?;

    let creds = Credentials::with_access_token(token.access_token);
    let session = Session::new(session_cfg, Some(cache));
    session
        .connect(creds, true)
        .await
        .context("failed to connect librespot session (Spotify Premium required)")?;

    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_s256_base64url() {
        let (verifier, challenge) = generate_pkce_pair();
        assert!(verifier.len() >= 43);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, expected);
        assert!(!challenge.contains('='));
    }

    #[test]
    fn query_param_parsing() {
        let q = "code=abc123&state=xyz";
        assert_eq!(parse_query_param(q, "code").as_deref(), Some("abc123"));
        assert_eq!(parse_query_param(q, "state").as_deref(), Some("xyz"));
        assert_eq!(parse_query_param(q, "missing"), None);
    }
}
