//! Users, groups, monitoring, and diagnostics. No secrets leave this module:
//! env values and command lines are redacted before serialization.
//! Speaks the frontend contract (isSudo/system, snapshot sections, ...).

use crate::apps::{detect_managers, managers_info, os_release};
use crate::constants::*;
use crate::exec::{ensure_success, run, tail, which};
use crate::safety::{
    home_dir, iso8601_utc, redact_env_value, redact_text, validate_account_name, AgentError,
    AgentResult,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn read_lines(path: &str) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

fn group_map() -> BTreeMap<String, Vec<String>> {
    let mut map = BTreeMap::new();
    for line in read_lines("/etc/group") {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 4 {
            let members = if f[3].is_empty() {
                Vec::new()
            } else {
                f[3].split(',').map(str::to_string).collect()
            };
            map.insert(f[0].to_string(), members);
        }
    }
    map
}

fn groups_json() -> Vec<Value> {
    let mut groups = Vec::new();
    for line in read_lines("/etc/group") {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 4 {
            groups.push(json!({
                "name": f[0],
                "gid": f[2].parse::<u32>().unwrap_or(0),
                "members": if f[3].is_empty() { Vec::<String>::new() }
                           else { f[3].split(',').map(str::to_string).collect() },
            }));
        }
    }
    groups
}

fn users_json() -> Vec<Value> {
    let groups = group_map();
    // Primary group per gid, so a user's own group shows even though
    // /etc/group does not list them as a member of it.
    let gid_names: BTreeMap<u32, String> = read_lines("/etc/group")
        .iter()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            if f.len() >= 3 {
                f[2].parse::<u32>().ok().map(|gid| (gid, f[0].to_string()))
            } else {
                None
            }
        })
        .collect();
    let mut users = Vec::new();
    for line in read_lines("/etc/passwd") {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() < 7 {
            continue;
        }
        let uid: u32 = f[2].parse().unwrap_or(0);
        let gid: u32 = f[3].parse().unwrap_or(0);
        let mut user_groups: Vec<String> = groups
            .iter()
            .filter(|(_, members)| members.iter().any(|m| m == f[0]))
            .map(|(name, _)| name.clone())
            .collect();
        if let Some(primary) = gid_names.get(&gid) {
            if !user_groups.contains(primary) {
                user_groups.push(primary.clone());
            }
        }
        user_groups.sort();
        let is_sudo = uid == 0
            || user_groups
                .iter()
                .any(|g| SUDO_GROUPS.contains(&g.as_str()));
        let is_human = (HUMAN_UID_MIN..NOBODY_UID).contains(&uid);
        users.push(json!({
            "name": f[0], "uid": uid, "gid": gid,
            "home": f[5], "shell": f[6],
            "isHuman": is_human,
            "system": !is_human,
            "groups": user_groups,
            "isSudo": is_sudo,
            "canSudo": is_sudo,
        }));
    }
    users
}

/// Frontend users.list: users and groups in one answer.
pub fn users_list() -> AgentResult<Value> {
    Ok(json!({"users": users_json(), "groups": groups_json()}))
}

pub fn groups_list() -> AgentResult<Value> {
    Ok(json!({"groups": groups_json()}))
}

/// Sudo check for the current user (or `params.name`).
pub fn sudo_check(params: &Value) -> AgentResult<Value> {
    let users = users_json();
    let wanted = params.get("name").and_then(Value::as_str);
    let current_uid = crate::safety::effective_uid();
    let user = users.iter().find(|u| match wanted {
        Some(name) => u["name"] == name,
        None => u["uid"].as_u64() == current_uid.map(u64::from),
    });
    match user {
        Some(u) => Ok(json!({
            "name": u["name"], "canSudo": u["canSudo"], "isSudo": u["isSudo"],
            "groups": u["groups"],
            "basis": "membership in sudo/wheel/admin group (sudoers files are not read)",
        })),
        None => Ok(
            json!({"name": wanted, "canSudo": false, "isSudo": false, "groups": [],
                          "basis": "user not found in /etc/passwd"}),
        ),
    }
}

/// system.info for the Harbor header and manager picker.
pub fn system_info() -> AgentResult<Value> {
    let release = os_release();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let current_uid = crate::safety::effective_uid();
    let current_user = users_json()
        .into_iter()
        .find(|u| u["uid"].as_u64() == current_uid.map(u64::from))
        .and_then(|u| u["name"].as_str().map(str::to_string))
        .or_else(|| std::env::var("USER").ok());
    Ok(json!({
        "distro": release.get("ID"),
        "osName": release.get("PRETTY_NAME").or_else(|| release.get("NAME")),
        "osVersion": release.get("VERSION_ID"),
        "kernel": kernel,
        "homeDir": home_dir().map(|p| p.to_string_lossy().into_owned()).ok(),
        "currentUser": current_user,
        "managers": managers_info(),
        "features": {
            "trash": true, "duplicates": true, "preview": true,
            "cleanup": true, "users": true, "monitoring": true,
            "diagnostics": true, "undo": true,
        },
        "agentVersion": AGENT_VERSION,
        "protocol": PROTOCOL_VERSION,
    }))
}

