use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_ENDPOINT: &str = "https://dreamgate.staticmotion.net";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub api_key: String,
    pub endpoint: String,
    pub default_model: Option<String>,
    pub default_reasoning_effort: Option<String>,
    pub max_context_tokens: Option<usize>,
    pub auto_compact: bool,
    pub compact_threshold: f64, // fraction of context window that triggers compaction (0.0-1.0)
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            endpoint: DEFAULT_ENDPOINT.to_string(),
            default_model: None,
            default_reasoning_effort: None,
            max_context_tokens: None,
            auto_compact: true,
            compact_threshold: 0.8,
        }
    }
}
impl Config {
    pub fn config_dir() -> Result<PathBuf> {
        let dir = dirs::config_dir()
            .context("Could not determine config directory")?
            .join("dreamcode");
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("Could not create config directory: {:?}", dir))?;
        Ok(dir)
    }

    pub fn config_path() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;
        if path.exists() {
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("Could not read config file: {:?}", path))?;
            let config: Config = toml::from_str(&content)
                .with_context(|| format!("Could not parse config file: {:?}", path))?;
            Ok(config)
        } else {
            Ok(Config::default())
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path()?;
        let content = toml::to_string_pretty(self)?;
        std::fs::write(&path, content)
            .with_context(|| format!("Could not write config file: {:?}", path))?;
        Ok(())
    }

    pub fn is_configured(&self) -> bool {
        !self.api_key.is_empty()
    }
}
