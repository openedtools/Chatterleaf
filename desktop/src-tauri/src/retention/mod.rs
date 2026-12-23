//! How long recordings keep their audio (the earlier app's audio retention, in its own columns, so
//! a choice made in either app holds in both). `policy` decides when audio is due, `files` deletes
//! one recording's audio safely, `sweep` stamps and deletes, `commands` runs the sweep at start,
//! every hour and when the window comes to the front, and answers Settings.

pub mod commands;
pub mod files;
// AE6: the earlier app's daily Windows task starts this app with `--retention-sweep`
pub mod headless;
pub mod task;
// Parity: what Settings lists about storage
pub mod lists;
pub mod policy;
pub mod sweep;
