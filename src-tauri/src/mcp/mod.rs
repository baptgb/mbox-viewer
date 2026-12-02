//! Local MCP server over stdio (`mbox-viewer --mcp --token <token>`).
//!
//! Spec: `docs/superpowers/specs/2026-12-02-mcp-server-design.md`. The server reuses the app data
//! directory (indexes, annotations, settings) in read-only mode for the indexes, applies the
//! policy stored in `Settings.mcp` (re-read when the file changes) and appends an audit line per
//! tool call to `mcp-audit.jsonl` in the logs directory.

use serde::{Deserialize, Serialize};

/// Ready-to-copy client configurations, mirrored in `src/api/types.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConfigSnippets {
    pub executable: String,
    pub args: Vec<String>,
    pub claude_desktop_json: String,
    pub claude_code_command: String,
    pub generic_command: String,
}

/// Command line options of the MCP mode (`--mcp [--token <token>] [--data-dir <path>]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct McpOptions {
    pub token: Option<String>,
    /// Overrides the app data directory (tests); defaults to the app local data directory.
    pub data_dir: Option<std::path::PathBuf>,
}

/// Parses the MCP options from the process arguments (after `--mcp`). `None` when `--mcp` is absent.
pub fn parse_args(args: &[String]) -> Option<McpOptions> {
    let _ = args;
    todo!("mcp::parse_args")
}

/// Runs the MCP server on stdin/stdout until the client closes the connection.
/// Returns the process exit code (0 on a clean shutdown, 2 on a configuration error).
pub fn run_stdio(options: McpOptions) -> i32 {
    let _ = options;
    todo!("mcp::run_stdio")
}
