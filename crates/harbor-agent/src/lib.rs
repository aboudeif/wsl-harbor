//! Harbor agent: JSON-lines request/response over stdin/stdout.
//! No network ports are opened, ever. One request per line:
//!
//!   {"id":1,"method":"apps.list","params":{},"confirm":false,"confirmRoot":false}
//!   {"id":1,"ok":true,"agentVersion":"1.0.1","protocol":1,"result":{...}}
//!   {"id":1,"ok":false,"agentVersion":"1.0.1","protocol":1,
//!    "error":{"code":"refused","message":"..."}}
//!
//! Rules enforced here, regardless of what the host asks:
//! - Mutating methods (packages.apply, cleanup.apply, users/groups
//!   changes, service actions, process kill, trash empty, file write)
//!   need `confirm:true`.
//! - Root is used only when the request carries `confirmRoot:true`.
//!   If the agent itself runs as root, root-requiring methods still refuse
//!   without that flag, so a host cannot silently escalate.
//! - With `confirmRoot:true` as a normal user, the agent re-executes itself
//!   via `sudo -n` (non-interactive); if sudo would need a password it fails
//!   with `root_unavailable` instead of hanging on a prompt.

pub mod apps;
pub mod cleanup;
pub mod constants;
pub mod exec;
pub mod files;
pub mod safety;
pub mod system;

use constants::*;
use safety::{is_root, AgentError, AgentResult};
use serde_json::{json, Value};

/// Methods that change the system and therefore require confirm:true.
/// The frontend only sends confirm after an explicit user action (a confirm
/// dialog or a direct action button); the agent refuses without it either way.
const CONFIRM_METHODS: &[&str] = &[
    "apps.install",
    "apps.remove",
    "apps.update",
    "packages.apply",
    "packages.refresh",
    "packages.sourceSetEnabled",
    "cleanup.apply",
    "users.create",
    "users.delete",
    "users.setGroups",
    "users.setSudo",
    "users.setShell",
    "groups.create",
    "groups.delete",
    "monitor.processKill",
    "monitor.serviceAction",
    "files.trashEmpty",
    "files.write",
];
/// Methods that always need root (account management, services).
const ROOT_METHODS: &[&str] = &[
    "users.create",
    "users.delete",
    "users.setGroups",
    "users.setSudo",
    "users.setShell",
    "groups.create",
    "groups.delete",
    "monitor.serviceAction",
];
/// Package mutations: root for system managers, per-user for snap/flatpak.
const PACKAGE_MUTATE_METHODS: &[&str] = &[
    "apps.install",
    "apps.remove",
    "apps.update",
    "packages.apply",
    "packages.refresh",
    "packages.sourceSetEnabled",
];

pub fn handle_line(line: &str) -> String {
    let response = match parse_request(line) {
        Ok(request) => {
            let id = request.get("id").cloned().unwrap_or(Value::Null);
            match dispatch(&request) {
                Ok(result) => json!({
                    "id": id, "ok": true,
                    "agentVersion": AGENT_VERSION, "protocol": PROTOCOL_VERSION,
                    "result": result,
                }),
                Err(e) => error_response(id, &e),
            }
        }
        Err(e) => error_response(Value::Null, &e),
    };
    response.to_string()
}

fn error_response(id: Value, e: &AgentError) -> Value {
    json!({
        "id": id, "ok": false,
        "agentVersion": AGENT_VERSION, "protocol": PROTOCOL_VERSION,
        "error": {"code": e.code, "message": e.message},
    })
}

fn parse_request(line: &str) -> AgentResult<Value> {
    if line.len() > MAX_REQUEST_BYTES {
        return Err(AgentError::invalid("request exceeds size limit"));
    }
    let value: Value = serde_json::from_str(line.trim())
        .map_err(|e| AgentError::invalid(format!("request is not valid JSON: {e}")))?;
    if !value.is_object() || value.get("method").and_then(Value::as_str).is_none() {
        return Err(AgentError::invalid(
            "request must be an object with a string \"method\"",
        ));
    }
    Ok(value)
}

fn flag(request: &Value, name: &str) -> bool {
    request.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn needs_root(method: &str, params: &Value) -> bool {
    if ROOT_METHODS.contains(&method) {
        return true;
    }
    if method == "cleanup.apply" {
        // Only /var/log and /var/cache paths need root; checked again there.
        return params
            .get("paths")
            .and_then(Value::as_array)
            .map(|paths| {
                paths
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|p| p.starts_with("/var/log") || p.starts_with("/var/cache"))
            })
            .unwrap_or(false);
    }
    if !PACKAGE_MUTATE_METHODS.contains(&method) {
        return false;
    }
    match params.get("manager").and_then(Value::as_str) {
        Some("snap") | Some("flatpak") => false,
        _ => true,
    }
}