// ==================== User / group mutations ====================
// Caller (dispatch) enforces confirm:true + confirmRoot:true and root.
// Every command is argv; names/shells/groups are validated first.

fn param_name(params: &Value) -> AgentResult<String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("name is required"))?;
    validate_account_name(name)?;
    Ok(name.to_string())
}

fn param_groups(params: &Value) -> AgentResult<Vec<String>> {
    let mut groups = Vec::new();
    if let Some(array) = params.get("groups").and_then(Value::as_array) {
        let existing = group_map();
        for item in array {
            let group = item
                .as_str()
                .ok_or_else(|| AgentError::invalid("groups must be strings"))?;
            validate_account_name(group)?;
            if !existing.contains_key(group) {
                return Err(AgentError::invalid(format!("group {group} does not exist")));
            }
            groups.push(group.to_string());
        }
    }
    Ok(groups)
}

fn param_shell(params: &Value) -> AgentResult<String> {
    let shell = params
        .get("shell")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("shell is required"))?;
    if !shell.starts_with('/') || shell.contains(char::is_whitespace) || shell.contains('\0') {
        return Err(AgentError::invalid("shell must be an absolute path"));
    }
    let listed = read_lines("/etc/shells").iter().any(|l| l.trim() == shell);
    if !listed && which(shell).is_none() {
        return Err(AgentError::invalid(format!(
            "shell {shell} is not installed in this distro"
        )));
    }
    Ok(shell.to_string())
}

fn find_user(name: &str) -> Option<Value> {
    users_json().into_iter().find(|u| u["name"] == name)
}

/// Refuse account mutations on root / system accounts / nobody.
fn ensure_mutable_user(name: &str) -> AgentResult<Value> {
    let user = find_user(name)
        .ok_or_else(|| AgentError::new("not_found", format!("no such user: {name}")))?;
    if user["system"].as_bool() == Some(true) {
        return Err(AgentError::refused(format!(
            "{name} is a system account; Harbor only manages regular users"
        )));
    }
    Ok(user)
}

fn sudo_group() -> Option<&'static str> {
    let groups = group_map();
    SUDO_GROUPS
        .iter()
        .copied()
        .find(|g| groups.contains_key(*g))
}

fn run_account_tool(program: &str, args: &[&str], what: &str) -> AgentResult<Value> {
    if which(program).is_none() {
        return Err(AgentError::new(
            "not_available",
            format!("{program} is not installed in this distro, so Harbor cannot {what} here"),
        ));
    }
    let out = run(program, args, TIMEOUT_QUERY_SECS)?;
    ensure_success(&out, what)?;
    Ok(json!({
        "ok": true,
        "message": format!("{what} done"),
        "output": tail(out.stdout.trim(), OUTPUT_TAIL_CHARS),
        "command": format!("sudo {program} {}", args.join(" ")),
    }))
}

pub fn user_create(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    if find_user(&name).is_some() {
        return Err(AgentError::new(
            "already_exists",
            format!("user {name} already exists"),
        ));
    }
    let shell = param_shell(params)?;
    let mut groups = param_groups(params)?;
    let want_sudo = params.get("sudo").and_then(Value::as_bool).unwrap_or(false);
    if want_sudo {
        let group = sudo_group().ok_or_else(|| {
            AgentError::new(
                "not_available",
                "no sudo/wheel/admin group exists in this distro",
            )
        })?;
        if !groups.iter().any(|g| g == group) {
            groups.push(group.to_string());
        }
    }
    if which("useradd").is_some() {
        let joined = groups.join(",");
        let mut args: Vec<&str> = vec!["-m", "-s", &shell];
        if !groups.is_empty() {
            args.push("-G");
            args.push(&joined);
        }
        args.push(&name);
        run_account_tool("useradd", &args, &format!("create user {name}"))
    } else if which("adduser").is_some() {
        // BusyBox/Alpine adduser.
        let result = run_account_tool(
            "adduser",
            &["-D", "-s", &shell, &name],
            &format!("create user {name}"),
        )?;
        for group in &groups {
            let out = run("adduser", &[&name, group], TIMEOUT_QUERY_SECS)?;
            ensure_success(&out, &format!("add {name} to group {group}"))?;
        }
        Ok(result)
    } else {
        Err(AgentError::new(
            "not_available",
            "neither useradd nor adduser is installed in this distro",
        ))
    }
}

