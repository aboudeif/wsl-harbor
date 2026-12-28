//! Package management across apt / dnf / pacman / zypper / apk (+ snap/flatpak).
//! Every command is an argv array; package names are validated before use.

use crate::constants::*;
use crate::exec::{ensure_success, run, tail, which, Output};
use crate::safety::{validate_package_name, validate_query, AgentError, AgentResult};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Apt,
    Dnf,
    Pacman,
    Zypper,
    Apk,
    Snap,
    Flatpak,
}

impl Manager {
    pub fn id(self) -> &'static str {
        match self {
            Manager::Apt => "apt",
            Manager::Dnf => "dnf",
            Manager::Pacman => "pacman",
            Manager::Zypper => "zypper",
            Manager::Apk => "apk",
            Manager::Snap => "snap",
            Manager::Flatpak => "flatpak",
        }
    }
    pub fn binary(self) -> &'static str {
        match self {
            Manager::Apt => "apt-get",
            Manager::Dnf => "dnf",
            Manager::Pacman => "pacman",
            Manager::Zypper => "zypper",
            Manager::Apk => "apk",
            Manager::Snap => "snap",
            Manager::Flatpak => "flatpak",
        }
    }
    pub fn from_id(id: &str) -> Option<Manager> {
        [
            Manager::Apt,
            Manager::Dnf,
            Manager::Pacman,
            Manager::Zypper,
            Manager::Apk,
            Manager::Snap,
            Manager::Flatpak,
        ]
        .into_iter()
        .find(|m| m.id() == id)
    }
    pub fn is_system(self) -> bool {
        !matches!(self, Manager::Snap | Manager::Flatpak)
    }
}

/// Map an os-release ID / ID_LIKE token to its system manager.
pub fn manager_for_distro_id(id: &str) -> Option<Manager> {
    match id {
        "debian" | "ubuntu" | "linuxmint" | "pop" | "kali" | "raspbian" | "devuan" => {
            Some(Manager::Apt)
        }
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "ol" | "amzn" => Some(Manager::Dnf),
        "arch" | "manjaro" | "endeavouros" | "cachyos" => Some(Manager::Pacman),
        "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "sles" | "sled" | "suse" => {
            Some(Manager::Zypper)
        }
        "alpine" => Some(Manager::Apk),
        _ => None,
    }
}

pub fn os_release() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().trim_matches('"').to_string());
            }
        }
    }
    map
}

/// Detected managers: os-release family first (when its binary exists),
/// then any other system manager found, then snap/flatpak.
pub fn detect_managers() -> Vec<Manager> {
    detect_managers_with(|bin| which(bin).is_some(), &os_release())
}

pub fn detect_managers_with(
    present: impl Fn(&str) -> bool,
    release: &BTreeMap<String, String>,
) -> Vec<Manager> {
    let mut ordered: Vec<Manager> = Vec::new();
    let push = |m: Manager, ordered: &mut Vec<Manager>| {
        if present(m.binary()) && !ordered.contains(&m) {
            ordered.push(m);
        }
    };
    if let Some(id) = release.get("ID") {
        if let Some(m) = manager_for_distro_id(&id.to_ascii_lowercase()) {
            push(m, &mut ordered);
        }
    }
    if ordered.is_empty() {
        if let Some(like) = release.get("ID_LIKE") {
            for token in like.split_whitespace() {
                if let Some(m) = manager_for_distro_id(&token.to_ascii_lowercase()) {
                    push(m, &mut ordered);
                    break;
                }
            }
        }
    }
    for bin in SYSTEM_MANAGERS {
        let m = match *bin {
            "apt-get" => Manager::Apt,
            "dnf" => Manager::Dnf,
            "pacman" => Manager::Pacman,
            "zypper" => Manager::Zypper,
            _ => Manager::Apk,
        };
        push(m, &mut ordered);
    }
    for bin in SECONDARY_MANAGERS {
        push(
            if *bin == "snap" {
                Manager::Snap
            } else {
                Manager::Flatpak
            },
            &mut ordered,
        );
    }
    ordered
}

fn pick_manager(params: &Value) -> AgentResult<Manager> {
    let detected = detect_managers();
    if let Some(id) = params.get("manager").and_then(Value::as_str) {
        let m = Manager::from_id(id)
            .ok_or_else(|| AgentError::invalid(format!("unknown manager: {id}")))?;
        if !detected.contains(&m) {
            return Err(AgentError::new(
                "not_available",
                format!("package manager {id} is not installed in this distro"),
            ));
        }
        return Ok(m);
    }
    detected
        .iter()
        .copied()
        .find(|m| m.is_system())
        .or_else(|| detected.first().copied())
        .ok_or_else(|| AgentError::new("not_available", "no supported package manager found"))
}

pub fn is_essential(name: &str) -> bool {
    let base = name.split(':').next().unwrap_or(name);
    ESSENTIAL_PACKAGES
        .iter()
        .any(|pattern| match pattern.strip_suffix('*') {
            Some(prefix) => base.starts_with(prefix),
            None => base == *pattern,
        })
}

fn limit(params: &Value) -> usize {
    params
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT)
}

/// One package in the frontend contract shape.
fn pkg_json(
    manager: Manager,
    name: &str,
    installed: bool,
    installed_version: Option<&str>,
    available_version: Option<&str>,
    description: Option<&str>,
    size_bytes: Option<u64>,
) -> Value {
    json!({
        "name": name,
        "manager": manager.id(),
        "description": description,
        "installed": installed,
        "installedVersion": installed_version,
        "availableVersion": available_version,
        "updateAvailable": available_version.is_some()
            && installed_version.is_some()
            && available_version != installed_version,
        "sizeBytes": size_bytes,
        "essential": is_essential(name),
    })
}

