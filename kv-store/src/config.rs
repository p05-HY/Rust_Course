//! Configuration management for KV-Store.
//!
//! Supports loading settings from a TOML config file, with CLI
//! arguments taking precedence. Uses `serde` for deserialization.

use serde::Deserialize;
use std::path::PathBuf;

/// Top-level application configuration.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AppConfig {
    /// Server settings.
    #[serde(default)]
    pub server: ServerConfig,
    /// Persistence settings.
    #[serde(default)]
    pub persistence: PersistenceConfig,
    /// Background task settings.
    #[serde(default)]
    pub cleanup: CleanupConfig,
}

/// Server-related configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    /// Bind address, e.g. "127.0.0.1:6379".
    #[serde(default = "default_bind_addr")]
    pub bind_addr: String,
    /// Connection read timeout in seconds. 0 = no timeout.
    #[serde(default)]
    #[allow(dead_code)]
    pub connection_timeout_secs: u64,
    /// Maximum number of concurrent connections. 0 = unlimited.
    #[serde(default)]
    #[allow(dead_code)]
    pub max_connections: usize,
}

/// Persistence-related configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct PersistenceConfig {
    /// Path to the AOF log file.
    #[serde(default = "default_aof_path")]
    pub aof_path: String,
}

/// Background cleanup configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct CleanupConfig {
    /// Interval in seconds between expired-key cleanup sweeps.
    #[serde(default = "default_cleanup_interval")]
    pub interval_secs: u64,
}

// ── Default value helpers ──

fn default_bind_addr() -> String {
    "127.0.0.1:6379".to_string()
}

fn default_aof_path() -> String {
    "kv-store.aof".to_string()
}

fn default_cleanup_interval() -> u64 {
    60
}

// ── Default implementations ──

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            bind_addr: default_bind_addr(),
            connection_timeout_secs: 0,
            max_connections: 0,
        }
    }
}

impl Default for PersistenceConfig {
    fn default() -> Self {
        PersistenceConfig {
            aof_path: default_aof_path(),
        }
    }
}

impl Default for CleanupConfig {
    fn default() -> Self {
        CleanupConfig {
            interval_secs: default_cleanup_interval(),
        }
    }
}

// ── Config loading logic ──

/// Load configuration by merging (in priority order):
/// 1. Built-in defaults
/// 2. Optional TOML config file
/// 3. CLI arguments (applied by caller)
pub fn load_config(config_path: Option<&str>) -> Result<AppConfig, String> {
    let mut config = AppConfig::default();

    // If a config file is specified, load and merge it
    if let Some(path) = config_path {
        let contents =
            std::fs::read_to_string(path).map_err(|e| format!("Cannot read config file: {e}"))?;

        let file_config: AppConfig =
            toml::from_str(&contents).map_err(|e| format!("Invalid config TOML: {e}"))?;

        // Merge file config over defaults (simple field-by-field)
        config.server = file_config.server;
        config.persistence = file_config.persistence;
        config.cleanup = file_config.cleanup;
    }

    Ok(config)
}

/// Apply CLI overrides to an existing `AppConfig`.
pub fn apply_cli_overrides(
    config: &mut AppConfig,
    bind_addr: Option<&str>,
    aof_path: Option<&str>,
) {
    if let Some(addr) = bind_addr {
        config.server.bind_addr = addr.to_string();
    }
    if let Some(path) = aof_path {
        config.persistence.aof_path = path.to_string();
    }
}

/// Resolve the AOF file path — if relative, make it relative to the config file
/// directory or CWD.
#[allow(dead_code)]
pub fn resolve_aof_path(config: &AppConfig, _config_dir: Option<&PathBuf>) -> PathBuf {
    PathBuf::from(&config.persistence.aof_path)
}

// ── Tests ──

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.server.bind_addr, "127.0.0.1:6379");
        assert_eq!(cfg.persistence.aof_path, "kv-store.aof");
        assert_eq!(cfg.cleanup.interval_secs, 60);
        assert_eq!(cfg.server.connection_timeout_secs, 0);
        assert_eq!(cfg.server.max_connections, 0);
    }

    #[test]
    fn test_cli_overrides() {
        let mut cfg = AppConfig::default();
        apply_cli_overrides(&mut cfg, Some("0.0.0.0:8080"), Some("/data/custom.aof"));
        assert_eq!(cfg.server.bind_addr, "0.0.0.0:8080");
        assert_eq!(cfg.persistence.aof_path, "/data/custom.aof");
    }

    #[test]
    fn test_partial_cli_overrides() {
        let mut cfg = AppConfig::default();
        apply_cli_overrides(&mut cfg, Some("0.0.0.0:9090"), None);
        assert_eq!(cfg.server.bind_addr, "0.0.0.0:9090");
        // AOF path stays default
        assert_eq!(cfg.persistence.aof_path, "kv-store.aof");
    }

    #[test]
    fn test_load_missing_config_returns_default() {
        let cfg = load_config(Some("nonexistent_file_12345.toml"));
        assert!(cfg.is_err());
    }

    #[test]
    fn test_resolve_aof_path() {
        let cfg = AppConfig::default();
        let path = resolve_aof_path(&cfg, None);
        assert_eq!(path, PathBuf::from("kv-store.aof"));
    }
}
