//! User settings persisted in `app_local_data_dir/settings.json` (atomic writes).
//!
//! Contract: `docs/contracts.md`, section "i18n layer (v0.3)". The frontend mirrors `Settings` in
//! `src/api/types.ts`. Changing the language rebuilds the native menu immediately and drives the
//! language of native dialogs; the webview applies it on its side through `src/i18n.ts`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::state::write_json_atomic;

/// Interface language preference. `System` follows the OS locale (French when it starts with `fr`,
/// English otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    System,
    En,
    Fr,
}

/// Policy of the local MCP server (spec: docs/superpowers/specs/2026-12-02-mcp-server-design.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct McpSettings {
    #[serde(default)]
    pub enabled: bool,
    /// 64 hex characters while enabled, `None` otherwise.
    #[serde(default)]
    pub token: Option<String>,
    /// Ids of the mailboxes the agent may see.
    #[serde(default)]
    pub allowed_mailboxes: Vec<String>,
    /// Tags and folders changes allowed.
    #[serde(default)]
    pub allow_writes: bool,
    /// Directory where attachments may be written; `None` = attachments cannot be exported.
    #[serde(default)]
    pub export_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Settings {
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub mcp: McpSettings,
}

pub const SETTINGS_FILE: &str = "settings.json";

/// Settings stored in `data_dir`. Missing file: defaults; unreadable or corrupt file (invalid
/// JSON, unknown language): defaults and a warning in the log (the file is rewritten on the next
/// change).
pub fn load(data_dir: &Path) -> Settings {
    let path = data_dir.join(SETTINGS_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
        Err(e) => {
            log::warn!("cannot read {}: {e}; default settings", path.display());
            return Settings::default();
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(settings) => settings,
        Err(e) => {
            log::warn!("corrupt {}: {e}; default settings", path.display());
            Settings::default()
        }
    }
}

/// Writes the settings into `data_dir` (created if needed), atomically.
pub fn save(data_dir: &Path, settings: &Settings) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    write_json_atomic(&data_dir.join(SETTINGS_FILE), settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_as_documented() {
        let fr = Settings {
            language: Language::Fr,
        };
        assert_eq!(
            serde_json::to_value(&fr).expect("json"),
            serde_json::json!({ "language": "fr" })
        );
        let parsed: Settings =
            serde_json::from_str(r#"{"language":"system"}"#).expect("parse");
        assert_eq!(parsed.language, Language::System);
        let parsed: Settings = serde_json::from_str("{}").expect("parse");
        assert_eq!(parsed, Settings::default());
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().expect("tmp");
        assert_eq!(load(dir.path()), Settings::default());
        assert_eq!(load(&dir.path().join("absent")), Settings::default());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().expect("tmp");
        let data = dir.path().join("data");
        let en = Settings {
            language: Language::En,
        };
        save(&data, &en).expect("save");
        assert_eq!(load(&data), en);
        let fr = Settings {
            language: Language::Fr,
        };
        save(&data, &fr).expect("save again");
        assert_eq!(load(&data), fr);
        // Atomic write: no temporary file left behind.
        let names: Vec<String> = std::fs::read_dir(&data)
            .expect("dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![SETTINGS_FILE.to_string()]);
    }

    #[test]
    fn corrupt_file_gives_defaults() {
        let dir = tempfile::tempdir().expect("tmp");
        for content in [&b"{not json"[..], br#"{"language":"de"}"#, b"[]"] {
            std::fs::write(dir.path().join(SETTINGS_FILE), content).expect("write");
            assert_eq!(load(dir.path()), Settings::default());
        }
    }
}