/// Installed packages for a manager, frontend shape.
fn installed_packages(manager: Manager) -> AgentResult<Vec<Value>> {
    let out = match manager {
        Manager::Apt => run(
            "dpkg-query",
            &["-W", "-f=${Package}\t${Version}\t${Installed-Size}\n"],
            TIMEOUT_QUERY_SECS,
        )?,
        Manager::Dnf | Manager::Zypper => run(
            "rpm",
            &["-qa", "--qf", "%{NAME}\t%{VERSION}-%{RELEASE}\t%{SIZE}\n"],
            TIMEOUT_QUERY_SECS,
        )?,
        Manager::Pacman => run("pacman", &["-Q"], TIMEOUT_QUERY_SECS)?,
        Manager::Apk => run("apk", &["info", "-v"], TIMEOUT_QUERY_SECS)?,
        Manager::Snap => run("snap", &["list"], TIMEOUT_QUERY_SECS)?,
        Manager::Flatpak => run(
            "flatpak",
            &["list", "--app", "--columns=application,version"],
            TIMEOUT_QUERY_SECS,
        )?,
    };
    ensure_success(&out, "list packages")?;
    let mut packages = Vec::new();
    for line in out.stdout.lines() {
        let parsed = match manager {
            Manager::Apt | Manager::Dnf | Manager::Zypper => {
                let mut parts = line.split('\t');
                match (parts.next(), parts.next()) {
                    (Some(name), Some(version)) if !name.is_empty() => {
                        let raw: Option<u64> = parts.next().and_then(|s| s.trim().parse().ok());
                        // apt reports KiB; rpm reports bytes.
                        let size = raw.map(|s| if manager == Manager::Apt { s * KIB } else { s });
                        Some(pkg_json(
                            manager,
                            name,
                            true,
                            Some(version),
                            None,
                            None,
                            size,
                        ))
                    }
                    _ => None,
                }
            }
            Manager::Pacman => {
                let mut parts = line.split_whitespace();
                match (parts.next(), parts.next()) {
                    (Some(name), Some(version)) => Some(pkg_json(
                        manager,
                        name,
                        true,
                        Some(version),
                        None,
                        None,
                        None,
                    )),
                    _ => None,
                }
            }
            Manager::Apk => split_apk_version(line)
                .map(|(n, v)| pkg_json(manager, &n, true, Some(&v), None, None, None)),
            Manager::Snap => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 && parts[0] != "Name" {
                    Some(pkg_json(
                        manager,
                        parts[0],
                        true,
                        Some(parts[1]),
                        None,
                        None,
                        None,
                    ))
                } else {
                    None
                }
            }
            Manager::Flatpak => {
                let parts: Vec<&str> = line.split('\t').collect();
                if !parts.is_empty() && !parts[0].is_empty() {
                    Some(pkg_json(
                        manager,
                        parts[0],
                        true,
                        parts.get(1).copied(),
                        None,
                        None,
                        None,
                    ))
                } else {
                    None
                }
            }
        };
        if let Some(p) = parsed {
            packages.push(p);
        }
    }
    Ok(packages)
}

/// Packages with an update waiting: (name, available version).
/// Best-effort: a manager that cannot answer yields an empty list, never a
/// fabricated "everything is up to date" claim in list results (the caller
/// only *adds* update flags from this).
fn upgradable(manager: Manager) -> Vec<(String, String)> {
    let out = match manager {
        Manager::Apt => run("apt", &["list", "--upgradable"], TIMEOUT_QUERY_SECS),
        Manager::Dnf => run("dnf", &["check-update", "--quiet"], TIMEOUT_QUERY_SECS),
        Manager::Pacman => run("pacman", &["-Qu"], TIMEOUT_QUERY_SECS),
        Manager::Zypper => run(
            "zypper",
            &["--non-interactive", "list-updates"],
            TIMEOUT_QUERY_SECS,
        ),
        Manager::Apk => run("apk", &["version", "-l", "<"], TIMEOUT_QUERY_SECS),
        Manager::Snap => run("snap", &["refresh", "--list"], TIMEOUT_QUERY_SECS),
        Manager::Flatpak => run(
            "flatpak",
            &["remote-ls", "--updates", "--columns=application,version"],
            TIMEOUT_QUERY_SECS,
        ),
    };
    let Ok(out) = out else { return Vec::new() };
    // dnf check-update exits 100 when updates exist; others exit 0/1.
    let mut result = Vec::new();
    for line in out.stdout.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("Listing") || line.starts_with("Name") {
            continue;
        }
        let parsed: Option<(String, String)> = match manager {
            // vim/noble-updates 2:9.1.0 amd64 [upgradable from: 2:9.0.0]
            Manager::Apt => {
                let mut parts = line.split_whitespace();
                match (parts.next(), parts.next()) {
                    (Some(name_suite), Some(version)) => Some((
                        name_suite
                            .split('/')
                            .next()
                            .unwrap_or(name_suite)
                            .to_string(),
                        version.to_string(),
                    )),
                    _ => None,
                }
            }
            // name.arch  version  repo
            Manager::Dnf => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 {
                    let name = parts[0]
                        .rsplit_once('.')
                        .map(|(n, _)| n)
                        .unwrap_or(parts[0]);
                    Some((name.to_string(), parts[1].to_string()))
                } else {
                    None
                }
            }
            // name old-version -> new-version
            Manager::Pacman => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 4 && parts[2] == "->" {
                    Some((parts[0].to_string(), parts[3].to_string()))
                } else {
                    None
                }
            }
            // S | Repository | Name | Current Version | Available Version | Arch
            Manager::Zypper => {
                let cols: Vec<&str> = line.split('|').map(str::trim).collect();
                if cols.len() >= 5 && cols[2] != "Name" && !cols[2].is_empty() {
                    Some((cols[2].to_string(), cols[4].to_string()))
                } else {
                    None
                }
            }
            // name-1.0-r0 < 1.1-r0
            Manager::Apk => match line.split_once(" < ") {
                Some((left, right)) => {
                    split_apk_version(left.trim()).map(|(name, _)| (name, right.trim().to_string()))
                }
                None => None,
            },
            Manager::Snap => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 {
                    Some((parts[0].to_string(), parts[1].to_string()))
                } else {
                    None
                }
            }
            Manager::Flatpak => {
                let parts: Vec<&str> = line.split('\t').collect();
                if parts.len() >= 2 {
                    Some((parts[0].to_string(), parts[1].to_string()))
                } else {
                    None
                }
            }
        };
        if let Some(pair) = parsed {
            result.push(pair);
        }
    }
    result
}

pub fn list(params: &Value) -> AgentResult<Value> {
    let manager = pick_manager(params)?;
    let max = limit(params);
    let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let updates_only = params
        .get("updatesOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut packages = installed_packages(manager)?;
    let updates: BTreeMap<String, String> = upgradable(manager).into_iter().collect();
    for pkg in &mut packages {
        if let Some(available) = pkg["name"].as_str().and_then(|n| updates.get(n)) {
            pkg["availableVersion"] = json!(available);
            pkg["updateAvailable"] = json!(true);
        }
    }
    if updates_only {
        packages.retain(|p| p["updateAvailable"].as_bool() == Some(true));
    }
    // Note: installedOnly=false ("all") still lists the installed set with
    // update flags; not-installed packages are discovered via search, which
    // is the honest equivalent of a full repository listing (tens of
    // thousands of rows) in a desktop UI.
    let total = packages.len();
    let page: Vec<Value> = packages.into_iter().skip(offset).take(max).collect();
    Ok(json!({
        "manager": manager.id(),
        "detectedManagers": detect_managers().iter().map(|m| m.id()).collect::<Vec<_>>(),
        "total": total,
        "packages": page,
    }))
}

/// apk prints `name-version-rN`; version starts at the first `-<digit>`.
fn split_apk_version(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let bytes = line.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i - 1] == b'-' && bytes[i].is_ascii_digit() {
            return Some((line[..i - 1].to_string(), line[i..].to_string()));
        }
    }
    Some((line.to_string(), String::new()))
}

