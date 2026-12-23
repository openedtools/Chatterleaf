// No console window on Windows in release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // AE6: the release script asks a bundled program how it was built; nothing else starts
    if chatterleaf_lib::release::print_if_asked() {
        return;
    }
    // AE6: started by the earlier app's daily Windows task: one audio sweep while closed, no window
    if chatterleaf_lib::retention::headless::run_if_asked() {
        return;
    }
    // Started by the Windows uninstaller: the daily task goes with the app, no window
    if chatterleaf_lib::retention::task::remove_if_asked() {
        return;
    }
    // Started by Claude Desktop as the meeting connector: answer it, and open no window
    if chatterleaf_lib::connector::run_if_asked() {
        return;
    }
    chatterleaf_lib::run();
}
