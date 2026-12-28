//! Harbor agent host commands.
//!
//! The agent (`crates/harbor-agent`) runs inside a distro and speaks
//! JSON-lines over stdin/stdout; it opens no network ports. The host spawns
//! it per request through `wsl.exe -d <distro> --exec ...`, writes one
//! request line, and reads one response line.
//!
//! Consent rules enforced here (the agent enforces its own copy too):
//! - Installing/updating/removing the agent requires `consent: true`.
//! - A stopped distro is never started implicitly: callers must pass
//!   `allow_start: true` (the UI asks the user first), otherwise the call
//!   fails with `distro_stopped`.
//! - Root is used only when the request itself carries `confirmRoot: true`,
//!   in which case the agent is launched with `wsl -u root`.
//! - WSL1 distros are supported with defined limitations (no systemd
//!   services; process/port data is best-effort) reported in status.
//!
//! Errors are JSON strings: `{"code":"...","message":"..."}` so the
//! frontend can branch on `code` (distro_stopped, consent_required,
//! agent_not_installed, agent_incompatible, timeout, ...).
//!
//! Distro listing reuses `WslService::list_distributions`, which already
//! handles wsl.exe UTF-16 output via `wsl_core::decode_wsl_output`.

use crate::constants::*;
use crate::settings;
use crate::utils::wsl_command;
use crate::wsl::{DistroState, WslService};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

fn harbor_error(code: &str, message: impl Into<String>) -> String {
    json!({"code": code, "message": message.into()}).to_string()
}

/// Fixed in-distro snippets. These are constants — no user input is ever
/// interpolated into them; the distro name travels as a wsl.exe argv element.
const SNIPPET_RUN_AGENT: &str = "exec \"$HOME/.local/share/wsl-harbor/harbor-agent\"";
const SNIPPET_INSTALL_AGENT: &str = "mkdir -p \"$HOME/.local/share/wsl-harbor\" && \
    cat > \"$HOME/.local/share/wsl-harbor/harbor-agent.tmp\" && \
    chmod 755 \"$HOME/.local/share/wsl-harbor/harbor-agent.tmp\" && \
    mv \"$HOME/.local/share/wsl-harbor/harbor-agent.tmp\" \
       \"$HOME/.local/share/wsl-harbor/harbor-agent\"";
const SNIPPET_REMOVE_AGENT: &str = "rm -f \"$HOME/.local/share/wsl-harbor/harbor-agent\"";
const SNIPPET_AGENT_PRESENT: &str = "test -x \"$HOME/.local/share/wsl-harbor/harbor-agent\"";

struct DistroInfo {
    name: String,
    state: DistroState,
    version: u8,
}

/// Resolve a distro and apply the stopped-distro consent rule.
fn resolve_distro(distro: &str, allow_start: bool) -> Result<DistroInfo, String> {
    if distro.trim().is_empty() {
        return Err(harbor_error("invalid_params", "distro name is required"));
    }
    let distros =
        WslService::list_distributions().map_err(|e| harbor_error("wsl_error", e.to_string()))?;
    let found = distros
        .into_iter()
        .find(|d| d.name.eq_ignore_ascii_case(distro))
        .ok_or_else(|| harbor_error("distro_not_found", format!("no such distro: {distro}")))?;
    if found.state != DistroState::Running && !allow_start {
        return Err(harbor_error(
            "distro_stopped",
            format!(
                "{} is not running. Ask the user, then retry with allow_start: true.",
                found.name
            ),
        ));
    }
    Ok(DistroInfo {
        name: found.name,
        state: found.state,
        version: found.version,
    })
}

fn wsl_program() -> String {
    settings::get_executable_paths().wsl
}