pub fn search(params: &Value) -> AgentResult<Value> {
    let query = params
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("query is required"))?;
    validate_query(query)?;
    let manager = pick_manager(params)?;
    let max = limit(params);
    let out = match manager {
        Manager::Apt => run("apt-cache", &["search", "--", query], TIMEOUT_QUERY_SECS)?,
        Manager::Dnf => run("dnf", &["search", "--", query], TIMEOUT_QUERY_SECS)?,
        Manager::Pacman => run("pacman", &["-Ss", "--", query], TIMEOUT_QUERY_SECS)?,
        Manager::Zypper => run(
            "zypper",
            &["--non-interactive", "search", "--", query],
            TIMEOUT_QUERY_SECS,
        )?,
        Manager::Apk => run("apk", &["search", "-v", "--", query], TIMEOUT_QUERY_SECS)?,
        Manager::Snap => run("snap", &["find", "--", query], TIMEOUT_QUERY_SECS)?,
        Manager::Flatpak => run(
            "flatpak",
            &[
                "search",
                "--columns=application,name,version,description",
                "--",
                query,
            ],
            TIMEOUT_QUERY_SECS,
        )?,
    };
    // Installed cross-check so the UI can offer Remove vs Install honestly.
    let installed: BTreeMap<String, String> = installed_packages(manager)
        .map(|pkgs| {
            pkgs.iter()
                .filter_map(|p| {
                    Some((
                        p["name"].as_str()?.to_string(),
                        p["installedVersion"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut results: Vec<Value> = Vec::new();
    let push =
        |name: &str, description: &str, available: Option<&str>, results: &mut Vec<Value>| {
            if name.is_empty() || results.len() >= max {
                return;
            }
            if results.iter().any(|r: &Value| r["name"] == name) {
                return;
            }
            let installed_version = installed.get(name);
            results.push(pkg_json(
                manager,
                name,
                installed_version.is_some(),
                installed_version.map(String::as_str),
                available,
                Some(description),
                None,
            ));
        };
    let lines: Vec<&str> = out.stdout.lines().collect();
    let mut i = 0;
    while i < lines.len() && results.len() < max {
        let line = lines[i].trim();
        i += 1;
        if line.is_empty() || line.starts_with("===") || line.starts_with("Last metadata") {
            continue;
        }
        match manager {
            Manager::Apt => {
                if let Some((name, desc)) = line.split_once(" - ") {
                    push(name.trim(), desc.trim(), None, &mut results);
                }
            }
            Manager::Dnf => {
                // name.arch : summary
                if let Some((name_arch, desc)) = line.split_once(" : ") {
                    let name = name_arch
                        .trim()
                        .rsplit_once('.')
                        .map(|(n, _)| n)
                        .unwrap_or(name_arch.trim());
                    push(name, desc.trim(), None, &mut results);
                }
            }
            Manager::Pacman => {
                // repo/name version [installed]
                //     description
                if !line.starts_with(char::is_whitespace) && line.contains('/') {
                    let mut parts = line.split_whitespace();
                    if let (Some(repo_name), Some(version)) = (parts.next(), parts.next()) {
                        let name = repo_name.split('/').nth(1).unwrap_or(repo_name);
                        let desc = lines.get(i).map(|l| l.trim()).unwrap_or("");
                        push(name, desc, Some(version), &mut results);
                    }
                }
            }
            Manager::Zypper => {
                // S | Name | Summary | Type
                let cols: Vec<&str> = line.split('|').map(str::trim).collect();
                if cols.len() >= 3 && cols[1] != "Name" && !cols[1].is_empty() {
                    push(cols[1], cols[2], None, &mut results);
                }
            }
            Manager::Apk => {
                // name-version-r0 - description  (or just name-version)
                let (head, desc) = match line.split_once(" - ") {
                    Some((h, d)) => (h.trim(), d.trim()),
                    None => (line, ""),
                };
                if let Some((name, version)) = split_apk_version(head) {
                    push(&name, desc, Some(&version), &mut results);
                }
            }
            Manager::Snap => {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 && parts[0] != "Name" {
                    push(parts[0], line, Some(parts[1]), &mut results);
                }
            }
            Manager::Flatpak => {
                let parts: Vec<&str> = line.split('\t').collect();
                if !parts.is_empty() && !parts[0].is_empty() {
                    let desc = match (parts.get(1), parts.get(3)) {
                        (Some(name), Some(d)) if !d.is_empty() => format!("{name} — {d}"),
                        (Some(name), _) => name.to_string(),
                        _ => String::new(),
                    };
                    push(parts[0], &desc, parts.get(2).copied(), &mut results);
                }
            }
        }
    }
    Ok(
        json!({"manager": manager.id(), "query": query, "total": results.len(), "packages": results}),
    )
}

/// Package names from `names: [...]` (frontend) or legacy `package: "..."`.
fn package_names(params: &Value) -> AgentResult<Vec<String>> {
    let mut names = Vec::new();
    if let Some(array) = params.get("names").and_then(Value::as_array) {
        for item in array {
            let name = item
                .as_str()
                .ok_or_else(|| AgentError::invalid("names must be strings"))?;
            validate_package_name(name)?;
            names.push(name.to_string());
        }
    } else if let Some(name) = params.get("package").and_then(Value::as_str) {
        validate_package_name(name)?;
        names.push(name.to_string());
    }
    Ok(names)
}

/// Equivalent shell command shown to the user before they confirm.
pub fn equivalent_command(manager: Manager, action: &str, names: &[String]) -> String {
    let joined = names.join(" ");
    let sudo = if manager.is_system() { "sudo " } else { "" };
    match (manager, action) {
        (Manager::Apt, "install") => format!("{sudo}apt-get install -y {joined}"),
        (Manager::Apt, "remove") => format!("{sudo}apt-get remove -y {joined}"),
        (Manager::Apt, "update") if names.is_empty() => {
            format!("{sudo}apt-get update && {sudo}apt-get upgrade -y")
        }
        (Manager::Apt, "update") => format!("{sudo}apt-get install --only-upgrade -y {joined}"),
        (Manager::Dnf, "install") => format!("{sudo}dnf install -y {joined}"),
        (Manager::Dnf, "remove") => format!("{sudo}dnf remove -y {joined}"),
        (Manager::Dnf, "update") => format!("{sudo}dnf upgrade -y {joined}")
            .trim_end()
            .to_string(),
        (Manager::Pacman, "install") => format!("{sudo}pacman -S --noconfirm {joined}"),
        (Manager::Pacman, "remove") => format!("{sudo}pacman -Rns --noconfirm {joined}"),
        (Manager::Pacman, "update") => format!("{sudo}pacman -Syu --noconfirm"),
        (Manager::Zypper, "install") => format!("{sudo}zypper --non-interactive install {joined}"),
        (Manager::Zypper, "remove") => format!("{sudo}zypper --non-interactive remove {joined}"),
        (Manager::Zypper, "update") => format!("{sudo}zypper --non-interactive update"),
        (Manager::Apk, "install") => format!("{sudo}apk add {joined}"),
        (Manager::Apk, "remove") => format!("{sudo}apk del {joined}"),
        (Manager::Apk, "update") => format!("{sudo}apk update && {sudo}apk upgrade"),
        (Manager::Snap, "install") => format!("snap install {joined}"),
        (Manager::Snap, "remove") => format!("snap remove {joined}"),
        (Manager::Snap, "update") => format!("snap refresh {joined}").trim_end().to_string(),
        (Manager::Flatpak, "install") => format!("flatpak install -y flathub {joined}"),
        (Manager::Flatpak, "remove") => format!("flatpak uninstall -y {joined}"),
        (Manager::Flatpak, "update") => {
            format!("flatpak update -y {joined}").trim_end().to_string()
        }
        _ => format!("{} {action} {joined}", manager.binary()),
    }
}

fn parse_size_with_unit(text: &str) -> Option<u64> {
    // "12.3 MB", "456 kB", "789 B"
    let mut parts = text.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next().unwrap_or("B");
    let factor = match unit {
        "B" => 1.0,
        "kB" | "KB" => 1_000.0,
        "MB" => 1_000_000.0,
        "GB" => 1_000_000_000.0,
        "KiB" => 1_024.0,
        "MiB" => 1_048_576.0,
        "GiB" => 1_073_741_824.0,
        _ => return None,
    };
    Some((value * factor) as u64)
}

/// Dry-run preview: what would change, without changing it.
pub fn preview(params: &Value, action: &str) -> AgentResult<Value> {
    let manager = pick_manager(params)?;
    let names = package_names(params)?;
    if names.is_empty() && action != "update" {
        return Err(AgentError::invalid(
            "names must not be empty (except update-all)",
        ));
    }
    let command = equivalent_command(manager, action, &names);
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut args: Vec<&str>;
    let program: &str = match (manager, action) {
        (Manager::Apt, "install") => {
            args = vec!["install", "--dry-run", "-y", "--"];
            args.extend(&name_refs);
            "apt-get"
        }
        (Manager::Apt, "remove") => {
            args = vec!["remove", "--dry-run", "-y", "--"];
            args.extend(&name_refs);
            "apt-get"
        }
        (Manager::Apt, "update") if names.is_empty() => {
            args = vec!["upgrade", "--dry-run", "-y"];
            "apt-get"
        }
        (Manager::Apt, "update") => {
            args = vec!["install", "--only-upgrade", "--dry-run", "-y", "--"];
            args.extend(&name_refs);
            "apt-get"
        }
        (Manager::Dnf, "install") => {
            args = vec!["install", "--assumeno", "--"];
            args.extend(&name_refs);
            "dnf"
        }
        (Manager::Dnf, "remove") => {
            args = vec!["remove", "--assumeno", "--"];
            args.extend(&name_refs);
            "dnf"
        }
        (Manager::Dnf, "update") => {
            args = vec!["upgrade", "--assumeno"];
            if !names.is_empty() {
                args.push("--");
                args.extend(&name_refs);
            }
            "dnf"
        }
        (Manager::Pacman, "install") => {
            args = vec!["-Sp", "--print-format", "%n %v", "--"];
            args.extend(&name_refs);
            "pacman"
        }
        (Manager::Pacman, "remove") => {
            args = vec!["-Rp", "--print-format", "%n %v", "--"];
            args.extend(&name_refs);
            "pacman"
        }
        (Manager::Pacman, "update") => {
            args = vec!["-Sup", "--print-format", "%n %v"];
            "pacman"
        }
        (Manager::Zypper, "install") => {
            args = vec!["--non-interactive", "install", "--dry-run", "--"];
            args.extend(&name_refs);
            "zypper"
        }
        (Manager::Zypper, "remove") => {
            args = vec!["--non-interactive", "remove", "--dry-run", "--"];
            args.extend(&name_refs);
            "zypper"
        }
        (Manager::Zypper, "update") => {
            args = vec!["--non-interactive", "update", "--dry-run"];
            "zypper"
        }
        (Manager::Apk, "install") => {
            args = vec!["add", "--simulate", "--"];
            args.extend(&name_refs);
            "apk"
        }
        (Manager::Apk, "remove") => {
            args = vec!["del", "--simulate", "--"];
            args.extend(&name_refs);
            "apk"
        }
        (Manager::Apk, "update") => {
            args = vec!["upgrade", "--simulate"];
            "apk"
        }
        // snap/flatpak have no dry-run; say so instead of faking a preview.
        (Manager::Snap | Manager::Flatpak, _) => {
            return Ok(json!({
                "manager": manager.id(), "action": action, "names": names,
                "items": names.iter().map(|n| json!({"name": n, "action": action})).collect::<Vec<_>>(),
                "warnings": ["this manager has no dry-run preview; the items above are exactly what you selected"],
                "command": command,
            }))
        }
        _ => return Err(AgentError::invalid(format!("unknown action {action}"))),
    };
    let out: Output = run(program, &args, TIMEOUT_PREVIEW_SECS)?;
    let text = format!("{}\n{}", out.stdout, out.stderr);
    let mut items: Vec<Value> = Vec::new();
    let mut download_bytes: Option<u64> = None;
    let mut delta_bytes: Option<i64> = None;
    for line in text.lines() {
        let t = line.trim();
        match manager {
            Manager::Apt => {
                // Inst vim (2:9.1.0 Ubuntu:24.04/noble [amd64])
                // Remv vim [2:9.0.0]
                if let Some(rest) = t.strip_prefix("Inst ") {
                    let name = rest.split_whitespace().next().unwrap_or("");
                    let version = rest
                        .split('(')
                        .nth(1)
                        .and_then(|v| v.split_whitespace().next());
                    items.push(json!({"name": name, "version": version, "action": "install"}));
                } else if let Some(rest) = t.strip_prefix("Remv ") {
                    let name = rest.split_whitespace().next().unwrap_or("");
                    items.push(json!({"name": name, "action": "remove"}));
                } else if let Some(rest) = t.strip_prefix("Need to get ") {
                    download_bytes = parse_size_with_unit(rest);
                } else if t.starts_with("After this operation, ") {
                    if let Some(rest) = t.strip_prefix("After this operation, ") {
                        if let Some(size) = parse_size_with_unit(rest) {
                            delta_bytes = Some(if t.contains("will be freed") {
                                -(size as i64)
                            } else {
                                size as i64
                            });
                        }
                    }
                }
            }
            Manager::Pacman => {
                let parts: Vec<&str> = t.split_whitespace().collect();
                if parts.len() == 2 && validate_package_name(parts[0]).is_ok() {
                    items.push(json!({"name": parts[0], "version": parts[1], "action": action}));
                }
            }
            Manager::Apk => {
                // (1/2) Installing musl (1.2.5-r0) / Purging vim (9.1-r0)
                if t.starts_with('(') {
                    let words: Vec<&str> = t.split_whitespace().collect();
                    if words.len() >= 4 {
                        let verb = words[1].to_ascii_lowercase();
                        let version = words[3].trim_matches(|c| c == '(' || c == ')');
                        items.push(json!({
                            "name": words[2], "version": version,
                            "action": if verb.starts_with("purg") || verb.starts_with("delet") { "remove" } else { "install" },
                        }));
                    }
                }
            }
            _ => {}
        }
    }
    let mut warnings: Vec<String> = Vec::new();
    if items.is_empty() {
        // dnf/zypper dry-run output is a human table; surface the requested
        // names plus the manager's own summary instead of inventing rows.
        items = names
            .iter()
            .map(|n| json!({"name": n, "action": action}))
            .collect();
        if !out.success && action != "update" {
            warnings.push(tail(text.trim(), SUMMARY_TAIL_CHARS));
        }
    }
    Ok(json!({
        "manager": manager.id(), "action": action, "names": names,
        "items": items,
        "downloadBytes": download_bytes,
        "installedBytesDelta": delta_bytes,
        "warnings": warnings,
        "command": command,
        "summary": tail(text.trim(), SUMMARY_TAIL_CHARS),
    }))
}

/// install / remove / update for one or more packages.
/// Caller (dispatch) enforces confirm + root rules.
pub fn mutate(params: &Value, action: &str) -> AgentResult<Value> {
    let manager = pick_manager(params)?;
    let names = package_names(params)?;
    if names.is_empty() && action != "update" {
        return Err(AgentError::invalid(
            "names must not be empty (except update-all)",
        ));
    }
    if action == "remove" {
        for name in &names {
            if is_essential(name) {
                return Err(AgentError::refused(format!(
                    "{name} is an essential system package and cannot be removed"
                )));
            }
        }
    }
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let remote = params
        .get("remote")
        .and_then(Value::as_str)
        .unwrap_or("flathub");
    if manager == Manager::Flatpak {
        validate_package_name(remote)?;
    }
    fn with_names<'a>(mut base: Vec<&'a str>, names: &[&'a str]) -> Vec<&'a str> {
        base.extend(names.iter().copied());
        base
    }
    let steps: Vec<(&str, Vec<&str>)> = match (manager, action) {
        (Manager::Apt, "install") => vec![(
            "apt-get",
            with_names(vec!["install", "-y", "--"], &name_refs),
        )],
        (Manager::Apt, "remove") => vec![(
            "apt-get",
            with_names(vec!["remove", "-y", "--"], &name_refs),
        )],
        (Manager::Apt, "update") => vec![
            ("apt-get", vec!["update"]),
            if names.is_empty() {
                ("apt-get", vec!["upgrade", "-y"])
            } else {
                (
                    "apt-get",
                    with_names(vec!["install", "--only-upgrade", "-y", "--"], &name_refs),
                )
            },
        ],
        (Manager::Dnf, "install") => {
            vec![("dnf", with_names(vec!["install", "-y", "--"], &name_refs))]
        }
        (Manager::Dnf, "remove") => {
            vec![("dnf", with_names(vec!["remove", "-y", "--"], &name_refs))]
        }
        (Manager::Dnf, "update") => {
            vec![("dnf", with_names(vec!["upgrade", "-y", "--"], &name_refs))]
        }
        (Manager::Pacman, "install") => vec![(
            "pacman",
            with_names(vec!["-S", "--noconfirm", "--"], &name_refs),
        )],
        (Manager::Pacman, "remove") => vec![(
            "pacman",
            with_names(vec!["-Rns", "--noconfirm", "--"], &name_refs),
        )],
        (Manager::Pacman, "update") => vec![("pacman", vec!["-Syu", "--noconfirm"])],
        (Manager::Zypper, "install") => vec![(
            "zypper",
            with_names(vec!["--non-interactive", "install", "--"], &name_refs),
        )],
        (Manager::Zypper, "remove") => vec![(
            "zypper",
            with_names(vec!["--non-interactive", "remove", "--"], &name_refs),
        )],
        (Manager::Zypper, "update") => vec![("zypper", vec!["--non-interactive", "update"])],
        (Manager::Apk, "install") => vec![("apk", with_names(vec!["add", "--"], &name_refs))],
        (Manager::Apk, "remove") => vec![("apk", with_names(vec!["del", "--"], &name_refs))],
        (Manager::Apk, "update") => vec![("apk", vec!["update"]), ("apk", vec!["upgrade"])],
        (Manager::Snap, "install") => vec![("snap", with_names(vec!["install", "--"], &name_refs))],
        (Manager::Snap, "remove") => vec![("snap", with_names(vec!["remove", "--"], &name_refs))],
        (Manager::Snap, "update") => vec![("snap", with_names(vec!["refresh"], &name_refs))],
        (Manager::Flatpak, "install") => {
            let mut args = vec!["install", "-y", remote];
            args.extend(&name_refs);
            vec![("flatpak", args)]
        }
        (Manager::Flatpak, "remove") => {
            vec![("flatpak", with_names(vec!["uninstall", "-y"], &name_refs))]
        }
        (Manager::Flatpak, "update") => {
            vec![("flatpak", with_names(vec!["update", "-y"], &name_refs))]
        }
        _ => return Err(AgentError::invalid(format!("unknown action {action}"))),
    };
    let mut combined = String::new();
    for (program, args) in &steps {
        let out = run(program, args, TIMEOUT_MUTATE_SECS)?;
        ensure_success(&out, &format!("{action} via {}", manager.id()))?;
        combined.push_str(&out.stdout);
        combined.push('\n');
    }
    Ok(json!({
        "ok": true,
        "manager": manager.id(), "action": action, "names": names,
        "message": format!("{action} completed via {}", manager.id()),
        "output": tail(combined.trim(), OUTPUT_TAIL_CHARS),
        "command": equivalent_command(manager, action, &names),
    }))
}

/// Refresh the package index (apt update / dnf makecache / ...).
/// snap has no index: report that honestly after checking for refreshes.
pub fn refresh(params: &Value) -> AgentResult<Value> {
    let manager = pick_manager(params)?;
    let (program, args): (&str, Vec<&str>) = match manager {
        Manager::Apt => ("apt-get", vec!["update"]),
        Manager::Dnf => ("dnf", vec!["makecache"]),
        Manager::Pacman => ("pacman", vec!["-Sy", "--noconfirm"]),
        Manager::Zypper => ("zypper", vec!["--non-interactive", "refresh"]),
        Manager::Apk => ("apk", vec!["update"]),
        Manager::Snap => ("snap", vec!["refresh", "--list"]),
        Manager::Flatpak => ("flatpak", vec!["update", "--appstream", "-y"]),
    };
    let out = run(program, &args, TIMEOUT_MUTATE_SECS)?;
    // snap refresh --list exits non-zero when nothing is due; that is fine.
    if manager != Manager::Snap {
        ensure_success(&out, &format!("refresh via {}", manager.id()))?;
    }
    Ok(json!({
        "ok": true,
        "manager": manager.id(),
        "message": if manager == Manager::Snap {
            "snap has no package index to refresh; checked for available refreshes".to_string()
        } else {
            format!("package index refreshed via {}", manager.id())
        },
        "output": tail(out.stdout.trim(), OUTPUT_TAIL_CHARS),
    }))
}

// ==================== Sources ====================

/// Directories/files source definitions may live in, per manager.
/// sourceSetEnabled refuses to edit anything outside these.
fn source_locations(manager: Manager) -> Vec<&'static str> {
    match manager {
        Manager::Apt => vec!["/etc/apt/sources.list", "/etc/apt/sources.list.d"],
        Manager::Dnf => vec!["/etc/yum.repos.d", "/etc/dnf/dnf.conf"],
        Manager::Zypper => vec!["/etc/zypp/repos.d"],
        Manager::Pacman => vec!["/etc/pacman.conf"],
        Manager::Apk => vec!["/etc/apk/repositories"],
        Manager::Snap | Manager::Flatpak => vec![],
    }
}

fn source_files(manager: Manager) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for location in source_locations(manager) {
        let path = std::path::Path::new(location);
        if path.is_dir() {
            if let Ok(read) = std::fs::read_dir(path) {
                let mut entries: Vec<_> = read.flatten().map(|e| e.path()).collect();
                entries.sort();
                files.extend(entries.into_iter().filter(|p| p.is_file()));
            }
        } else if path.is_file() {
            files.push(path.to_path_buf());
        }
    }
    files
}

fn source_json(id: String, name: String, uri: Option<String>, kind: &str, enabled: bool) -> Value {
    json!({
        "id": id,
        "name": name,
        "uri": uri.map(|u| crate::safety::redact_text(&u)),
        "kind": kind,
        "enabled": enabled,
    })
}

/// Structured repository sources for one manager (frontend shape).
/// `id` is `<file>#<line-or-section>` so setEnabled can find it again;
/// the path part is re-validated against the allowlist before any edit.
pub fn sources(params: &Value) -> AgentResult<Value> {
    let manager = pick_manager(params)?;
    let mut entries: Vec<Value> = Vec::new();
    match manager {
        Manager::Snap => {
            // Snaps come from the Snap Store; there are no local sources.
        }
        Manager::Flatpak => {
            let out = run(
                "flatpak",
                &["remotes", "--show-disabled", "--columns=name,url,options"],
                TIMEOUT_QUERY_SECS,
            )
            .or_else(|_| {
                run(
                    "flatpak",
                    &["remotes", "--columns=name,url"],
                    TIMEOUT_QUERY_SECS,
                )
            })?;
            for line in out.stdout.lines() {
                let cols: Vec<&str> = line.split('\t').collect();
                if cols.is_empty() || cols[0].is_empty() {
                    continue;
                }
                let disabled = cols.get(2).is_some_and(|o| o.contains("disabled"));
                entries.push(source_json(
                    format!("flatpak#{}", cols[0]),
                    cols[0].to_string(),
                    cols.get(1).map(|s| s.to_string()),
                    "remote",
                    !disabled,
                ));
            }
        }
        Manager::Apk => {
            for file in source_files(manager) {
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                for (index, line) in text.lines().enumerate() {
                    let trimmed = line.trim();
                    let (enabled, uri) = match trimmed.strip_prefix('#') {
                        Some(rest) if rest.trim().starts_with("http") => (false, rest.trim()),
                        _ if trimmed.starts_with("http") => (true, trimmed),
                        _ => continue,
                    };
                    entries.push(source_json(
                        format!("{}#{}", file.display(), index),
                        uri.to_string(),
                        Some(uri.to_string()),
                        "repository",
                        enabled,
                    ));
                }
            }
        }
        Manager::Apt => {
            for file in source_files(manager) {
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let is_deb822 = file.extension().is_some_and(|e| e == "sources");
                if is_deb822 {
                    for (index, section) in text.split("\n\n").enumerate() {
                        let mut uris = "";
                        let mut suites = "";
                        let mut enabled = true;
                        let mut types = "deb";
                        for line in section.lines() {
                            if let Some((key, value)) = line.split_once(':') {
                                match key.trim() {
                                    "URIs" => uris = value.trim(),
                                    "Suites" => suites = value.trim(),
                                    "Types" => types = value.trim(),
                                    "Enabled" => enabled = value.trim().eq_ignore_ascii_case("yes"),
                                    _ => {}
                                }
                            }
                        }
                        if uris.is_empty() {
                            continue;
                        }
                        entries.push(source_json(
                            format!("{}#{}", file.display(), index),
                            format!("{types} {uris} {suites}").trim().to_string(),
                            Some(uris.to_string()),
                            "deb822",
                            enabled,
                        ));
                    }
                } else {
                    for (index, line) in text.lines().enumerate() {
                        let trimmed = line.trim();
                        let (enabled, body) = match trimmed.strip_prefix('#') {
                            Some(rest) => (false, rest.trim()),
                            None => (true, trimmed),
                        };
                        let mut parts = body.split_whitespace();
                        let kind = parts.next().unwrap_or("");
                        if kind != "deb" && kind != "deb-src" {
                            continue;
                        }
                        // Skip [options] to reach the URI.
                        let uri = parts.find(|p| p.starts_with("http") || p.starts_with("file:"));
                        entries.push(source_json(
                            format!("{}#{}", file.display(), index),
                            body.to_string(),
                            uri.map(str::to_string),
                            kind,
                            enabled,
                        ));
                    }
                }
            }
        }
        Manager::Dnf | Manager::Zypper | Manager::Pacman => {
            for file in source_files(manager) {
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let mut section: Option<(String, bool)> = None;
                let mut name = String::new();
                let mut uri: Option<String> = None;
                let mut enabled = true;
                let flush = |section: &Option<(String, bool)>,
                             name: &str,
                             uri: &Option<String>,
                             enabled: bool,
                             entries: &mut Vec<Value>| {
                    if let Some((id, header_enabled)) = section {
                        if id != "options" && id != "main" {
                            entries.push(source_json(
                                format!("{}#{}", file.display(), id),
                                if name.is_empty() {
                                    id.clone()
                                } else {
                                    name.to_string()
                                },
                                uri.clone(),
                                "repo",
                                enabled && *header_enabled,
                            ));
                        }
                    }
                };
                for line in text.lines() {
                    let trimmed = line.trim();
                    let (header_enabled, body) = match trimmed.strip_prefix('#') {
                        Some(rest)
                            if manager == Manager::Pacman && rest.trim().starts_with('[') =>
                        {
                            (false, rest.trim())
                        }
                        _ => (true, trimmed),
                    };
                    if body.starts_with('[') && body.ends_with(']') {
                        flush(&section, &name, &uri, enabled, &mut entries);
                        section =
                            Some((body[1..body.len() - 1].trim().to_string(), header_enabled));
                        name = String::new();
                        uri = None;
                        enabled = true;
                        continue;
                    }
                    if section.is_none() {
                        continue;
                    }
                    let body = body.strip_prefix('#').map(str::trim).unwrap_or(body);
                    if let Some((key, value)) = body.split_once('=') {
                        match key.trim() {
                            "name" => name = value.trim().to_string(),
                            "baseurl" | "metalink" | "mirrorlist" | "Server" => {
                                if uri.is_none() {
                                    uri = Some(value.trim().to_string());
                                }
                            }
                            "enabled" => enabled = matches!(value.trim(), "1" | "true" | "yes"),
                            _ => {}
                        }
                    }
                }
                flush(&section, &name, &uri, enabled, &mut entries);
            }
        }
    }
    Ok(json!({"manager": manager.id(), "sources": entries}))
}

/// Enable/disable one source. Caller enforces confirm + root for system
/// managers. Only files under the manager's allowlisted locations are edited.
pub fn source_set_enabled(params: &Value) -> AgentResult<Value> {
    let manager = pick_manager(params)?;
    let source_id = params
        .get("sourceId")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("sourceId is required"))?;
    let enabled = params
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| AgentError::invalid("enabled (bool) is required"))?;
    if manager == Manager::Snap {
        return Err(AgentError::new(
            "not_available",
            "snap has no configurable sources",
        ));
    }
    if manager == Manager::Flatpak {
        let name = source_id
            .strip_prefix("flatpak#")
            .ok_or_else(|| AgentError::invalid("invalid flatpak source id"))?;
        validate_package_name(name)?;
        let flag = if enabled { "--enable" } else { "--disable" };
        let out = run(
            "flatpak",
            &["remote-modify", flag, name],
            TIMEOUT_QUERY_SECS,
        )?;
        ensure_success(&out, "flatpak remote-modify")?;
        return Ok(
            json!({"ok": true, "message": format!("flatpak remote {name} {}", if enabled { "enabled" } else { "disabled" })}),
        );
    }
    let (file, key) = source_id
        .rsplit_once('#')
        .ok_or_else(|| AgentError::invalid("invalid source id"))?;
    let allowed = source_locations(manager)
        .iter()
        .any(|loc| file == *loc || file.starts_with(&format!("{loc}/")));
    if !allowed || file.contains("..") {
        return Err(AgentError::refused(format!(
            "refusing to edit {file}: not a {} source location",
            manager.id()
        )));
    }
    let text = std::fs::read_to_string(file)
        .map_err(|e| AgentError::new("not_found", format!("cannot read {file}: {e}")))?;
    let new_text = match manager {
        Manager::Apt if file.ends_with(".sources") => {
            let index: usize = key
                .parse()
                .map_err(|_| AgentError::invalid("invalid deb822 section index"))?;
            edit_deb822(&text, index, enabled)?
        }
        Manager::Apt | Manager::Apk => {
            let index: usize = key
                .parse()
                .map_err(|_| AgentError::invalid("invalid source line index"))?;
            edit_commented_line(&text, index, enabled)?
        }
        Manager::Dnf | Manager::Zypper => edit_ini_enabled(&text, key, enabled)?,
        Manager::Pacman => edit_pacman_section(&text, key, enabled)?,
        _ => unreachable!(),
    };
    std::fs::write(file, new_text)?;
    Ok(json!({
        "ok": true,
        "message": format!("source {} in {file}", if enabled { "enabled" } else { "disabled" }),
    }))
}

fn edit_commented_line(text: &str, index: usize, enabled: bool) -> AgentResult<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let line = lines
        .get(index)
        .ok_or_else(|| AgentError::invalid("source line no longer exists; refresh sources"))?
        .clone();
    let trimmed = line.trim_start();
    lines[index] = if enabled {
        trimmed
            .strip_prefix('#')
            .map(|rest| rest.trim_start().to_string())
            .unwrap_or_else(|| line.clone())
    } else if trimmed.starts_with('#') {
        line.clone()
    } else {
        format!("# {trimmed}")
    };
    Ok(lines.join("\n") + "\n")
}

fn edit_deb822(text: &str, index: usize, enabled: bool) -> AgentResult<String> {
    let mut sections: Vec<String> = text.split("\n\n").map(str::to_string).collect();
    let section = sections
        .get(index)
        .ok_or_else(|| AgentError::invalid("source section no longer exists; refresh sources"))?
        .clone();
    let value = if enabled { "yes" } else { "no" };
    let mut lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for line in section.lines() {
        if line.trim_start().starts_with("Enabled:") {
            lines.push(format!("Enabled: {value}"));
            replaced = true;
        } else {
            lines.push(line.to_string());
        }
    }
    if !replaced {
        lines.push(format!("Enabled: {value}"));
    }
    sections[index] = lines.join("\n");
    Ok(sections.join("\n\n"))
}

fn edit_ini_enabled(text: &str, section_id: &str, enabled: bool) -> AgentResult<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut found = false;
    let mut wrote = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_section && !wrote {
                out.push(format!("enabled={}", if enabled { 1 } else { 0 }));
                wrote = true;
            }
            in_section = trimmed[1..trimmed.len() - 1].trim() == section_id;
            if in_section {
                found = true;
            }
            out.push(line.to_string());
            continue;
        }
        if in_section && trimmed.starts_with("enabled") && trimmed.contains('=') {
            out.push(format!("enabled={}", if enabled { 1 } else { 0 }));
            wrote = true;
            continue;
        }
        out.push(line.to_string());
    }
    if in_section && !wrote {
        out.push(format!("enabled={}", if enabled { 1 } else { 0 }));
    }
    if !found {
        return Err(AgentError::invalid(
            "source section no longer exists; refresh sources",
        ));
    }
    Ok(out.join("\n") + "\n")
}

