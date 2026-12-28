use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::BoxError;

pub const SETTINGS_FILE: &str = "settings.toml";

pub const DEFAULT_SETTINGS: &str = "# Hayaku system settings — server-wide configuration.\n\
# Per-workspace layer configuration lives in each workspace's workspace.toml.\n\
\n\
[server]\n\
port = 3000\n\
max_concurrency = 64\n\
\n\
[cache]\n\
max_tiles = 512\n\
max_age_seconds = 300\n\
disk_max_mb = 128\n\
\n\
# Login is always required for the admin app; public data is opt-in per workspace/layer.\n\
[auth]\n\
enabled = true\n\
username = \"admin\"\n\
password = \"\"\n\
api_keys = []\n\
# SQLite database for local accounts (relative paths resolve under the workspaces root).\n\
database = \"auth.sqlite\"\n";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub server: ServerSettings,
    #[serde(default)]
    pub cache: CacheSettings,
    #[serde(default)]
    pub auth: AuthSettings,
}

fn default_port() -> u16 {
    3000
}

fn default_max_concurrency() -> usize {
    64
}

fn default_max_tiles() -> usize {
    512
}

fn default_max_age() -> u64 {
    300
}

fn default_disk_max_mb() -> u64 {
    128
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerSettings {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_max_concurrency")]
    pub max_concurrency: usize,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            port: default_port(),
            max_concurrency: default_max_concurrency(),
        }
    }
}

fn default_auth_database() -> String {
    "auth.sqlite".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuthSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub api_keys: Vec<String>,
    #[serde(default = "default_auth_database")]
    pub database: String,
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            username: "admin".into(),
            password: String::new(),
            api_keys: Vec::new(),
            database: default_auth_database(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheSettings {
    #[serde(default = "default_max_tiles")]
    pub max_tiles: usize,
    #[serde(default = "default_max_age")]
    pub max_age_seconds: u64,
    /// Disk tile cache cap in MiB; 0 disables the disk cache.
    #[serde(default = "default_disk_max_mb")]
    pub disk_max_mb: u64,
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            max_tiles: default_max_tiles(),
            max_age_seconds: default_max_age(),
            disk_max_mb: default_disk_max_mb(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: ServerSettings::default(),
            cache: CacheSettings::default(),
            auth: AuthSettings::default(),
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Result<Self, BoxError> {
        let settings: Settings = toml::from_str(text)?;
        if settings.server.port == 0 {
            return Err("settings.toml: server.port must be greater than 0".into());
        }
        if settings.server.max_concurrency == 0 {
            return Err("settings.toml: server.max_concurrency must be greater than 0".into());
        }
        if settings.auth.enabled {
            if settings.auth.username.trim().is_empty() {
                return Err("settings.toml: auth.enabled requires auth.username".into());
            }
            if settings.auth.database.trim().is_empty() {
                return Err("settings.toml: auth.database must not be empty".into());
            }
        }
        Ok(settings)
    }

    /// Load `<root>/settings.toml`, creating it with defaults when missing.
    pub fn load_or_create(root: &Path) -> Result<(Self, PathBuf), BoxError> {
        let path = root.join(SETTINGS_FILE);
        if !path.exists() {
            std::fs::write(&path, DEFAULT_SETTINGS)?;
        }
        let text = std::fs::read_to_string(&path)?;
        Ok((Self::parse(&text)?, path))
    }
}