pub fn user_delete(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    ensure_mutable_user(&name)?;
    if find_user(&name).and_then(|u| u["uid"].as_u64())
        == crate::safety::effective_uid().map(u64::from)
    {
        return Err(AgentError::refused(
            "refusing to delete the user Harbor is running as",
        ));
    }
    let remove_home = params
        .get("removeHome")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if which("userdel").is_some() {
        let mut args: Vec<&str> = Vec::new();
        if remove_home {
            args.push("-r");
        }
        args.push(&name);
        run_account_tool("userdel", &args, &format!("delete user {name}"))
    } else if which("deluser").is_some() {
        let mut args: Vec<&str> = Vec::new();
        if remove_home {
            args.push("--remove-home");
        }
        args.push(&name);
        run_account_tool("deluser", &args, &format!("delete user {name}"))
    } else {
        Err(AgentError::new(
            "not_available",
            "neither userdel nor deluser is installed in this distro",
        ))
    }
}

pub fn user_set_groups(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    ensure_mutable_user(&name)?;
    let groups = param_groups(params)?;
    let joined = groups.join(",");
    run_account_tool(
        "usermod",
        &["-G", &joined, &name],
        &format!("set groups of {name}"),
    )
}

pub fn user_set_sudo(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    ensure_mutable_user(&name)?;
    let enabled = params
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| AgentError::invalid("enabled (bool) is required"))?;
    let group = sudo_group().ok_or_else(|| {
        AgentError::new(
            "not_available",
            "no sudo/wheel/admin group exists in this distro",
        )
    })?;
    if enabled {
        run_account_tool(
            "usermod",
            &["-aG", group, &name],
            &format!("grant sudo to {name}"),
        )
    } else if which("gpasswd").is_some() {
        run_account_tool(
            "gpasswd",
            &["-d", &name, group],
            &format!("revoke sudo from {name}"),
        )
    } else {
        run_account_tool(
            "deluser",
            &[&name, group],
            &format!("revoke sudo from {name}"),
        )
    }
}

pub fn user_set_shell(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    ensure_mutable_user(&name)?;
    let shell = param_shell(params)?;
    run_account_tool(
        "usermod",
        &["-s", &shell, &name],
        &format!("set shell of {name} to {shell}"),
    )
}

pub fn group_create(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    if group_map().contains_key(&name) {
        return Err(AgentError::new(
            "already_exists",
            format!("group {name} already exists"),
        ));
    }
    if which("groupadd").is_some() {
        run_account_tool("groupadd", &[&name], &format!("create group {name}"))
    } else {
        run_account_tool("addgroup", &[&name], &format!("create group {name}"))
    }
}

pub fn group_delete(params: &Value) -> AgentResult<Value> {
    let name = param_name(params)?;
    if PROTECTED_GROUPS.contains(&name.as_str()) {
        return Err(AgentError::refused(format!(
            "refusing to delete the {name} group"
        )));
    }
    if !group_map().contains_key(&name) {
        return Err(AgentError::new(
            "not_found",
            format!("no such group: {name}"),
        ));
    }
    if which("groupdel").is_some() {
        run_account_tool("groupdel", &[&name], &format!("delete group {name}"))
    } else {
        run_account_tool("delgroup", &[&name], &format!("delete group {name}"))
    }
}

// ==================== Monitoring ====================

fn uid_names() -> BTreeMap<u32, String> {
    users_json()
        .into_iter()
        .filter_map(|u| Some((u["uid"].as_u64()? as u32, u["name"].as_str()?.to_string())))
        .collect()
}

fn uptime_secs() -> f64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| {
            t.split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok())
        })
        .unwrap_or(0.0)
}

/// Clock ticks per second for /proc/<pid>/stat CPU times (USER_HZ, 100 on
/// effectively all Linux architectures WSL runs on).
const USER_HZ: f64 = 100.0;

