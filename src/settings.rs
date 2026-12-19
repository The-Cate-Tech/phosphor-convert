// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Settings, stored as JSON in $XDG_CONFIG_HOME/phosphor-convert/settings.json
//! (mode 0600). Nothing else is ever written outside the files you convert.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// "modern" (Phosphor Modern) or "system".
    pub look: String,
    /// The Phosphor bus. Off until the user turns it on (D13).
    pub bus_enabled: bool,
    /// None: next to each original. Some: this folder.
    pub save_folder: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { look: "modern".into(), bus_enabled: false, save_folder: None }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("phosphor-convert").join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let p = config_path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = p.with_extension("json.tmp");
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(serde_json::to_string_pretty(self).unwrap_or_default().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(tmp, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let s: Settings = serde_json::from_str(r#"{"bus_enabled": true, "future_field": 1}"#).unwrap();
        assert!(s.bus_enabled);
        assert_eq!(s.look, "modern");
        assert_eq!(Settings::default().bus_enabled, false);
    }
}
