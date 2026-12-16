#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use log;
use env_logger;

fn main() {
    // The daily audio check from Task Scheduler: one sweep, no window (plan PK3)
    if app_lib::retention::scheduled::run_if_requested() {
        return;
    }
    // `quire --mcp`: the read-only connector for AI assistants on standard input and output, no
    // window and no logger, so standard output carries protocol messages only (spec F-MCP-3)
    if app_lib::mcp::run_if_requested() {
        return;
    }
    std::env::set_var("RUST_LOG", "info");
    // Logs also go to a file, so a problem on a PC without a console can be looked into: counts,
    // timings and errors only, never what was said (the logs lint keeps it that way)
    let mut builder = env_logger::Builder::from_default_env();
    if let Some(file) = app_lib::log_file::open() {
        builder.target(env_logger::Target::Pipe(Box::new(file)));
    }
    builder.init();

    // Async logger will be initialized lazily when first needed (after Tauri runtime starts)
    // The version in the log, so a log sent in says which build wrote it
    log::info!("Starting Chatterleaf {}", env!("CARGO_PKG_VERSION"));
    app_lib::run();
}
