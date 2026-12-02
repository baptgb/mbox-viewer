//! Data and logs directories of the app, computed without Tauri (the MCP mode runs before any
//! Tauri runtime exists), with exactly the rules of tauri 2.13 `src/path/desktop.rs`:
//!
//! - data: `dirs::data_local_dir()/<identifier>` (`app_local_data_dir`);
//! - logs, macOS: `dirs::home_dir()/Library/Logs/<identifier>` (`app_log_dir`);
//! - logs, elsewhere: `dirs::data_local_dir()/<identifier>/logs`.
//!
//! `dirs` uses the Known Folder API on Windows (never `%LOCALAPPDATA%` or `$HOME` directly).

use std::path::{Path, PathBuf};

/// Bundle identifier of the app (`tauri.conf.json`, `identifier`): a test checks that both stay
/// equal, so that the app and the MCP server always share the same data directory.
pub const IDENTIFIER: &str = "com.mboxviewer.viewer";

/// File name of the audit log of the MCP server, in the logs directory.
pub const AUDIT_FILE: &str = "mcp-audit.jsonl";
/// File name of the diagnostic log of the MCP server (separate from the app log and rotation).
pub const SERVER_LOG_FILE: &str = "mcp-server.log";

/// App local data directory (`app_local_data_dir` of Tauri).
pub fn default_data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join(IDENTIFIER))
}

/// App logs directory (`app_log_dir` of Tauri).
pub fn default_logs_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let dir = dirs::home_dir().map(|home| home.join("Library/Logs").join(IDENTIFIER));
    #[cfg(not(target_os = "macos"))]
    let dir = dirs::data_local_dir().map(|dir| dir.join(IDENTIFIER).join("logs"));
    dir
}

/// Directories used by one MCP server process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    pub data: PathBuf,
    pub logs: PathBuf,
}

impl Dirs {
    /// Directories of the installed app, or of `data_override` (tests: logs in `<data>/logs`).
    pub fn resolve(data_override: Option<&Path>) -> Option<Dirs> {
        match data_override {
            Some(data) => Some(Dirs {
                data: data.to_path_buf(),
                logs: data.join("logs"),
            }),
            None => Some(Dirs {
                data: default_data_dir()?,
                logs: default_logs_dir()?,
            }),
        }
    }

    pub fn audit_file(&self) -> PathBuf {
        self.logs.join(AUDIT_FILE)
    }
}

/// Path of the audit log the app reveals in Finder / Explorer (`reveal_mcp_audit_log`).
pub fn default_audit_file() -> Option<PathBuf> {
    default_logs_dir().map(|dir| dir.join(AUDIT_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_tauri_conf() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(conf["identifier"], IDENTIFIER);
    }

    #[test]
    fn directories_follow_the_tauri_rules() {
        let data = default_data_dir().expect("data dir");
        assert!(data.ends_with(IDENTIFIER));
        assert_eq!(data.parent(), dirs::data_local_dir().as_deref());
        let logs = default_logs_dir().expect("logs dir");
        #[cfg(target_os = "macos")]
        assert_eq!(
            logs,
            dirs::home_dir().expect("home").join("Library/Logs").join(IDENTIFIER)
        );
        #[cfg(not(target_os = "macos"))]
        assert_eq!(logs, data.join("logs"));
        let overridden = Dirs::resolve(Some(Path::new("/tmp/x"))).expect("dirs");
        assert_eq!(overridden.logs, Path::new("/tmp/x").join("logs"));
        assert_eq!(overridden.audit_file(), Path::new("/tmp/x").join("logs").join(AUDIT_FILE));
    }
}
