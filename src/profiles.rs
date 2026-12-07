//! Profils de réglages, enregistrés dans %APPDATA%\FreeCamSetter\profiles.json.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub value: i32,
    pub auto: bool,
}

/// Réglages d'une caméra : clé = "procamp:7", "camctrl:4"…
pub type Settings = BTreeMap<String, Saved>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeviceProfiles {
    pub name: String,
    pub active: Option<String>,
    pub profiles: BTreeMap<String, Settings>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    /// Clé = chemin unique de la caméra.
    pub devices: BTreeMap<String, DeviceProfiles>,
    /// Dernière caméra choisie dans l'interface.
    #[serde(default)]
    pub last_device: Option<String>,
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into());
    base.join("FreeCamSetter")
}

fn file() -> PathBuf {
    dir().join("profiles.json")
}

impl Store {
    pub fn load() -> Self {
        std::fs::read_to_string(file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(dir())?;
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(file(), json)
    }

    pub fn device_mut(&mut self, path: &str, name: &str) -> &mut DeviceProfiles {
        let d = self.devices.entry(path.to_string()).or_default();
        d.name = name.to_string();
        d
    }
}
