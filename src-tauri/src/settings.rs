//! User settings persisted in `app_local_data_dir/settings.json` (atomic writes).
//!
//! Contract: `docs/contracts.md`, section "i18n layer (v0.3)". The frontend mirrors `Settings` in
//! `src/api/types.ts`. Changing the language rebuilds the native menu immediately and drives the
//! language of native dialogs; the webview applies it on its side through `src/i18n.ts`.

use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Settings {
    #[serde(default)]
    pub language: Language,
}

pub const SETTINGS_FILE: &str = "settings.json";
