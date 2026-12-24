use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::BoxError;

pub const SETTINGS_FILE: &str = "settings.toml";

pub const DEFAULT_SETTINGS: &str = "# Hayaku system settings — server-wide configuration.\n\
# Per-workspace layer configuration lives in each workspace's workspace.toml.\n\
\n\
[server]\n\
port = 3000\n\
\n\
[cache]\n\
max_tiles = 512\n\
max_age_seconds = 300\n";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub server: ServerSettings,
    #[serde(default)]
    pub cache: CacheSettings,
}

fn default_port() -> u16 {
    3000
}

fn default_max_tiles() -> usize {
    512
}

fn default_max_age() -> u64 {
    300
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerSettings {
    #[serde(default = "default_port")]
    pub port: u16,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self { port: default_port() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheSettings {
    #[serde(default = "default_max_tiles")]
    pub max_tiles: usize,
    #[serde(default = "default_max_age")]
    pub max_age_seconds: u64,
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            max_tiles: default_max_tiles(),
            max_age_seconds: default_max_age(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: ServerSettings::default(),
            cache: CacheSettings::default(),
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Result<Self, BoxError> {
        let settings: Settings = toml::from_str(text)?;
        if settings.server.port == 0 {
            return Err("settings.toml: server.port must be greater than 0".into());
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
