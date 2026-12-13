// settings.json in the config dir, 0600 on unix. The api key is only kept
// with "remember me". Step-up passwords are never saved.

use crate::api::DEFAULT_BASE_URL;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_SEED: [u8; 3] = [0x00, 0x96, 0x88];

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub base_url: String,
    pub dark: bool,
    pub seed: [u8; 3],
    pub remember: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    /// how often the inbox polls, in seconds
    pub poll_secs: u64,
    pub desktop_notify: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.into(),
            dark: true,
            seed: DEFAULT_SEED,
            remember: false,
            api_key: String::new(),
            poll_secs: 5,
            desktop_notify: true,
        }
    }
}

pub fn dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("co", "1claw", "approvals-inbox").map(|d| d.config_dir().to_path_buf())
}

impl Settings {
    pub fn load() -> Self {
        dir()
            .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn save(&self) {
        let Some(d) = dir() else { return };
        let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = write_private(&d.join("settings.json"), s.as_bytes());
        }
    }

    pub fn base(&self) -> String {
        std::env::var("ONECLAW_BASE_URL").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| self.base_url.trim().to_string())
    }

    pub fn key(&self) -> Option<String> {
        std::env::var("ONECLAW_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| (self.remember && !self.api_key.is_empty()).then(|| self.api_key.clone()))
    }

    pub fn poll(&self) -> u64 {
        self.poll_secs.clamp(2, 300)
    }
}

pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path).map_err(err)?;
        f.set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(err)?;
        f.write_all(bytes).map_err(err)?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, bytes).map_err(err)?;
    Ok(())
}