fn edit_pacman_section(text: &str, section_id: &str, enabled: bool) -> AgentResult<String> {
    // Keys that belong to a repo section; only these are (un)commented so
    // explanatory comments in the file are left alone.
    const REPO_KEYS: &[&str] = &["Server", "Include", "SigLevel", "Usage"];
    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut found = false;
    for line in text.lines() {
        let trimmed = line.trim();
        let uncommented = trimmed.strip_prefix('#').map(str::trim).unwrap_or(trimmed);
        if uncommented.starts_with('[') && uncommented.ends_with(']') {
            in_section = uncommented[1..uncommented.len() - 1].trim() == section_id;
            if in_section {
                found = true;
                out.push(if enabled {
                    uncommented.to_string()
                } else {
                    format!("#{}", uncommented)
                });
                continue;
            }
        }
        if in_section {
            let key = uncommented.split('=').next().unwrap_or("").trim();
            if REPO_KEYS.contains(&key) {
                out.push(if enabled {
                    uncommented.to_string()
                } else {
                    format!("#{}", uncommented)
                });
                continue;
            }
        }
        out.push(line.to_string());
    }
    if !found {
        return Err(AgentError::invalid(
            "source section no longer exists; refresh sources",
        ));
    }
    Ok(out.join("\n") + "\n")
}

