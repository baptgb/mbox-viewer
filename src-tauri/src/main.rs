// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `mbox-viewer --mcp` (token in MBOX_VIEWER_MCP_TOKEN): MCP server on stdio, dispatched
    // before anything of Tauri (no window, no single-instance plugin, no WebView2, no log
    // plugin writing to stdout).
    let args: Vec<String> = std::env::args().collect();
    match mbox_viewer_lib::mcp::parse_args(&args) {
        Some(Ok(options)) => std::process::exit(mbox_viewer_lib::mcp::run_stdio(options)),
        Some(Err(message)) => std::process::exit(mbox_viewer_lib::mcp::startup_error(&message)),
        None => mbox_viewer_lib::run(),
    }
}