pub fn processes(params: &Value) -> AgentResult<Value> {
    let max = params
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT);
    let names = uid_names();
    let uptime = uptime_secs();
    let mut procs = Vec::new();
    if let Ok(read) = std::fs::read_dir("/proc") {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(pid) = name.parse::<u32>() else {
                continue;
            };
            let base = entry.path();
            let comm = std::fs::read_to_string(base.join("comm"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let cmdline = std::fs::read(base.join("cmdline"))
                .map(|bytes| {
                    let text = String::from_utf8_lossy(&bytes).replace('\0', " ");
                    redact_text(text.trim())
                })
                .unwrap_or_default();
            let status = std::fs::read_to_string(base.join("status")).unwrap_or_default();
            let mut uid = None;
            let mut rss_kb = None;
            let mut state = String::new();
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("Uid:") {
                    uid = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u32>().ok());
                } else if let Some(rest) = line.strip_prefix("VmRSS:") {
                    rss_kb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok());
                } else if let Some(rest) = line.strip_prefix("State:") {
                    state = rest.trim().to_string();
                }
            }
            // Lifetime-average CPU%: (utime+stime) / elapsed wall time.
            let cpu_percent = std::fs::read_to_string(base.join("stat"))
                .ok()
                .and_then(|stat| {
                    let after_comm = stat.rsplit_once(") ")?.1;
                    let fields: Vec<&str> = after_comm.split_whitespace().collect();
                    // fields[0] is state (field 3 overall); utime=14, stime=15,
                    // starttime=22 -> indices 11, 12, 19 here.
                    let utime: f64 = fields.get(11)?.parse().ok()?;
                    let stime: f64 = fields.get(12)?.parse().ok()?;
                    let start: f64 = fields.get(19)?.parse().ok()?;
                    let elapsed = uptime - start / USER_HZ;
                    if elapsed > 0.0 {
                        Some(((utime + stime) / USER_HZ / elapsed * 100.0 * 10.0).round() / 10.0)
                    } else {
                        None
                    }
                });
            procs.push(json!({
                "pid": pid, "name": comm, "command": cmdline,
                "user": uid.and_then(|u| names.get(&u).cloned()),
                "uid": uid, "state": state,
                "cpuPercent": cpu_percent,
                "memoryBytes": rss_kb.map(|kb| kb * KIB),
                "rssKb": rss_kb,
            }));
        }
    }
    procs.sort_by(|a, b| b["memoryBytes"].as_u64().cmp(&a["memoryBytes"].as_u64()));
    let total = procs.len();
    procs.truncate(max);
    Ok(json!({"total": total, "processes": procs}))
}

pub fn services() -> AgentResult<Value> {
    if which("systemctl").is_some() {
        if let Ok(out) = run(
            "systemctl",
            &[
                "list-units",
                "--type=service",
                "--all",
                "--no-pager",
                "--plain",
                "--no-legend",
            ],
            TIMEOUT_QUERY_SECS,
        ) {
            if out.success {
                // Enabled state from unit files (one call, not one per service).
                let mut enabled_map: BTreeMap<String, bool> = BTreeMap::new();
                if let Ok(files) = run(
                    "systemctl",
                    &[
                        "list-unit-files",
                        "--type=service",
                        "--no-pager",
                        "--plain",
                        "--no-legend",
                    ],
                    TIMEOUT_QUERY_SECS,
                ) {
                    for line in files.stdout.lines() {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() >= 2 {
                            enabled_map.insert(
                                parts[0].to_string(),
                                parts[1] == "enabled" || parts[1] == "enabled-runtime",
                            );
                        }
                    }
                }
                let services: Vec<Value> = out
                    .stdout
                    .lines()
                    .filter_map(|line| {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() >= 4 {
                            Some(json!({
                                "name": parts[0], "load": parts[1],
                                "active": parts[2], "sub": parts[3],
                                "state": format!("{} ({})", parts[2], parts[3]),
                                "enabled": enabled_map.get(parts[0]),
                                "description": parts[4..].join(" "),
                            }))
                        } else {
                            None
                        }
                    })
                    .collect();
                return Ok(json!({"init": "systemd", "services": services}));
            }
        }
    }
    if which("rc-service").is_some() {
        if let Ok(out) = run("rc-status", &["--servicelist"], TIMEOUT_QUERY_SECS) {
            let services: Vec<Value> = out
                .stdout
                .lines()
                .map(|l| json!({"name": l.trim(), "state": "unknown", "active": "unknown"}))
                .collect();
            return Ok(json!({"init": "openrc", "services": services}));
        }
    }
    Ok(json!({
        "init": "none",
        "services": [],
        "note": "no systemd/OpenRC service manager answering (common on WSL1 or systemd disabled)",
    }))
}

