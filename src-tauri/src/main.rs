// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `mbox-viewer --mcp --token <token>`: MCP server on stdio, no window, no Tauri runtime.
    let args: Vec<String> = std::env::args().collect();
    if let Some(options) = mbox_viewer_lib::mcp::parse_args(&args) {
        std::process::exit(mbox_viewer_lib::mcp::run_stdio(options));
    }
    mbox_viewer_lib::run()
}