/// Manager availability + versions for system.info (all known managers).
pub fn managers_info() -> Vec<Value> {
    [
        Manager::Apt,
        Manager::Snap,
        Manager::Flatpak,
        Manager::Apk,
        Manager::Zypper,
        Manager::Pacman,
        Manager::Dnf,
    ]
    .into_iter()
    .map(|manager| {
        let available = which(manager.binary()).is_some();
        let version = if available {
            run(manager.binary(), &["--version"], TIMEOUT_QUERY_SECS)
                .ok()
                .and_then(|out| out.stdout.lines().next().map(|l| l.trim().to_string()))
                .filter(|v| !v.is_empty())
        } else {
            None
        };
        json!({"id": manager.id(), "available": available, "version": version})
    })
    .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    fn release(id: &str, like: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("ID".into(), id.into()), ("ID_LIKE".into(), like.into())])
    }

    #[test]
    fn detection_prefers_os_release_family() {
        let all = |_: &str| true;
        assert_eq!(
            detect_managers_with(all, &release("ubuntu", "debian"))[0],
            Manager::Apt
        );
        assert_eq!(
            detect_managers_with(all, &release("fedora", ""))[0],
            Manager::Dnf
        );
        assert_eq!(
            detect_managers_with(all, &release("arch", ""))[0],
            Manager::Pacman
        );
        assert_eq!(
            detect_managers_with(all, &release("opensuse-tumbleweed", "suse"))[0],
            Manager::Zypper
        );
        assert_eq!(
            detect_managers_with(all, &release("alpine", ""))[0],
            Manager::Apk
        );
        // Unknown ID falls back to ID_LIKE.
        assert_eq!(
            detect_managers_with(all, &release("myfork", "debian"))[0],
            Manager::Apt
        );
        // Secondary managers come last.
        let detected = detect_managers_with(all, &release("ubuntu", ""));
        assert_eq!(detected.last(), Some(&Manager::Flatpak));
    }

    #[test]
    fn detection_skips_missing_binaries() {
        let only_apk = |bin: &str| bin == "apk";
        assert_eq!(
            detect_managers_with(only_apk, &release("ubuntu", "debian")),
            vec![Manager::Apk]
        );
        assert!(detect_managers_with(|_| false, &release("ubuntu", "")).is_empty());
    }

    #[test]
    fn essential_protection() {
        for name in [
            "systemd",
            "apt",
            "libc6",
            "linux-image-6.8.0",
            "kernel-core",
            "sudo",
        ] {
            assert!(is_essential(name), "{name}");
        }
        for name in ["htop", "python3", "systemd-container", "aptitude"] {
            assert!(!is_essential(name), "{name}");
        }
    }

    #[test]
    fn apk_version_split() {
        assert_eq!(
            split_apk_version("musl-1.2.5-r0"),
            Some(("musl".into(), "1.2.5-r0".into()))
        );
        assert_eq!(
            split_apk_version("ca-certificates-2024-r0").unwrap().0,
            "ca-certificates"
        );
    }
    #[test]
    fn equivalent_commands() {
        assert_eq!(
            equivalent_command(Manager::Apt, "install", &["vim".into(), "htop".into()]),
            "sudo apt-get install -y vim htop"
        );
        assert_eq!(
            equivalent_command(Manager::Flatpak, "update", &[]),
            "flatpak update -y"
        );
        assert_eq!(
            equivalent_command(Manager::Snap, "remove", &["x".into()]),
            "snap remove x"
        );
    }

    #[test]
    fn source_line_toggle() {
        let text = "deb http://a/ubuntu noble main\n# deb http://b/ubuntu noble main\n";
        let off = edit_commented_line(text, 0, false).unwrap();
        assert!(off.starts_with("# deb http://a"));
        let on = edit_commented_line(text, 1, true).unwrap();
        assert!(on.contains("\ndeb http://b"));
        assert!(edit_commented_line(text, 9, true).is_err());
    }

    #[test]
    fn ini_and_deb822_and_pacman_edits() {
        let ini = "[fedora]\nname=Fedora\nenabled=1\n\n[updates]\nname=Updates\n";
        let off = edit_ini_enabled(ini, "fedora", false).unwrap();
        assert!(off.contains("[fedora]\nname=Fedora\nenabled=0"));
        let on = edit_ini_enabled(ini, "updates", true).unwrap();
        assert!(on.contains("enabled=1"));
        assert!(edit_ini_enabled(ini, "nope", true).is_err());

        let deb822 = "Types: deb\nURIs: http://a/ubuntu\nSuites: noble\n";
        let off = edit_deb822(deb822, 0, false).unwrap();
        assert!(off.contains("Enabled: no"));

        let pacman = "[options]\nHoldPkg = pacman\n\n[core]\nInclude = /etc/pacman.d/mirrorlist\n# a comment\n";
        let off = edit_pacman_section(pacman, "core", false).unwrap();
        assert!(off.contains("#[core]"));
        assert!(off.contains("#Include ="));
        assert!(off.contains("# a comment"));
        let on = edit_pacman_section(&off, "core", true).unwrap();
        assert!(on.contains("[core]\nInclude ="));
    }

    #[test]
    fn size_parsing() {
        assert_eq!(
            parse_size_with_unit("12.3 MB of archives"),
            Some(12_300_000)
        );
        assert_eq!(parse_size_with_unit("456 kB"), Some(456_000));
        assert_eq!(parse_size_with_unit("bogus"), None);
    }

    #[test]
    fn package_names_validation() {
        assert_eq!(
            package_names(&json!({"names": ["vim", "htop"]})).unwrap(),
            vec!["vim", "htop"]
        );
        assert_eq!(
            package_names(&json!({"package": "vim"})).unwrap(),
            vec!["vim"]
        );
        assert!(package_names(&json!({"names": ["--force"]})).is_err());
        assert!(package_names(&json!({})).unwrap().is_empty());
    }
}
