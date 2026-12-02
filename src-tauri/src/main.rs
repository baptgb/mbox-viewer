// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `mbox-viewer --mcp` (token in MBOX_VIEWER_MCP_TOKEN): MCP server on stdio, dispatched
    // before anything of Tauri (no window, no single-instance plugin, no WebView2, no log
    // plugin writing to stdout).
    let args: Vec<String> = std::env::args().collect();
    // `mbox-viewer --export-mcpb <path>`: writes the Claude Desktop extension bundle of this
    // executable, prints its path and exits (CI, scripts/package.sh); no window either.
    if let Some(parsed) = mbox_viewer_lib::mcp::bundle::parse_export_args(&args) {
        std::process::exit(match parsed {
            Ok(dest) => mbox_viewer_lib::mcp::bundle::run_export(&dest),
            Err(message) => mbox_viewer_lib::mcp::bundle::export_error(&message),
        });
    }
    match mbox_viewer_lib::mcp::parse_args(&args) {
        Some(Ok(options)) => std::process::exit(mbox_viewer_lib::mcp::run_stdio(options)),
        Some(Err(message)) => std::process::exit(mbox_viewer_lib::mcp::startup_error(&message)),
        None => mbox_viewer_lib::run(),
    }
}