/// Spawn `wsl.exe -d <distro> [--user root] --exec /bin/sh -lc <snippet>`.
fn spawn_in_distro(distro: &str, as_root: bool, snippet: &str) -> Result<Child, String> {
    if cfg!(not(target_os = "windows")) {
        return Err(harbor_error(
            "unsupported_platform",
            "Harbor agent commands require Windows with WSL",
        ));
    }
    let mut cmd = wsl_command(&wsl_program());
    cmd.args(["-d", distro]);
    if as_root {
        cmd.args(["-u", "root"]);
    }
    cmd.args(["--exec", "/bin/sh", "-lc", snippet])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.spawn()
        .map_err(|e| harbor_error("wsl_error", format!("failed to run wsl.exe: {e}")))
}

/// Wait for a child with a deadline, feeding `input` to stdin first.
fn wait_with_input(
    mut child: Child,
    input: Option<&[u8]>,
    timeout_secs: u64,
) -> Result<(bool, String, String), String> {
    if let Some(mut stdin) = child.stdin.take() {
        if let Some(bytes) = input {
            let _ = stdin.write_all(bytes);
        }
        // Dropping stdin closes it: the agent exits after answering.
    }
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = out_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = err_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(harbor_error(
                        "timeout",
                        format!("agent did not answer within {timeout_secs}s"),
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(harbor_error("wsl_error", e.to_string())),
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    // Agent output is UTF-8 JSON; wsl.exe's own messages may be UTF-16.
    // decode_wsl_output (already used for distro listing) handles both.
    Ok((
        status.success(),
        wsl_core::decode_wsl_output(&stdout),
        wsl_core::decode_wsl_output(&stderr),
    ))
}

fn timeout_for_method(method: &str) -> u64 {
    if HARBOR_MUTATE_METHODS.contains(&method) {
        HARBOR_TIMEOUT_MUTATE_SECS
    } else if HARBOR_FILE_METHODS.contains(&method) {
        HARBOR_TIMEOUT_FILE_SECS
    } else {
        HARBOR_TIMEOUT_DEFAULT_SECS
    }
}

pub fn validate_request(request: &Value) -> Result<String, String> {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(|| harbor_error("invalid_params", "request.method is required"))?;
    if !HARBOR_METHOD_PREFIXES
        .iter()
        .any(|p| method == p.trim_end_matches('.') || method.starts_with(p))
    {
        return Err(harbor_error(
            "invalid_params",
            format!("method not allowed: {method}"),
        ));
    }
    if request.to_string().len() > HARBOR_MAX_REQUEST_BYTES {
        return Err(harbor_error("invalid_params", "request exceeds size limit"));
    }
    Ok(method.to_string())
}

/// Check an agent response envelope for protocol compatibility.
pub fn check_compatible(response: &Value) -> Result<(), String> {
    match response.get("protocol").and_then(Value::as_u64) {
        Some(p) if p == HARBOR_AGENT_PROTOCOL => Ok(()),
        other => Err(harbor_error(
            "agent_incompatible",
            format!(
                "agent protocol {:?} does not match host protocol {}; update the agent",
                other, HARBOR_AGENT_PROTOCOL
            ),
        )),
    }
}

fn run_agent_request(info: &DistroInfo, request: &Value) -> Result<Value, String> {
    let method = validate_request(request)?;
    // Root launch only for allowlisted root-capable methods, and only when
    // the request carries the user's explicit confirmRoot consent.
    let as_root = request
        .get("confirmRoot")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && HARBOR_ROOT_METHODS.contains(&method.as_str());
    let child = spawn_in_distro(&info.name, as_root, SNIPPET_RUN_AGENT)?;
    let line = format!("{request}\n");
    let (success, stdout, stderr) =
        wait_with_input(child, Some(line.as_bytes()), timeout_for_method(&method))?;
    let response_line = stdout
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('{'));
    match response_line {
        Some(text) => {
            let parsed: Value = serde_json::from_str(text).map_err(|e| {
                harbor_error("agent_error", format!("unparseable agent response: {e}"))
            })?;
            check_compatible(&parsed)?;
            Ok(parsed)
        }
        None => {
            // No JSON: most likely the binary is missing (sh exit 127).
            if stderr.contains("harbor-agent") || !success {
                Err(harbor_error(
                    "agent_not_installed",
                    format!(
                        "harbor-agent is not installed in {} (or failed to start): {}",
                        info.name,
                        stderr.trim()
                    ),
                ))
            } else {
                Err(harbor_error("agent_error", "agent produced no response"))
            }
        }
    }
}

fn wsl1_limitations(version: u8) -> Vec<&'static str> {
    if version == 1 {
        vec![
            "WSL1: no systemd, monitor.services reports init \"none\"",
            "WSL1: process and port data is best-effort",
            "WSL1: snap/flatpak are generally unavailable",
        ]
    } else {
        Vec::new()
    }
}

