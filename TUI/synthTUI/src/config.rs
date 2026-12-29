use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

pub const DEFAULT_REDIRECT_PORT: u16 = 8888;
pub const DEFAULT_DEVICE_NAME: &str = "synthTUI";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub client_id: String,
    #[serde(default = "default_redirect_port")]
    pub redirect_port: u16,
    #[serde(default = "default_volume")]
    pub volume: u8,
    #[serde(default)]
    pub audio_device: Option<String>,
    #[serde(default = "default_device_name")]
    pub soloist_device_name: String,
    #[serde(default)]
    pub soloist_bin: Option<String>,
    #[serde(default)]
    pub visualizer_theme: Option<String>,
}

fn default_redirect_port() -> u16 {
    DEFAULT_REDIRECT_PORT
}

fn default_volume() -> u8 {
    70
}

fn default_device_name() -> String {
    DEFAULT_DEVICE_NAME.to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            redirect_port: DEFAULT_REDIRECT_PORT,
            volume: 70,
            audio_device: None,
            soloist_device_name: default_device_name(),
            soloist_bin: None,
            visualizer_theme: None,
        }
    }
}

impl Config {
    pub fn redirect_uri(&self) -> String {
        // Spotify requires explicit loopback IP (127.0.0.1), not "localhost".
        format!("http://127.0.0.1:{}/callback", self.redirect_port)
    }

    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("synthtui")
    }

    pub fn cache_dir() -> PathBuf {
        dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from(".cache"))
            .join("synthtui")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    pub fn token_path() -> PathBuf {
        Self::config_dir().join("web_token.json")
    }

    pub fn soloist_data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("synthtui")
            .join("soloist")
    }

    pub fn soloist_cache_dir() -> PathBuf {
        Self::cache_dir().join("soloist")
    }

    pub fn lyrics_cache_dir() -> PathBuf {
        Self::cache_dir().join("lyrics")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<Self>(&raw) {
                if cfg.client_id.is_empty() {
                    if let Ok(env_id) = std::env::var("SPOTIFY_CLIENT_ID") {
                        cfg.client_id = env_id.trim().to_string();
                    }
                }
                return cfg;
            }
        }
        let mut cfg = Self::default();
        if let Ok(env_id) = std::env::var("SPOTIFY_CLIENT_ID") {
            cfg.client_id = env_id.trim().to_string();
        }
        cfg
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(self)?;
        write_private(&path, &json)
    }
}

pub fn write_private(path: &PathBuf, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content).with_context(|| format!("failed to write {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
