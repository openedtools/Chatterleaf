//! A read-only connector for AI assistants (spec F-MCP-1 to F-MCP-3). `quire --mcp` answers the
//! Model Context Protocol on standard input and output instead of opening a window.

pub mod claude_desktop;
pub mod commands;
pub mod protocol;
pub mod store;
pub mod tools;

#[cfg(test)]
mod test_library;

/// The command-line switch that starts the connector.
pub const FLAG: &str = "--mcp";

/// Runs the connector when the switch is given, and returns true so `main` stops there. Nothing
/// is logged and nothing but protocol messages is written to standard output (F-MCP-3).
pub fn run_if_requested() -> bool {
    if !std::env::args().skip(1).any(|a| a == FLAG) {
        return false;
    }
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return true;
    };
    runtime.block_on(serve());
    true
}

async fn serve() {
    use std::io::{BufRead, Write};
    let library = match crate::paths::app_data_dir().map(|dir| store::database_file(&dir)) {
        Some(db) if db.exists() => store::open_read_only(&db).await.ok(),
        _ => None,
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match input.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // A line that is not UTF-8 gets a parse error instead of ending the session
        let line = String::from_utf8_lossy(&bytes);
        if let Some(answer) = protocol::handle_line(line.trim_end(), library.as_ref()).await {
            if writeln!(stdout, "{answer}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
    if let Some(pool) = library {
        pool.close().await;
    }
}
