// No console window on Windows in release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Started by Claude Desktop as the meeting connector: answer it, and open no window
    if chatterleaf_lib::connector::run_if_asked() {
        return;
    }
    chatterleaf_lib::run();
}
