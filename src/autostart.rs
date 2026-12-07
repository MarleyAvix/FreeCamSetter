//! Lancement à l'ouverture de session (HKCU\...\Run), sans droits admin.
//! Au démarrage, FreeCamSetter est lancé avec `--tray` : icône près de
//! l'horloge qui applique et garde les profils (voir tray.rs).

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "FreeCamSetter";

pub fn is_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(VALUE))
        .is_ok()
}

pub fn set_enabled(on: bool) -> std::io::Result<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_WRITE)?;
    if on {
        let exe = std::env::current_exe()?;
        key.set_value(VALUE, &format!("\"{}\" --tray", exe.display()))
    } else {
        match key.delete_value(VALUE) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }
}

/// Lance l'icône tout de suite (sans effet si elle tourne déjà).
pub fn start_tray_now() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--tray").spawn();
    }
}

/// Met à jour une ancienne entrée « --apply » vers « --tray ».
pub fn migrate() {
    let old = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(VALUE))
        .map(|v| v.contains("--apply"))
        .unwrap_or(false);
    if old {
        let _ = set_enabled(true);
    }
}