/// Agent status for a distro: installed?, version, protocol, WSL version.
#[tauri::command]
pub async fn harbor_agent_status(
    distro: String,
    allow_start: Option<bool>,
) -> Result<Value, String> {
    let info = resolve_distro(&distro, allow_start.unwrap_or(false))?;
    let base = json!({
        "distro": info.name,
        "state": format!("{:?}", info.state),
        "wslVersion": info.version,
        "limitations": wsl1_limitations(info.version),
        "expectedAgentVersion": HARBOR_AGENT_VERSION,
        "expectedProtocol": HARBOR_AGENT_PROTOCOL,
    });
    // Probe presence first so a missing agent is a status, not an error.
    let child = spawn_in_distro(&info.name, false, SNIPPET_AGENT_PRESENT)?;
    let (present, _, _) = wait_with_input(child, None, HARBOR_TIMEOUT_DEFAULT_SECS)?;
    if !present {
        let mut result = base;
        result["installed"] = json!(false);
        return Ok(result);
    }
    let ping = run_agent_request(&info, &json!({"id": 0, "method": "ping", "params": {}}))?;
    let mut result = base;
    result["installed"] = json!(true);
    result["agentVersion"] = ping["agentVersion"].clone();
    result["protocol"] = ping["protocol"].clone();
    result["compatible"] = json!(check_compatible(&ping).is_ok());
    result["updateAvailable"] = json!(ping["agentVersion"].as_str() != Some(HARBOR_AGENT_VERSION));
    Ok(result)
}

fn resource_for_arch(arch: &str) -> Result<&'static str, String> {
    match arch.trim() {
        "x86_64" | "amd64" => Ok(HARBOR_AGENT_RESOURCE_X86_64),
        "aarch64" | "arm64" => Ok(HARBOR_AGENT_RESOURCE_AARCH64),
        other => Err(harbor_error(
            "unsupported_arch",
            format!("no bundled harbor-agent for architecture {other}"),
        )),
    }
}

/// Candidate locations of a bundled agent binary inside the resource dir.
///
/// Tauri's list-form `bundle.resources: ["resources/*"]` preserves the
/// source directory structure, so the installed file lives at
/// `<resource_dir>/resources/<name>` (verified in the v1.0.0 MSI: a
/// `resources` directory containing both `harbor-agent-*-musl` files).
/// The flat `<resource_dir>/<name>` layout is kept as a fallback so a
/// future bundling change (or a dev layout) cannot break agent install
/// the way v1.0.0 did, when only the flat path was checked.
pub fn agent_resource_candidates(
    resource_dir: &std::path::Path,
    resource_name: &str,
) -> Vec<std::path::PathBuf> {
    vec![
        resource_dir.join("resources").join(resource_name),
        resource_dir.join(resource_name),
    ]
}