/// Listening sockets from /proc/net/{tcp,tcp6,udp,udp6}, with the owning
/// process resolved through /proc/<pid>/fd where permissions allow.
pub fn ports() -> AgentResult<Value> {
    // inode -> (pid, comm)
    let mut inode_owners: BTreeMap<String, (u32, String)> = BTreeMap::new();
    if let Ok(read) = std::fs::read_dir("/proc") {
        for entry in read.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let fd_dir = entry.path().join("fd");
            let Ok(fds) = std::fs::read_dir(&fd_dir) else {
                continue;
            };
            let comm = std::fs::read_to_string(entry.path().join("comm"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            for fd in fds.flatten() {
                if let Ok(target) = std::fs::read_link(fd.path()) {
                    let target = target.to_string_lossy();
                    if let Some(inode) = target
                        .strip_prefix("socket:[")
                        .and_then(|t| t.strip_suffix(']'))
                    {
                        inode_owners
                            .entry(inode.to_string())
                            .or_insert((pid, comm.clone()));
                    }
                }
            }
        }
    }
    let mut sockets = Vec::new();
    for (file, protocol) in [
        ("/proc/net/tcp", "tcp"),
        ("/proc/net/tcp6", "tcp6"),
        ("/proc/net/udp", "udp"),
        ("/proc/net/udp6", "udp6"),
    ] {
        for line in read_lines(file).into_iter().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 10 {
                continue;
            }
            let state = tcp_state(f[3]);
            // TCP: listening only. UDP has no listen state; bound sockets
            // with a local port are the interesting ones.
            if protocol.starts_with("tcp") && state != "listen" {
                continue;
            }
            let Some((addr_hex, port_hex)) = f[1].split_once(':') else {
                continue;
            };
            let Ok(port) = u32::from_str_radix(port_hex, 16) else {
                continue;
            };
            if port == 0 {
                continue;
            }
            let owner = inode_owners.get(f[9]);
            sockets.push(json!({
                "protocol": protocol,
                "address": decode_proc_addr(addr_hex),
                "localAddress": decode_proc_addr(addr_hex),
                "port": port,
                "localPort": port,
                "state": state,
                "process": owner.map(|(_, comm)| comm.clone()),
                "pid": owner.map(|(pid, _)| *pid),
            }));
        }
    }
    sockets.sort_by_key(|s| s["port"].as_u64().unwrap_or(0));
    Ok(json!({"sockets": sockets, "ports": sockets}))
}

fn decode_proc_addr(hex: &str) -> String {
    if hex.len() == 8 {
        let bytes: Vec<u8> = (0..4)
            .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
            .collect();
        if bytes.len() == 4 {
            return format!("{}.{}.{}.{}", bytes[3], bytes[2], bytes[1], bytes[0]);
        }
    }
    if hex.len() == 32 {
        // IPv6: four little-endian 32-bit words.
        let mut groups: Vec<String> = Vec::new();
        for word in 0..4 {
            let chunk = &hex[word * 8..word * 8 + 8];
            let bytes: Vec<u8> = (0..4)
                .filter_map(|i| u8::from_str_radix(&chunk[i * 2..i * 2 + 2], 16).ok())
                .collect();
            if bytes.len() == 4 {
                groups.push(format!("{:x}", u16::from_be_bytes([bytes[3], bytes[2]])));
                groups.push(format!("{:x}", u16::from_be_bytes([bytes[1], bytes[0]])));
            }
        }
        if groups.len() == 8 {
            return groups.join(":");
        }
    }
    hex.to_string()
}

fn tcp_state(code: &str) -> &'static str {
    match code {
        "01" => "established",
        "02" => "syn-sent",
        "03" => "syn-recv",
        "06" => "time-wait",
        "08" => "close-wait",
        "0A" => "listen",
        "07" => "close",
        _ => "other",
    }
}

pub fn startup() -> AgentResult<Value> {
    let mut entries = Vec::new();
    let mut dirs: Vec<(std::path::PathBuf, &str)> =
        vec![(std::path::PathBuf::from("/etc/xdg/autostart"), "system")];
    if let Ok(home) = home_dir() {
        dirs.push((home.join(".config/autostart"), "user"));
        dirs.push((home.join(".config/systemd/user"), "systemd-user"));
    }
    dirs.push((
        std::path::PathBuf::from("/etc/systemd/system"),
        "systemd-system",
    ));
    for (dir, scope) in dirs {
        if let Ok(read) = std::fs::read_dir(&dir) {
            for entry in read.flatten() {
                let path = entry.path();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let mut command: Option<String> = None;
                let mut enabled = true;
                for line in text.lines() {
                    let line = line.trim();
                    if let Some(exec) = line
                        .strip_prefix("Exec=")
                        .or_else(|| line.strip_prefix("ExecStart="))
                    {
                        command = Some(redact_text(exec.trim()));
                    } else if line.eq_ignore_ascii_case("Hidden=true")
                        || line.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
                    {
                        enabled = false;
                    }
                }
                entries.push(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "command": command,
                    "source": path.to_string_lossy(),
                    "scope": scope,
                    "enabled": enabled,
                }));
            }
        }
    }
    Ok(json!({"entries": entries, "startup": entries}))
}