pub fn dispatch(request: &Value) -> AgentResult<Value> {
    let method = request["method"].as_str().unwrap_or_default();
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    if !params.is_object() {
        return Err(AgentError::invalid("params must be an object"));
    }

    if CONFIRM_METHODS.contains(&method) && !flag(request, "confirm") {
        return Err(AgentError::new(
            "confirmation_required",
            format!("{method} changes the system; resend with confirm:true after user consent"),
        ));
    }

    if needs_root(method, &params) {
        if !flag(request, "confirmRoot") {
            return Err(AgentError::new(
                "root_confirmation_required",
                format!(
                    "{method} needs root; resend with confirmRoot:true after explicit user consent"
                ),
            ));
        }
        if !is_root() {
            return run_as_root(request);
        }
    }

    match method {
        "ping" => Ok(json!({"pong": true, "version": AGENT_VERSION, "protocol": PROTOCOL_VERSION})),
        "version" => Ok(json!({
            "name": AGENT_NAME, "version": AGENT_VERSION, "protocol": PROTOCOL_VERSION,
            "arch": std::env::consts::ARCH,
            "methods": METHODS,
        })),
        // Frontend contract (primary).
        "system.info" => system::system_info(),
        "packages.list" => apps::list(&params),
        "packages.search" => apps::search(&params),
        "packages.preview" => {
            let action = params
                .get("action")
                .and_then(Value::as_str)
                .ok_or_else(|| AgentError::invalid("action is required (install|remove|update)"))?;
            apps::preview(&params, action)
        }
        "packages.apply" => {
            let action = params
                .get("action")
                .and_then(Value::as_str)
                .ok_or_else(|| AgentError::invalid("action is required (install|remove|update)"))?;
            if !["install", "remove", "update"].contains(&action) {
                return Err(AgentError::invalid(format!("unknown action {action}")));
            }
            apps::mutate(&params, action)
        }
        "packages.refresh" => apps::refresh(&params),
        "packages.sources" => apps::sources(&params),
        "packages.sourceSetEnabled" => apps::source_set_enabled(&params),
        "files.list" => files::list(&params),
        "files.folderSizes" => files::folder_sizes(&params),
        "files.search" => files::search(&params),
        "files.copy" => files::copy(&params),
        "files.move" => files::move_path(&params),
        "files.rename" => files::rename(&params),
        "files.mkdir" => files::mkdir(&params),
        "files.compress" => files::compress(&params),
        "files.trash" => files::trash(&params),
        "files.trashList" => files::trash_list(),
        "files.trashRestore" => files::trash_restore(&params),
        "files.trashEmpty" => files::trash_empty(),
        "files.undo" => files::undo(&params),
        "files.duplicates" => files::duplicates(&params),
        "files.preview" => files::preview(&params),
        "files.write" => files::write(&params),
        // Windows-side file operations are intercepted by the host adapter
        // in src-tauri (it owns explorer.exe / code / drive-letter paths).
        "files.importWindows" | "files.exportWindows" | "files.openExternal" => {
            Err(AgentError::new(
                "host_only",
                format!("{method} is handled by the Windows host, not the in-distro agent"),
            ))
        }
        "cleanup.scan" => cleanup::scan(&params),
        "cleanup.preview" => cleanup::preview(&params),
        "cleanup.apply" => cleanup::apply(&params),
        "users.list" => system::users_list(),
        "users.create" => system::user_create(&params),
        "users.delete" => system::user_delete(&params),
        "users.setGroups" => system::user_set_groups(&params),
        "users.setSudo" => system::user_set_sudo(&params),
        "users.setShell" => system::user_set_shell(&params),
        "groups.create" => system::group_create(&params),
        "groups.delete" => system::group_delete(&params),
        "monitor.snapshot" => system::monitor_snapshot(),
        "monitor.processKill" => system::process_kill(&params),
        "monitor.serviceAction" => system::service_action(&params),
        "diagnostics.export" => system::diagnostics_export(&params),
        // Legacy aliases (pre-contract names), same implementations.
        "apps.list" => apps::list(&params),
        "apps.search" => apps::search(&params),
        "apps.preview" => {
            let action = params
                .get("action")
                .and_then(Value::as_str)
                .ok_or_else(|| AgentError::invalid("action is required (install|remove|update)"))?;
            apps::preview(&params, action)
        }
        "apps.install" => apps::mutate(&params, "install"),
        "apps.remove" => apps::mutate(&params, "remove"),
        "apps.update" => apps::mutate(&params, "update"),
        "apps.sources" => apps::sources(&params),
        "users.groups" => system::groups_list(),
        "users.sudoCheck" => system::sudo_check(&params),
        "monitor.processes" => system::processes(&params),
        "monitor.services" => system::services(),
        "monitor.ports" => system::ports(),
        "monitor.startup" => system::startup(),
        "monitor.cron" => system::cron(),
        "monitor.env" => system::env(),
        "diagnostics" => system::diagnostics(),
        _ => Err(AgentError::new(
            "unknown_method",
            format!("unknown method: {method}"),
        )),
    }
}

