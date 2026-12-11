use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use ytm_deck_core::storage::{default_app_data_dir, AppStorage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TunnelMode {
    #[default]
    External,
    ManagedToken,
    QuickTunnel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TunnelProtocol {
    #[default]
    Auto,
    Quic,
    Http2,
}

impl TunnelProtocol {
    pub fn as_cli_arg(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Quic => "quic",
            Self::Http2 => "http2",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PersistedTunnelConfig {
    pub mode: TunnelMode,
    pub protocol: TunnelProtocol,
    pub auto_start_tunnel: bool,
    pub public_tunnel_url: String,
}

impl Default for PersistedTunnelConfig {
    fn default() -> Self {
        Self {
            mode: TunnelMode::External,
            protocol: TunnelProtocol::Auto,
            auto_start_tunnel: true,
            public_tunnel_url: String::new(),
        }
    }
}

pub fn app_runtime_dir() -> PathBuf {
    default_app_data_dir()
}

pub fn load_tunnel_config_in(dir: &Path) -> PersistedTunnelConfig {
    let path = dir.join("tunnel-config.json");
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => PersistedTunnelConfig::default(),
    }
}

pub fn save_tunnel_config_in(dir: &Path, cfg: &PersistedTunnelConfig) {
    let _ = fs::create_dir_all(dir);
    let path = dir.join("tunnel-config.json");
    let tmp_path = dir.join("tunnel-config.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        if fs::write(&tmp_path, json.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp_path, &path);
        }
    }
}

pub fn load_tunnel_config() -> PersistedTunnelConfig {
    load_tunnel_config_in(&app_runtime_dir())
}

pub fn save_tunnel_config(cfg: &PersistedTunnelConfig) {
    save_tunnel_config_in(&app_runtime_dir(), cfg);
}

pub fn load_tunnel_token(storage: &AppStorage) -> String {
    storage.load_secrets().cloudflare_tunnel_token
}

pub fn save_tunnel_token(storage: &AppStorage, token: &str) {
    let mut secrets = storage.load_secrets();
    secrets.cloudflare_tunnel_token = token.to_string();
    let _ = storage.save_secrets(&secrets);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn corrupt_and_missing_tunnel_config_fall_back_to_default() {
        let parsed: PersistedTunnelConfig =
            serde_json::from_str("{not valid json").unwrap_or_default();
        assert_eq!(parsed.mode, TunnelMode::External);
        assert_eq!(parsed.protocol, TunnelProtocol::Auto);
        assert!(parsed.auto_start_tunnel);
        assert!(parsed.public_tunnel_url.is_empty());

        let missing_dir = env::temp_dir().join("ytm_deck_tcfg_missing_test");
        let loaded = load_tunnel_config_in(&missing_dir);
        assert_eq!(loaded.mode, TunnelMode::External);
    }
}