/// Parse one crontab line into schedule + command (+ user for system files).
fn parse_cron_line(line: &str, source: &str, with_user: bool) -> Option<Value> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    // Environment assignments (NAME=value) are not jobs.
    if !line.starts_with('@')
        && line
            .split_whitespace()
            .next()
            .is_some_and(|t| t.contains('='))
    {
        return None;
    }
    let (schedule, rest) = if let Some(stripped) = line.strip_prefix('@') {
        let mut parts = stripped.splitn(2, char::is_whitespace);
        (
            format!("@{}", parts.next()?),
            parts.next()?.trim().to_string(),
        )
    } else {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 {
            return None;
        }
        (
            fields[..5].join(" "),
            line.split_whitespace()
                .skip(5)
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let (user, command) = if with_user {
        let mut parts = rest.splitn(2, char::is_whitespace);
        (
            parts.next().map(str::to_string),
            parts.next().unwrap_or("").trim().to_string(),
        )
    } else {
        (None, rest.clone())
    };
    if command.is_empty() {
        return None;
    }
    Some(json!({
        "schedule": schedule,
        "command": redact_text(&command),
        "user": user,
        "source": source,
        "line": redact_text(line),
    }))
}

pub fn cron() -> AgentResult<Value> {
    let mut entries = Vec::new();
    if which("crontab").is_some() {
        if let Ok(out) = run("crontab", &["-l"], TIMEOUT_QUERY_SECS) {
            if out.success {
                for line in out.stdout.lines() {
                    if let Some(entry) = parse_cron_line(line, "user crontab", false) {
                        entries.push(entry);
                    }
                }
            }
        }
    }
    for line in read_lines("/etc/crontab") {
        if let Some(entry) = parse_cron_line(&line, "/etc/crontab", true) {
            entries.push(entry);
        }
    }
    if let Ok(read) = std::fs::read_dir("/etc/cron.d") {
        for entry in read.flatten() {
            let path = entry.path();
            for line in read_lines(&path.to_string_lossy()) {
                if let Some(parsed) = parse_cron_line(&line, &path.to_string_lossy(), true) {
                    entries.push(parsed);
                }
            }
        }
    }
    Ok(json!({"entries": entries, "cron": entries}))
}

pub fn env() -> AgentResult<Value> {
    let mut vars: Vec<Value> = std::env::vars()
        .map(|(name, value)| {
            json!({
                "name": name,
                "value": redact_env_value(&name, &value),
                "source": "agent environment",
            })
        })
        .collect();
    vars.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"variables": vars, "env": vars}))
}

/// monitor.snapshot: every monitoring section in one answer. A section that
/// cannot be read comes back empty rather than failing the whole snapshot.
pub fn monitor_snapshot() -> AgentResult<Value> {
    let processes = processes(&json!({}))
        .map(|r| r["processes"].clone())
        .unwrap_or(json!([]));
    let services_result = services().unwrap_or(json!({"init": "none", "services": []}));
    let ports = ports().map(|r| r["ports"].clone()).unwrap_or(json!([]));
    let startup = startup().map(|r| r["startup"].clone()).unwrap_or(json!([]));
    let cron = cron().map(|r| r["cron"].clone()).unwrap_or(json!([]));
    let env = env().map(|r| r["env"].clone()).unwrap_or(json!([]));
    Ok(json!({
        "processes": processes,
        "services": services_result["services"],
        "init": services_result["init"],
        "ports": ports,
        "startup": startup,
        "cron": cron,
        "env": env,
    }))
}

/// monitor.processKill. Caller enforces confirm. Refuses pid 0/1 and the
/// agent itself; other users' processes fail with the OS permission error.
pub fn process_kill(params: &Value) -> AgentResult<Value> {
    let pid = params
        .get("pid")
        .and_then(Value::as_u64)
        .ok_or_else(|| AgentError::invalid("pid is required"))?;
    let signal = params
        .get("signal")
        .and_then(Value::as_str)
        .unwrap_or("TERM");
    let signal = signal.trim_start_matches("SIG");
    if !KILL_SIGNALS.contains(&signal) {
        return Err(AgentError::invalid(format!(
            "signal must be one of {}",
            KILL_SIGNALS.join(", ")
        )));
    }
    if pid <= 1 || pid == u64::from(std::process::id()) {
        return Err(AgentError::refused(format!("refusing to signal pid {pid}")));
    }
    let pid_text = pid.to_string();
    let flag = format!("-{signal}");
    let out = run("kill", &[&flag, &pid_text], TIMEOUT_QUERY_SECS)?;
    ensure_success(&out, &format!("send SIG{signal} to pid {pid}"))?;
    Ok(json!({
        "ok": true,
        "message": format!("sent SIG{signal} to pid {pid}"),
        "command": format!("kill -{signal} {pid}"),
    }))
}