/// First existing candidate, or `None` when the bundle is incomplete.
pub fn resolve_agent_resource(
    resource_dir: &std::path::Path,
    resource_name: &str,
) -> Option<std::path::PathBuf> {
    agent_resource_candidates(resource_dir, resource_name)
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// Install or update the agent inside a distro. Requires explicit consent.
#[tauri::command]
pub async fn harbor_agent_install(
    app: AppHandle,
    distro: String,
    consent: bool,
    allow_start: Option<bool>,
) -> Result<Value, String> {
    if !consent {
        return Err(harbor_error(
            "consent_required",
            "installing the agent inside a distro requires explicit user consent",
        ));
    }
    let info = resolve_distro(&distro, allow_start.unwrap_or(false))?;

    // Detect arch inside the distro (fixed argv, no shell).
    let mut cmd = wsl_command(&wsl_program());
    cmd.args(["-d", &info.name, "--exec", "uname", "-m"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd
        .spawn()
        .map_err(|e| harbor_error("wsl_error", e.to_string()))?;
    let (_, arch_out, _) = wait_with_input(child, None, HARBOR_TIMEOUT_DEFAULT_SECS)?;
    let resource_name = resource_for_arch(arch_out.trim())?;

    let resource_dir = app
        .path()
        .resource_dir()
        .map_err(|e| harbor_error("agent_error", e.to_string()))?;
    let resource_path = resolve_agent_resource(&resource_dir, resource_name).ok_or_else(|| {
        harbor_error(
            "agent_binary_missing",
            "The Harbor agent file that ships with WSL Harbor could not be found, \
             so it cannot be installed into the distribution. Reinstalling WSL Harbor \
             should restore it; if the problem continues, please report it as a bug.",
        )
    })?;
    let binary = std::fs::read(&resource_path).map_err(|e| {
        harbor_error(
            "agent_binary_missing",
            format!(
                "The Harbor agent file that ships with WSL Harbor could not be read ({e}). \
                 Reinstalling WSL Harbor should restore it; if the problem continues, \
                 please report it as a bug."
            ),
        )
    })?;

    let child = spawn_in_distro(&info.name, false, SNIPPET_INSTALL_AGENT)?;
    let (success, _, stderr) = wait_with_input(child, Some(&binary), HARBOR_TIMEOUT_FILE_SECS)?;
    if !success {
        return Err(harbor_error(
            "agent_error",
            format!("agent install failed: {}", stderr.trim()),
        ));
    }
    // Verify the freshly installed agent answers and is compatible.
    let ping = run_agent_request(&info, &json!({"id": 0, "method": "ping", "params": {}}))?;
    Ok(json!({
        "distro": info.name,
        "installed": true,
        "agentVersion": ping["agentVersion"],
        "protocol": ping["protocol"],
        "path": format!("~/{}", HARBOR_AGENT_RELATIVE_PATH),
    }))
}

/// Remove the agent from a distro. Requires explicit consent.
#[tauri::command]
pub async fn harbor_agent_remove(
    distro: String,
    consent: bool,
    allow_start: Option<bool>,
) -> Result<Value, String> {
    if !consent {
        return Err(harbor_error(
            "consent_required",
            "removing the agent from a distro requires explicit user consent",
        ));
    }
    let info = resolve_distro(&distro, allow_start.unwrap_or(false))?;
    let child = spawn_in_distro(&info.name, false, SNIPPET_REMOVE_AGENT)?;
    let (success, _, stderr) = wait_with_input(child, None, HARBOR_TIMEOUT_DEFAULT_SECS)?;
    if !success {
        return Err(harbor_error(
            "agent_error",
            format!("agent removal failed: {}", stderr.trim()),
        ));
    }
    Ok(json!({"distro": info.name, "installed": false}))
}

/// Forward one JSON request to the agent in a distro and return its response
/// envelope unchanged: `{id, ok, agentVersion, protocol, result|error}`.
/// `request.confirm` / `request.confirmRoot` carry the user's consent for
/// mutating / root operations; the agent refuses without them.
#[tauri::command]
pub async fn harbor_agent_request(
    distro: String,
    request: Value,
    allow_start: Option<bool>,
) -> Result<Value, String> {
    let info = resolve_distro(&distro, allow_start.unwrap_or(false))?;
    let method = validate_request(&request)?;
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    match method.as_str() {
        "files.openExternal" => open_external(&info, &params),
        "files.importWindows" | "files.exportWindows" => windows_copy(&info, &method, &params),
        "cleanup.scan" => {
            let mut response = run_agent_request(&info, &request)?;
            enrich_cleanup_scan(&info, &mut response);
            Ok(response)
        }
        _ => run_agent_request(&info, &request),
    }
}

// ==================== Host adapter ====================
//
// The agent speaks the frontend contract directly. Three methods are
// host-only because they touch Windows itself; the adapter translates them
// into agent file operations (import/export) or Windows programs
// (openExternal). cleanup.scan is enriched with the VHDX file size, which
// only the host can see.

/// Convert a Windows path to its in-distro path:
/// `C:\Users\me\file` -> `/mnt/c/Users/me/file`,
/// `\\wsl.localhost\Ubuntu\home\me` -> `/home/me`.
pub fn windows_to_linux_path(path: &str) -> Result<String, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(harbor_error("invalid_params", "empty Windows path"));
    }
    let normalized = trimmed.replace('/', "\\");
    let lower = normalized.to_ascii_lowercase();
    for prefix in ["\\\\wsl.localhost\\", "\\\\wsl$\\"] {
        if lower.starts_with(prefix) {
            let rest = &normalized[prefix.len()..];
            // Skip the distro name segment.
            let after_distro = rest.split_once('\\').map(|(_, tail)| tail).unwrap_or("");
            return Ok(format!("/{}", after_distro.replace('\\', "/")));
        }
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = normalized[3..].replace('\\', "/");
        return Ok(format!("/mnt/{drive}/{rest}"));
    }
    Err(harbor_error(
        "invalid_params",
        format!(
            "cannot translate Windows path {path:?} (expected a drive path like C:\\Users\\... )"
        ),
    ))
}

/// Convert an in-distro path to a Windows path Explorer can open.
pub fn linux_to_windows_path(distro: &str, path: &str) -> String {
    if let Some(rest) = path.strip_prefix("/mnt/") {
        let mut parts = rest.splitn(2, '/');
        if let (Some(drive), Some(tail)) = (parts.next(), parts.next()) {
            if drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic()) {
                return format!(
                    "{}:\\{}",
                    drive.to_ascii_uppercase(),
                    tail.replace('/', "\\")
                );
            }
        }
    }
    format!(
        "\\\\wsl.localhost\\{}\\{}",
        distro,
        path.trim_start_matches('/').replace('/', "\\")
    )
}

