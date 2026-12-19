//! Binary entry point for the `des-mcp` local stdio MCP server.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

use std::io;

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(err) = des_mcp::serve_stdio(stdin.lock(), stdout.lock()) {
        eprintln!("des-mcp fatal I/O error: {err}");
        std::process::exit(1);
    }
}