/// monitor.serviceAction. Caller enforces confirm + root.
pub fn service_action(params: &Value) -> AgentResult<Value> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("name is required"))?;
    let action = params
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("action is required"))?;
    if !SERVICE_ACTIONS.contains(&action) {
        return Err(AgentError::invalid(format!(
            "action must be one of {}",
            SERVICE_ACTIONS.join(", ")
        )));
    }
    let valid_name = !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._@:-".contains(c));
    if !valid_name {
        return Err(AgentError::invalid(format!(
            "invalid service name {name:?}"
        )));
    }
    if which("systemctl").is_some() {
        let out = run("systemctl", &[action, "--", name], TIMEOUT_QUERY_SECS)?;
        ensure_success(&out, &format!("systemctl {action} {name}"))?;
        return Ok(json!({
            "ok": true,
            "message": format!("service {name}: {action} done"),
            "output": tail(out.stdout.trim(), OUTPUT_TAIL_CHARS),
            "command": format!("sudo systemctl {action} {name}"),
        }));
    }
    if which("rc-service").is_some() {
        let out = match action {
            "enable" => run("rc-update", &["add", name, "default"], TIMEOUT_QUERY_SECS)?,
            "disable" => run("rc-update", &["del", name, "default"], TIMEOUT_QUERY_SECS)?,
            _ => run("rc-service", &[name, action], TIMEOUT_QUERY_SECS)?,
        };
        ensure_success(&out, &format!("service {name} {action}"))?;
        return Ok(json!({
            "ok": true,
            "message": format!("service {name}: {action} done"),
            "command": format!("sudo rc-service {name} {action}"),
        }));
    }
    Err(AgentError::new(
        "not_available",
        "no systemd/OpenRC service manager in this distro (common on WSL1 or systemd disabled)",
    ))
}
/// Diagnostics with no sensitive data: no hostname, username, IPs, or env.
pub fn diagnostics() -> AgentResult<Value> {
    let release = os_release();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let is_wsl = kernel.to_ascii_lowercase().contains("microsoft")
        || std::path::Path::new("/etc/wsl.conf").exists();
    let uptime_secs = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| {
            t.split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok())
        })
        .map(|s| s as u64);
    let mut mem = BTreeMap::new();
    for line in read_lines("/proc/meminfo") {
        if let Some((key, rest)) = line.split_once(':') {
            if ["MemTotal", "MemAvailable", "SwapTotal", "SwapFree"].contains(&key) {
                if let Some(kb) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    mem.insert(key.to_string(), kb);
                }
            }
        }
    }
    let disk = run("df", &["-P", "-k", "/"], TIMEOUT_QUERY_SECS)
        .ok()
        .and_then(|out| {
            let line = out.stdout.lines().nth(1)?.to_string();
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() >= 6 {
                Some(json!({
                    "filesystem": f[0],
                    "totalKb": f[1].parse::<u64>().unwrap_or(0),
                    "usedKb": f[2].parse::<u64>().unwrap_or(0),
                    "availableKb": f[3].parse::<u64>().unwrap_or(0),
                    "mount": f[5],
                }))
            } else {
                None
            }
        });
    Ok(json!({
        "agent": {"name": AGENT_NAME, "version": AGENT_VERSION, "protocol": PROTOCOL_VERSION},
        "os": {
            "id": release.get("ID"), "name": release.get("NAME"),
            "versionId": release.get("VERSION_ID"), "prettyName": release.get("PRETTY_NAME"),
        },
        "kernel": kernel,
        "isWsl": is_wsl,
        "arch": std::env::consts::ARCH,
        "uptimeSecs": uptime_secs,
        "memoryKb": mem,
        "rootDisk": disk,
        "packageManagers": detect_managers().iter().map(|m| m.id()).collect::<Vec<_>>(),
        "runningAsRoot": crate::safety::is_root(),
    }))
}