fn ack_envelope(message: String) -> Value {
    json!({
        "id": 0, "ok": true,
        "agentVersion": HARBOR_AGENT_VERSION, "protocol": HARBOR_AGENT_PROTOCOL,
        "result": {"ok": true, "message": message},
    })
}

fn spawn_detached(program: &str, args: &[&str]) -> Result<(), String> {
    if cfg!(not(target_os = "windows")) {
        return Err(harbor_error(
            "unsupported_platform",
            "opening Windows programs requires Windows",
        ));
    }
    std::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| harbor_error("host_error", format!("failed to start {program}: {e}")))
}

fn shell_single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// files.openExternal: vscode / terminal / explorer, on the Windows side.
fn open_external(info: &DistroInfo, params: &Value) -> Result<Value, String> {
    let path = params
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| harbor_error("invalid_params", "path is required"))?;
    let app = params.get("app").and_then(Value::as_str).unwrap_or("");
    match app {
        "explorer" => {
            let windows_path = linux_to_windows_path(&info.name, path);
            spawn_detached("explorer.exe", &[&windows_path])?;
            Ok(ack_envelope(format!("opened {path} in File Explorer")))
        }
        "vscode" => {
            let ide = settings::get_settings().ide_command;
            let ide = if ide.trim().is_empty() {
                "code".to_string()
            } else {
                ide
            };
            let remote = format!("wsl+{}", info.name);
            // The IDE command is the user's own setting (same trust as the
            // existing open_ide command); path travels as an argv element.
            spawn_detached("cmd", &["/C", &ide, "--remote", &remote, path])?;
            Ok(ack_envelope(format!("opened {path} in {ide}")))
        }
        "terminal" => {
            let terminal_command = settings::get_settings().terminal_command;
            let command = format!("cd {} && exec bash -l", shell_single_quote(path));
            WslService::open_terminal_with_command(&info.name, None, &command, &terminal_command)
                .map_err(|e| harbor_error("host_error", e.to_string()))?;
            Ok(ack_envelope(format!("opened a terminal in {path}")))
        }
        other => Err(harbor_error(
            "invalid_params",
            format!("unknown app {other:?} (expected vscode, terminal or explorer)"),
        )),
    }
}