pub const METHODS: &[&str] = &[
    "ping",
    "version",
    "system.info",
    "packages.list",
    "packages.search",
    "packages.preview",
    "packages.apply",
    "packages.refresh",
    "packages.sources",
    "packages.sourceSetEnabled",
    "files.list",
    "files.folderSizes",
    "files.search",
    "files.copy",
    "files.move",
    "files.rename",
    "files.mkdir",
    "files.compress",
    "files.trash",
    "files.trashList",
    "files.trashRestore",
    "files.trashEmpty",
    "files.undo",
    "files.duplicates",
    "files.preview",
    "files.write",
    "files.importWindows",
    "files.exportWindows",
    "files.openExternal",
    "cleanup.scan",
    "cleanup.preview",
    "cleanup.apply",
    "users.list",
    "users.create",
    "users.delete",
    "users.setGroups",
    "users.setSudo",
    "users.setShell",
    "groups.create",
    "groups.delete",
    "monitor.snapshot",
    "monitor.processKill",
    "monitor.serviceAction",
    "diagnostics.export",
    // Legacy aliases.
    "apps.list",
    "apps.search",
    "apps.preview",
    "apps.install",
    "apps.remove",
    "apps.update",
    "apps.sources",
    "users.groups",
    "users.sudoCheck",
    "monitor.processes",
    "monitor.services",
    "monitor.ports",
    "monitor.startup",
    "monitor.cron",
    "monitor.env",
    "diagnostics",
];

/// Re-execute this binary under `sudo -n`, forwarding the single request.
/// The host may alternatively launch the agent as root itself
/// (`wsl -u root`) after consent; both paths require confirmRoot:true.
fn run_as_root(request: &Value) -> AgentResult<Value> {
    if std::env::var_os(ROOT_CHILD_ENV).is_some() {
        return Err(AgentError::new(
            "root_unavailable",
            "already re-executed but still not root",
        ));
    }
    let exe =
        std::env::current_exe().map_err(|e| AgentError::new("root_unavailable", e.to_string()))?;
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("sudo")
        .args(["-n", "--"])
        .arg(&exe)
        .env(ROOT_CHILD_ENV, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AgentError::new(
            "root_unavailable",
            format!("cannot run sudo: {e}. The host can launch the agent as root after consent instead."),
        ))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{request}");
    }
    let out = child
        .wait_with_output()
        .map_err(|e| AgentError::new("root_unavailable", e.to_string()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().last().unwrap_or_default();
    let parsed: Value = serde_json::from_str(line).map_err(|_| {
        AgentError::new(
            "root_unavailable",
            "sudo needs a password or is not configured for this user; \
             the host can launch the agent as root (wsl -u root) after explicit consent",
        )
    })?;
    if parsed["ok"].as_bool() == Some(true) {
        Ok(parsed["result"].clone())
    } else {
        Err(AgentError::new(
            "command_failed",
            parsed["error"]["message"]
                .as_str()
                .unwrap_or("root request failed")
                .to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(request: Value) -> Value {
        serde_json::from_str(&handle_line(&request.to_string())).unwrap()
    }

    #[test]
    fn ping_and_version() {
        let pong = call(json!({"id": 7, "method": "ping"}));
        assert_eq!(pong["id"], 7);
        assert_eq!(pong["ok"], true);
        assert_eq!(pong["protocol"], PROTOCOL_VERSION);
        let version = call(json!({"id": 1, "method": "version"}));
        assert_eq!(version["result"]["name"], "harbor-agent");
    }

    #[test]
    fn malformed_requests_get_structured_errors() {
        for line in ["not json", "[]", "{}", "{\"method\": 3}"] {
            let response: Value = serde_json::from_str(&handle_line(line)).unwrap();
            assert_eq!(response["ok"], false, "{line}");
            assert_eq!(response["error"]["code"], "invalid_params");
        }
        let unknown = call(json!({"id": 2, "method": "nope.nope"}));
        assert_eq!(unknown["error"]["code"], "unknown_method");
    }

    #[test]
    fn mutating_methods_require_confirmation() {
        for method in ["apps.install", "apps.remove", "cleanup.apply"] {
            let r = call(json!({"id": 1, "method": method, "params": {"package": "htop"}}));
            assert_eq!(r["error"]["code"], "confirmation_required", "{method}");
        }
    }

    #[test]
    fn root_methods_require_root_confirmation() {
        let r = call(json!({
            "id": 1, "method": "apps.install", "confirm": true,
            "params": {"package": "htop"},
        }));
        assert_eq!(r["error"]["code"], "root_confirmation_required");
    }

    #[test]
    fn essential_removal_refused_even_with_flags() {
        // confirmRoot without root would try sudo; use flatpak manager to stay
        // in-process while still exercising the essential-package guard.
        let r = call(json!({
            "id": 1, "method": "apps.remove", "confirm": true,
            "params": {"package": "systemd", "manager": "flatpak"},
        }));
        // Either flatpak is absent (not_available) or the guard fires; never ok.
        assert_eq!(r["ok"], false);
    }
}
