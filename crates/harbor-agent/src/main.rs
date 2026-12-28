//! Harbor agent entry point: read JSON-lines requests from stdin, write one
//! JSON-lines response per request to stdout. Opens no network ports.
//! Exits on stdin EOF. `--version` prints the version for shell checks.

use std::io::{BufRead, Write};

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!(
            "{} {}",
            harbor_agent::constants::AGENT_NAME,
            harbor_agent::constants::AGENT_VERSION
        );
        return;
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let response = harbor_agent::handle_line(&line);
        if writeln!(out, "{response}").is_err() || out.flush().is_err() {
            break;
        }
    }
}