/// files.importWindows / files.exportWindows: translate paths, then let the
/// agent do the copy inside the distro.
fn windows_copy(info: &DistroInfo, method: &str, params: &Value) -> Result<Value, String> {
    let (sources, destination) = if method == "files.importWindows" {
        let windows_paths = params
            .get("windowsPaths")
            .and_then(Value::as_array)
            .ok_or_else(|| harbor_error("invalid_params", "windowsPaths array is required"))?;
        let mut sources = Vec::new();
        for item in windows_paths {
            let raw = item
                .as_str()
                .ok_or_else(|| harbor_error("invalid_params", "windowsPaths must be strings"))?;
            sources.push(windows_to_linux_path(raw)?);
        }
        let destination = params
            .get("destination")
            .and_then(Value::as_str)
            .ok_or_else(|| harbor_error("invalid_params", "destination is required"))?
            .to_string();
        (sources, destination)
    } else {
        let paths = params
            .get("paths")
            .and_then(Value::as_array)
            .ok_or_else(|| harbor_error("invalid_params", "paths array is required"))?;
        let mut sources = Vec::new();
        for item in paths {
            sources.push(
                item.as_str()
                    .ok_or_else(|| harbor_error("invalid_params", "paths must be strings"))?
                    .to_string(),
            );
        }
        let windows_destination = params
            .get("windowsDestination")
            .and_then(Value::as_str)
            .ok_or_else(|| harbor_error("invalid_params", "windowsDestination is required"))?;
        (sources, windows_to_linux_path(windows_destination)?)
    };
    if sources.is_empty() {
        return Err(harbor_error("invalid_params", "nothing to copy"));
    }
    let agent_request = json!({
        "id": 0,
        "method": "files.copy",
        "params": {"sources": sources, "destination": destination},
    });
    run_agent_request(info, &agent_request)
}

