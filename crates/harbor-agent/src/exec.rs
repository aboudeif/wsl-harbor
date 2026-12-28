//! Child-process execution: argv arrays only, never a shell string.
//! Bounded output, hard timeout, deterministic locale.

use crate::constants::MAX_OUTPUT_BYTES;
use crate::safety::{redact_text, AgentError, AgentResult};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Output {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Run `program` with `args` (argv, no shell). Kills the child on timeout.
pub fn run(program: &str, args: &[&str], timeout_secs: u64) -> AgentResult<Output> {
    run_with_env(program, args, timeout_secs, &[])
}

pub fn run_with_env(
    program: &str,
    args: &[&str],
    timeout_secs: u64,
    extra_env: &[(&str, &str)],
) -> AgentResult<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("DEBIAN_FRONTEND", "noninteractive");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AgentError::new("not_available", format!("{program} is not installed"))
        } else {
            AgentError::from(e)
        }
    })?;

    let mut out_pipe = child.stdout.take().expect("stdout piped");
    let mut err_pipe = child.stderr.take().expect("stderr piped");
    let out_thread = std::thread::spawn(move || read_capped(&mut out_pipe));
    let err_thread = std::thread::spawn(move || read_capped(&mut err_pipe));

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AgentError::new(
                        "timeout",
                        format!("{program} timed out after {timeout_secs}s"),
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    Ok(Output {
        success: status.success(),
        code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: redact_text(&String::from_utf8_lossy(&stderr)),
    })
}

fn read_capped(pipe: &mut impl Read) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if buf.len() < MAX_OUTPUT_BYTES {
                    let take = n.min(MAX_OUTPUT_BYTES - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
                // Keep draining past the cap so the child never blocks.
            }
        }
    }
    buf
}

/// Is `program` on PATH (or an absolute path that exists and is executable)?
pub fn which(program: &str) -> Option<String> {
    if program.contains('/') {
        return is_executable(std::path::Path::new(program)).then(|| program.to_string());
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(program);
        if is_executable(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Convert a finished Output into an error when it failed.
pub fn ensure_success(out: &Output, what: &str) -> AgentResult<()> {
    if out.success {
        Ok(())
    } else {
        let detail = out.stderr.trim();
        let detail = if detail.is_empty() {
            out.stdout.trim()
        } else {
            detail
        };
        Err(AgentError::new(
            "command_failed",
            format!(
                "{what} failed (exit {:?}): {}",
                out.code,
                tail(detail, 2000)
            ),
        ))
    }
}

pub fn tail(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        text.chars().skip(count - max_chars).collect()
    }
}