/// diagnostics.export: only the categories the user ticked, counts instead
/// of names where a name could identify the person, no env values ever.
pub fn diagnostics_export(params: &Value) -> AgentResult<Value> {
    let include: Vec<String> = match params.get("include").and_then(Value::as_array) {
        Some(array) => array
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .filter(|c| DIAGNOSTICS_CATEGORIES.contains(&c.as_str()))
            .collect(),
        None => DIAGNOSTICS_CATEGORIES
            .iter()
            .map(|c| c.to_string())
            .collect(),
    };
    let mut report = serde_json::Map::new();
    for category in &include {
        let value = match category.as_str() {
            "system" => diagnostics()?,
            "packages" => {
                let managers: Vec<Value> = detect_managers()
                    .iter()
                    .map(|m| json!({"id": m.id()}))
                    .collect();
                json!({"managers": managers})
            }
            "services" => {
                let result = services().unwrap_or(json!({"init": "none", "services": []}));
                let list = result["services"].as_array().cloned().unwrap_or_default();
                let running = list
                    .iter()
                    .filter(|s| s["state"].as_str().is_some_and(|t| t.starts_with("active")))
                    .count();
                json!({"init": result["init"], "total": list.len(), "running": running})
            }
            "ports" => {
                let result = ports().unwrap_or(json!({"ports": []}));
                let numbers: Vec<Value> = result["ports"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|p| {
                                json!({
                                    "protocol": p["protocol"], "port": p["port"],
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({"listening": numbers})
            }
            "disk" => {
                let diag = diagnostics()?;
                json!({"rootDisk": diag["rootDisk"], "memoryKb": diag["memoryKb"]})
            }
            "users" => {
                let users = users_json();
                let human = users
                    .iter()
                    .filter(|u| u["isHuman"].as_bool() == Some(true))
                    .count();
                let sudo = users
                    .iter()
                    .filter(|u| u["isSudo"].as_bool() == Some(true))
                    .count();
                json!({
                    "totalUsers": users.len(),
                    "humanUsers": human,
                    "sudoUsers": sudo,
                    "totalGroups": groups_json().len(),
                })
            }
            _ => json!(null),
        };
        report.insert(category.clone(), value);
    }
    Ok(json!({
        "report": Value::Object(report),
        "generatedAt": iso8601_utc(crate::files::now_unix()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_addr_decode() {
        assert_eq!(decode_proc_addr("0100007F"), "127.0.0.1");
        assert_eq!(decode_proc_addr("00000000"), "0.0.0.0");
        // ::1 in /proc/net/tcp6 form
        assert_eq!(
            decode_proc_addr("00000000000000000000000001000000"),
            "0:0:0:0:0:0:0:1"
        );
    }

    #[test]
    fn env_redacts_secrets() {
        std::env::set_var("HARBOR_TEST_API_TOKEN", "should-not-leak");
        let result = env().unwrap();
        let text = result.to_string();
        assert!(!text.contains("should-not-leak"));
        std::env::remove_var("HARBOR_TEST_API_TOKEN");
    }

    #[test]
    fn diagnostics_has_no_hostname_or_env() {
        let result = diagnostics().unwrap();
        assert!(result.get("hostname").is_none());
        assert!(result.get("variables").is_none());
        assert_eq!(result["agent"]["protocol"], PROTOCOL_VERSION);
        let exported = diagnostics_export(&json!({"include": ["users", "bogus"]})).unwrap();
        assert!(exported["report"]["users"]["totalUsers"].as_u64().is_some());
        assert!(exported["report"].get("bogus").is_none());
        assert!(exported["generatedAt"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn cron_line_parsing() {
        let user =
            parse_cron_line("30 2 * * * /usr/bin/backup --full", "user crontab", false).unwrap();
        assert_eq!(user["schedule"], "30 2 * * *");
        assert_eq!(user["command"], "/usr/bin/backup --full");
        let system = parse_cron_line(
            "17 * * * * root cd / && run-parts /etc/cron.hourly",
            "/etc/crontab",
            true,
        )
        .unwrap();
        assert_eq!(system["user"], "root");
        assert!(system["command"].as_str().unwrap().starts_with("cd /"));
        let reboot = parse_cron_line("@reboot /usr/bin/start", "user crontab", false).unwrap();
        assert_eq!(reboot["schedule"], "@reboot");
        assert!(parse_cron_line("# comment", "x", false).is_none());
        assert!(parse_cron_line("PATH=/usr/bin", "x", false).is_none());
        assert!(parse_cron_line("", "x", false).is_none());
    }

    #[test]
    fn account_mutation_guards() {
        // Root and system accounts are refused before any tool runs.
        assert!(ensure_mutable_user("root").is_err());
        assert!(user_delete(&json!({"name": "root"})).is_err());
        assert!(group_delete(&json!({"name": "sudo"})).is_err());
        assert!(user_create(&json!({"name": "Bad Name", "shell": "/bin/bash"})).is_err());
        assert!(user_create(&json!({"name": "newuser", "shell": "relative"})).is_err());
        assert!(user_set_groups(&json!({"name": "root", "groups": []})).is_err());
    }

    #[test]
    fn kill_and_service_validation() {
        assert!(process_kill(&json!({"pid": 1, "signal": "TERM"})).is_err());
        assert!(process_kill(&json!({"pid": 999999, "signal": "BOGUS"})).is_err());
        assert!(service_action(&json!({"name": "ssh", "action": "explode"})).is_err());
        assert!(service_action(&json!({"name": "-rf", "action": "start"})).is_err());
    }

    #[test]
    fn users_list_shape() {
        let result = users_list().unwrap();
        let users = result["users"].as_array().unwrap();
        assert!(users
            .iter()
            .any(|u| u["name"] == "root" && u["system"] == true));
        assert!(result["groups"].as_array().is_some());
        let info = system_info().unwrap();
        assert!(info["managers"].as_array().unwrap().len() >= 7);
        assert_eq!(info["features"]["trash"], true);
    }
}