/// Add the VHDX file size (host-only knowledge) to a cleanup.scan result.
/// Virtual size / reclaimable space are not guessed: the UI shows its own
/// suggestion text and the existing Compact dialog does the real work.
fn enrich_cleanup_scan(info: &DistroInfo, response: &mut Value) {
    if info.version != 2 {
        return;
    }
    use crate::wsl::executor::{resource_monitor, ResourceMonitor};
    if let Some(size) = resource_monitor().get_distro_vhdx_size(&info.name) {
        if let Some(result) = response.get_mut("result") {
            result["vhdx"] = json!({"fileSizeBytes": size});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_validation() {
        assert!(validate_request(&json!({"method": "apps.list"})).is_ok());
        assert!(validate_request(&json!({"method": "ping"})).is_ok());
        assert!(validate_request(&json!({"method": "diagnostics"})).is_ok());
        assert!(validate_request(&json!({"method": "shell.exec"})).is_err());
        assert!(validate_request(&json!({})).is_err());
    }

    #[test]
    fn compatibility_check() {
        assert!(check_compatible(&json!({"protocol": HARBOR_AGENT_PROTOCOL})).is_ok());
        let err = check_compatible(&json!({"protocol": 999})).unwrap_err();
        assert!(err.contains("agent_incompatible"));
        assert!(check_compatible(&json!({})).is_err());
    }

    #[test]
    fn arch_mapping() {
        assert_eq!(
            resource_for_arch("x86_64").unwrap(),
            HARBOR_AGENT_RESOURCE_X86_64
        );
        assert_eq!(
            resource_for_arch("aarch64\n").unwrap(),
            HARBOR_AGENT_RESOURCE_AARCH64
        );
        assert!(resource_for_arch("riscv64").is_err());
    }

    #[test]
    fn timeout_classes() {
        assert_eq!(
            timeout_for_method("packages.apply"),
            HARBOR_TIMEOUT_MUTATE_SECS
        );
        assert_eq!(timeout_for_method("files.copy"), HARBOR_TIMEOUT_FILE_SECS);
        assert_eq!(timeout_for_method("ping"), HARBOR_TIMEOUT_DEFAULT_SECS);
    }

    #[test]
    fn wsl1_limitations_defined() {
        assert!(!wsl1_limitations(1).is_empty());
        assert!(wsl1_limitations(2).is_empty());
    }

    #[test]
    fn windows_path_translation() {
        assert_eq!(
            windows_to_linux_path(r"C:\Users\me\Downloads\a.txt").unwrap(),
            "/mnt/c/Users/me/Downloads/a.txt"
        );
        assert_eq!(windows_to_linux_path(r"D:\work").unwrap(), "/mnt/d/work");
        assert_eq!(
            windows_to_linux_path(r"\\wsl.localhost\Ubuntu\home\me\x").unwrap(),
            "/home/me/x"
        );
        assert_eq!(
            windows_to_linux_path(r"\\wsl$\Ubuntu\home\me").unwrap(),
            "/home/me"
        );
        assert!(windows_to_linux_path("relative\\path").is_err());
        assert!(windows_to_linux_path("").is_err());
        assert_eq!(
            linux_to_windows_path("Ubuntu", "/home/me/projects"),
            r"\\wsl.localhost\Ubuntu\home\me\projects"
        );
        assert_eq!(
            linux_to_windows_path("Ubuntu", "/mnt/c/Users/me"),
            r"C:\Users\me"
        );
    }

    #[test]
    fn frontend_methods_allowed() {
        for method in [
            "system.info",
            "packages.list",
            "packages.apply",
            "packages.sourceSetEnabled",
            "files.trashEmpty",
            "files.openExternal",
            "cleanup.preview",
            "users.setSudo",
            "groups.create",
            "monitor.snapshot",
            "monitor.serviceAction",
            "diagnostics.export",
        ] {
            assert!(
                validate_request(&json!({"method": method})).is_ok(),
                "{method}"
            );
        }
        assert!(validate_request(&json!({"method": "shell.exec"})).is_err());
    }

    #[test]
    fn agent_resource_resolution_covers_both_layouts() {
        let base =
            std::env::temp_dir().join(format!("wsl-harbor-resource-test-{}", std::process::id()));
        let nested_dir = base.join("resources");
        std::fs::create_dir_all(&nested_dir).unwrap();
        let name = HARBOR_AGENT_RESOURCE_X86_64;

        // Nothing bundled yet: no candidate resolves.
        assert!(resolve_agent_resource(&base, name).is_none());

        // Installed layout (Tauri list-form resources preserve structure):
        // <resource_dir>/resources/<name> — the v1.0.0 bug was looking
        // only at the flat path below.
        let nested = nested_dir.join(name);
        std::fs::write(&nested, b"agent").unwrap();
        assert_eq!(resolve_agent_resource(&base, name), Some(nested.clone()));

        // Flat fallback layout still resolves when only it exists.
        std::fs::remove_file(&nested).unwrap();
        let flat = base.join(name);
        std::fs::write(&flat, b"agent").unwrap();
        assert_eq!(resolve_agent_resource(&base, name), Some(flat));

        // Candidate order: nested (real installer layout) first.
        let candidates = agent_resource_candidates(&base, name);
        assert_eq!(candidates[0], base.join("resources").join(name));
        assert_eq!(candidates[1], base.join(name));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn errors_are_structured_json() {
        let parsed: Value = serde_json::from_str(&harbor_error("x", "y")).unwrap();
        assert_eq!(parsed["code"], "x");
        assert_eq!(parsed["message"], "y");
    }
}
