//! File operations with path safety, a manifest-backed trash, and undo.
//! Speaks the frontend contract (sources[]/paths[] arrays, undoToken,
//! trashIds, ISO timestamps); legacy single-path params still work.

use crate::constants::*;
use crate::exec::{ensure_success, run};
use crate::safety::{
    base64_encode, ensure_not_protected, home_dir, iso8601_utc, normalize_path, AgentError,
    AgentResult,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn param_path(params: &Value, key: &str) -> AgentResult<PathBuf> {
    let raw = params
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid(format!("{key} is required")))?;
    normalize_path(raw)
}

/// Paths from `key: [...]` (frontend) or a legacy single `legacy_key: "..."`.
fn param_paths(params: &Value, key: &str, legacy_key: &str) -> AgentResult<Vec<PathBuf>> {
    let mut paths = Vec::new();
    if let Some(array) = params.get(key).and_then(Value::as_array) {
        for item in array {
            let raw = item
                .as_str()
                .ok_or_else(|| AgentError::invalid(format!("{key} must be strings")))?;
            paths.push(normalize_path(raw)?);
        }
    } else if let Some(raw) = params.get(legacy_key).and_then(Value::as_str) {
        paths.push(normalize_path(raw)?);
    }
    if paths.is_empty() {
        return Err(AgentError::invalid(format!("{key} must not be empty")));
    }
    Ok(paths)
}

fn limit(params: &Value) -> usize {
    params
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_LIMIT))
        .unwrap_or(DEFAULT_LIMIT)
}

fn owner_names() -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string("/etc/passwd") {
        for line in text.lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() >= 3 {
                if let Ok(uid) = fields[2].parse::<u32>() {
                    map.insert(uid, fields[0].to_string());
                }
            }
        }
    }
    map
}

fn permissions_string(mode: u32, is_dir: bool, is_symlink: bool) -> String {
    let kind = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let mut out = String::with_capacity(10);
    out.push(kind);
    for (bit, ch) in [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ] {
        out.push(if mode & bit != 0 { ch } else { '-' });
    }
    out
}

fn entry_json(path: &Path, meta: &std::fs::Metadata, owners: &BTreeMap<u32, String>) -> Value {
    let is_symlink = meta.file_type().is_symlink();
    let kind = if is_symlink {
        "symlink"
    } else if meta.is_dir() {
        "directory"
    } else if meta.is_file() {
        "file"
    } else {
        "other"
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let modified_unix = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    json!({
        "name": name,
        "path": path.to_string_lossy(),
        "kind": kind,
        "sizeBytes": if meta.is_file() { meta.len() } else { 0 },
        "modifiedAt": modified_unix.map(iso8601_utc),
        "modifiedUnix": modified_unix,
        "hidden": name.starts_with('.'),
        "permissions": permissions_string(meta.mode(), meta.is_dir(), is_symlink),
        "owner": owners.get(&meta.uid()),
    })
}

pub fn list(params: &Value) -> AgentResult<Value> {
    let dir = match params.get("path").and_then(Value::as_str) {
        Some(raw) => normalize_path(raw)?,
        None => home_dir()?,
    };
    let show_hidden = params
        .get("showHidden")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let owners = owner_names();
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            entries.push(entry_json(&entry.path(), &meta, &owners));
        }
    }
    entries.sort_by(|a, b| {
        let dir_rank = |v: &Value| if v["kind"] == "directory" { 0 } else { 1 };
        dir_rank(a)
            .cmp(&dir_rank(b))
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    let total = entries.len();
    // The file browser wants the whole folder; cap only at the hard bound
    // unless the caller asked for a smaller page.
    let cap = params
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_LIMIT))
        .unwrap_or(MAX_LIMIT);
    entries.truncate(cap);
    Ok(json!({
        "path": dir.to_string_lossy(),
        "parent": dir.parent().map(|p| p.to_string_lossy().into_owned()),
        "total": total,
        "entries": entries,
    }))
}

/// Recursive sizes for a set of folders (measured in the background by the UI).
pub fn folder_sizes(params: &Value) -> AgentResult<Value> {
    let paths = param_paths(params, "paths", "path")?;
    let sizes: Vec<Value> = paths
        .iter()
        .map(|path| {
            let (bytes, files) = tree_size(path);
            json!({"path": path.to_string_lossy(), "sizeBytes": bytes, "fileCount": files})
        })
        .collect();
    Ok(json!({"sizes": sizes}))
}

/// Bounded recursive walk. Calls `visit(path, metadata)`; returns entries seen.
/// Symlinked directories are reported but never descended into.
pub fn walk(
    root: &Path,
    max_depth: usize,
    visit: &mut dyn FnMut(&Path, &std::fs::Metadata),
) -> usize {
    let mut seen = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((path, depth)) = stack.pop() {
        if seen >= MAX_WALK_ENTRIES {
            break;
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        seen += 1;
        visit(&path, &meta);
        if meta.is_dir() && depth < max_depth {
            if let Ok(read) = std::fs::read_dir(&path) {
                for entry in read.flatten() {
                    stack.push((entry.path(), depth + 1));
                }
            }
        }
    }
    seen
}

/// Total size of a file or directory tree (bounded).
pub fn tree_size(root: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    walk(root, MAX_WALK_DEPTH, &mut |_, meta| {
        if meta.is_file() {
            bytes += meta.len();
            files += 1;
        }
    });
    (bytes, files)
}

fn ensure_destination_free(dest: &Path, overwrite: bool) -> AgentResult<()> {
    if dest.symlink_metadata().is_ok() && !overwrite {
        return Err(AgentError::new(
            "already_exists",
            format!(
                "destination already exists: {} (pass overwrite:true to replace)",
                dest.display()
            ),
        ));
    }
    Ok(())
}

fn copy_tree(src: &Path, dest: &Path) -> AgentResult<()> {
    let meta = std::fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(src)?;
        std::os::unix::fs::symlink(&target, dest)?;
    } else if meta.is_dir() {
        std::fs::create_dir_all(dest)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_tree(&entry.path(), &dest.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dest)?;
    }
    Ok(())
}

pub fn remove_tree(path: &Path) -> AgentResult<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

// ==================== Undo records ====================

fn data_base() -> AgentResult<PathBuf> {
    Ok(std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or(home_dir()?.join(".local/share")))
}

fn undo_dir() -> AgentResult<PathBuf> {
    Ok(data_base()?.join(UNDO_RELATIVE_DIR))
}

fn new_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{}-{}-{nanos}", now_unix(), std::process::id())
}

/// Persist an undo record and return its token.
fn save_undo(record: Value) -> AgentResult<String> {
    let dir = undo_dir()?;
    std::fs::create_dir_all(&dir)?;
    let token = new_token();
    std::fs::write(dir.join(format!("{token}.json")), record.to_string())?;
    Ok(token)
}

fn load_undo(token: &str) -> AgentResult<Value> {
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AgentError::invalid("invalid undo token"));
    }
    let path = undo_dir()?.join(format!("{token}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|_| AgentError::new("not_found", "undo record no longer exists"))?;
    let record: Value = serde_json::from_str(&text)
        .map_err(|e| AgentError::new("io_error", format!("corrupt undo record: {e}")))?;
    let _ = std::fs::remove_file(&path);
    Ok(record)
}

/// Resolve where `source` lands: inside `destination` when it is an existing
/// directory (the UI's copy/move prompt), otherwise the destination itself
/// (single-source rename semantics).
fn landing_path(source: &Path, destination: &Path, multi: bool) -> AgentResult<PathBuf> {
    if destination.is_dir() {
        let name = source
            .file_name()
            .ok_or_else(|| AgentError::refused("cannot copy or move /"))?;
        Ok(destination.join(name))
    } else if multi {
        Err(AgentError::invalid(format!(
            "destination {} is not an existing folder (required for multiple items)",
            destination.display()
        )))
    } else {
        Ok(destination.to_path_buf())
    }
}

pub fn copy(params: &Value) -> AgentResult<Value> {
    let sources = param_paths(params, "sources", "source")?;
    let destination = param_path(params, "destination")?;
    let overwrite = params
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut created: Vec<String> = Vec::new();
    for src in &sources {
        let dest = landing_path(src, &destination, sources.len() > 1)?;
        ensure_destination_free(&dest, overwrite)?;
        if dest.starts_with(src) && src.is_dir() {
            return Err(AgentError::refused("cannot copy a directory into itself"));
        }
        if overwrite && dest.symlink_metadata().is_ok() {
            remove_tree(&dest)?;
        }
        copy_tree(src, &dest)?;
        created.push(dest.to_string_lossy().into_owned());
    }
    let token = save_undo(json!({"kind": "removeCreated", "paths": created})).ok();
    Ok(json!({
        "ok": true,
        "message": format!("copied {} item(s)", created.len()),
        "destination": destination.to_string_lossy(),
        "created": created,
        "undoToken": token,
    }))
}

pub fn move_path(params: &Value) -> AgentResult<Value> {
    let sources = param_paths(params, "sources", "source")?;
    let destination = param_path(params, "destination")?;
    let overwrite = params
        .get("overwrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut pairs: Vec<Value> = Vec::new();
    for src in &sources {
        ensure_not_protected(src, "move")?;
        let dest = landing_path(src, &destination, sources.len() > 1)?;
        if &dest == src {
            continue;
        }
        ensure_destination_free(&dest, overwrite)?;
        if dest.starts_with(src) && src.is_dir() {
            return Err(AgentError::refused("cannot move a directory into itself"));
        }
        if overwrite && dest.symlink_metadata().is_ok() {
            remove_tree(&dest)?;
        }
        if std::fs::rename(src, &dest).is_err() {
            copy_tree(src, &dest)?;
            remove_tree(src)?;
        }
        pairs.push(json!([dest.to_string_lossy(), src.to_string_lossy()]));
    }
    let token = if pairs.is_empty() {
        None
    } else {
        save_undo(json!({"kind": "moveBack", "pairs": pairs})).ok()
    };
    Ok(json!({
        "ok": true,
        "message": "moved",
        "destination": destination.to_string_lossy(),
        "undoToken": token,
    }))
}

fn validate_plain_name(name: &str) -> AgentResult<()> {
    if name.is_empty() || name.contains('/') || name.contains('\0') || name == "." || name == ".." {
        Err(AgentError::invalid("name must be a plain file name"))
    } else {
        Ok(())
    }
}

pub fn rename(params: &Value) -> AgentResult<Value> {
    let src = param_path(params, "path")?;
    ensure_not_protected(&src, "rename")?;
    let new_name = params
        .get("newName")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("newName is required"))?;
    validate_plain_name(new_name)?;
    let parent = src
        .parent()
        .ok_or_else(|| AgentError::refused("cannot rename /"))?;
    let dest = parent.join(new_name);
    ensure_destination_free(&dest, false)?;
    std::fs::rename(&src, &dest)?;
    let token = save_undo(json!({
        "kind": "moveBack",
        "pairs": [[dest.to_string_lossy(), src.to_string_lossy()]],
    }))
    .ok();
    Ok(json!({
        "ok": true,
        "message": format!("renamed to {new_name}"),
        "source": src.to_string_lossy(),
        "destination": dest.to_string_lossy(),
        "undoToken": token,
    }))
}

pub fn mkdir(params: &Value) -> AgentResult<Value> {
    let parent = param_path(params, "path")?;
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("name is required"))?;
    validate_plain_name(name)?;
    let dest = parent.join(name);
    ensure_destination_free(&dest, false)?;
    std::fs::create_dir(&dest)?;
    let token = save_undo(json!({
        "kind": "removeCreated",
        "paths": [dest.to_string_lossy()],
    }))
    .ok();
    Ok(json!({
        "ok": true,
        "message": format!("created folder {name}"),
        "path": dest.to_string_lossy(),
        "undoToken": token,
    }))
}

/// Create an archive (tar.gz / tar.xz via tar, zip via zip when present).
/// `destination` may be a folder (archive is named after the first source)
/// or the exact archive path.
pub fn compress(params: &Value) -> AgentResult<Value> {
    let sources = param_paths(params, "sources", "paths")
        .or_else(|_| param_paths(params, "paths", "path"))?;
    let destination = param_path(params, "destination")?;
    let format = params
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("tar.gz");
    if !ARCHIVE_FORMATS.contains(&format) {
        return Err(AgentError::invalid(format!(
            "unsupported archive format {format} (use {})",
            ARCHIVE_FORMATS.join(", ")
        )));
    }
    let dest = if destination.is_dir() {
        let stem = sources[0]
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archive".to_string());
        destination.join(format!("{stem}.{format}"))
    } else {
        destination.clone()
    };
    ensure_destination_free(
        &dest,
        params
            .get("overwrite")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    )?;
    let dest_str = dest.to_string_lossy().into_owned();
    let source_strs: Vec<String> = sources
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    // Archive members relative to their parent when all share one, so the
    // archive does not embed absolute paths.
    let common_parent = sources[0].parent().map(Path::to_path_buf);
    let relative: Option<Vec<String>> = common_parent.as_ref().and_then(|parent| {
        sources
            .iter()
            .map(|s| {
                if s.parent() == Some(parent.as_path()) {
                    s.file_name().map(|n| n.to_string_lossy().into_owned())
                } else {
                    None
                }
            })
            .collect()
    });
    let out = match format {
        "tar.gz" | "tar.xz" => {
            let flag = if format == "tar.gz" { "-czf" } else { "-cJf" };
            match (&common_parent, &relative) {
                (Some(parent), Some(names)) => {
                    let mut args: Vec<&str> =
                        vec![flag, &dest_str, "-C", parent.to_str().unwrap_or("/"), "--"];
                    args.extend(names.iter().map(String::as_str));
                    run("tar", &args, TIMEOUT_FILE_SECS)?
                }
                _ => {
                    let mut args: Vec<&str> = vec![flag, &dest_str, "--"];
                    args.extend(source_strs.iter().map(String::as_str));
                    run("tar", &args, TIMEOUT_FILE_SECS)?
                }
            }
        }
        "zip" => {
            if crate::exec::which("zip").is_none() {
                return Err(AgentError::new(
                    "not_available",
                    "the zip program is not installed in this distro; use tar.gz instead",
                ));
            }
            let mut args: Vec<&str> = vec!["-r", &dest_str, "--"];
            args.extend(source_strs.iter().map(String::as_str));
            run("zip", &args, TIMEOUT_FILE_SECS)?
        }
        _ => unreachable!(),
    };
    ensure_success(&out, "compress")?;
    let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    let token = save_undo(json!({
        "kind": "removeCreated",
        "paths": [dest_str.clone()],
    }))
    .ok();
    Ok(json!({
        "ok": true,
        "message": format!("created {}", dest.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
        "destination": dest_str,
        "sizeBytes": size,
        "sources": source_strs,
        "undoToken": token,
    }))
}

fn is_hidden_under(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root)
        .map(|rel| {
            rel.components()
                .any(|c| c.as_os_str().to_string_lossy().starts_with('.') && c.as_os_str() != ".")
        })
        .unwrap_or(false)
}

pub fn search(params: &Value) -> AgentResult<Value> {
    let root = match params.get("path").and_then(Value::as_str) {
        Some(raw) => normalize_path(raw)?,
        None => home_dir()?,
    };
    let query_raw = params
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("query is required"))?;
    if query_raw.is_empty() {
        return Err(AgentError::invalid("query must not be empty"));
    }
    let query = query_raw.to_ascii_lowercase();
    let mode = params.get("mode").and_then(Value::as_str).unwrap_or("name");
    let show_hidden = params
        .get("showHidden")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let depth = params
        .get("maxDepth")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).min(MAX_WALK_DEPTH))
        .unwrap_or(DEFAULT_SEARCH_DEPTH);
    let max = limit(params);
    let owners = owner_names();
    let mut results: Vec<Value> = Vec::new();
    walk(&root, depth, &mut |path, meta| {
        if results.len() >= max {
            return;
        }
        if !show_hidden && is_hidden_under(&root, path) {
            return;
        }
        if mode == "content" {
            if !meta.is_file() || meta.len() > CONTENT_SEARCH_MAX_FILE_BYTES {
                return;
            }
            let Ok(bytes) = std::fs::read(path) else {
                return;
            };
            if bytes.contains(&0) {
                return; // binary
            }
            let text = String::from_utf8_lossy(&bytes);
            for (index, line) in text.lines().enumerate() {
                if line.to_ascii_lowercase().contains(&query) {
                    let mut entry = entry_json(path, meta, &owners);
                    entry["snippet"] = json!(line
                        .trim()
                        .chars()
                        .take(SNIPPET_MAX_CHARS)
                        .collect::<String>());
                    entry["line"] = json!(index + 1);
                    results.push(entry);
                    break; // one hit per file keeps results readable
                }
            }
        } else if let Some(name) = path.file_name() {
            if name.to_string_lossy().to_ascii_lowercase().contains(&query) {
                results.push(entry_json(path, meta, &owners));
            }
        }
    });
    Ok(json!({
        "path": root.to_string_lossy(),
        "query": query_raw,
        "mode": mode,
        "results": results,
    }))
}

/// FNV-1a 64-bit content hash; candidate groups are byte-verified afterwards,
/// so a hash collision can never produce a false duplicate.
fn content_hash(path: &Path) -> Option<u64> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut buf = [0u8; IO_BUFFER_BYTES];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for byte in &buf[..n] {
                    hash ^= *byte as u64;
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
            Err(_) => return None,
        }
    }
    Some(hash)
}

fn files_identical(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut fa), Ok(mut fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let (mut ba, mut bb) = ([0u8; IO_BUFFER_BYTES], [0u8; IO_BUFFER_BYTES]);
    loop {
        match (fa.read(&mut ba), fb.read(&mut bb)) {
            (Ok(0), Ok(0)) => return true,
            (Ok(na), Ok(nb)) if na == nb && ba[..na] == bb[..nb] => {}
            _ => return false,
        }
    }
}

pub fn duplicates(params: &Value) -> AgentResult<Value> {
    let root = match params.get("path").and_then(Value::as_str) {
        Some(raw) => normalize_path(raw)?,
        None => home_dir()?,
    };
    let min_size = params
        .get("minSizeBytes")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let mut by_size: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
    walk(&root, MAX_WALK_DEPTH, &mut |path, meta| {
        if meta.is_file() && meta.len() >= min_size {
            by_size
                .entry(meta.len())
                .or_default()
                .push(path.to_path_buf());
        }
    });
    let mut groups = Vec::new();
    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut by_hash: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
        for path in paths {
            if let Some(hash) = content_hash(&path) {
                by_hash.entry(hash).or_default().push(path);
            }
        }
        for (hash, same_hash) in by_hash {
            if same_hash.len() < 2 {
                continue;
            }
            let verified: Vec<&PathBuf> = same_hash
                .iter()
                .filter(|p| **p == same_hash[0] || files_identical(&same_hash[0], p))
                .collect();
            if verified.len() >= 2 {
                groups.push(json!({
                    "sizeBytes": size,
                    "hash": format!("{hash:016x}"),
                    "wastedBytes": size * (verified.len() as u64 - 1),
                    "paths": verified.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
                }));
            }
        }
    }
    groups.sort_by(|a, b| b["wastedBytes"].as_u64().cmp(&a["wastedBytes"].as_u64()));
    groups.truncate(limit(params));
    Ok(json!({"path": root.to_string_lossy(), "groups": groups}))
}

// ==================== Preview / write ====================

pub fn preview(params: &Value) -> AgentResult<Value> {
    use std::io::Read;
    let path = param_path(params, "path")?;
    let max_bytes = params
        .get("maxBytes")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, MAX_PREVIEW_BYTES))
        .unwrap_or(DEFAULT_PREVIEW_BYTES);
    let meta = std::fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(AgentError::invalid("preview needs a regular file"));
    }
    let size = meta.len();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if let Some((_, mime)) = IMAGE_MIME_TYPES.iter().find(|(ext, _)| *ext == extension) {
        if size as usize <= MAX_PREVIEW_BYTES {
            let bytes = std::fs::read(&path)?;
            return Ok(json!({
                "path": path.to_string_lossy(),
                "kind": "image",
                "mime": mime,
                "dataUrl": format!("data:{mime};base64,{}", base64_encode(&bytes)),
                "sizeBytes": size,
                "truncated": false,
            }));
        }
        return Ok(json!({
            "path": path.to_string_lossy(),
            "kind": "binary",
            "mime": mime,
            "sizeBytes": size,
            "truncated": true,
        }));
    }
    let mut file = std::fs::File::open(&path)?;
    let mut buf = vec![0u8; max_bytes + 1];
    let read = file.read(&mut buf)?;
    buf.truncate(read);
    let truncated = size as usize > max_bytes;
    if buf.contains(&0) {
        return Ok(json!({
            "path": path.to_string_lossy(),
            "kind": "binary",
            "sizeBytes": size,
            "truncated": truncated,
        }));
    }
    let text = String::from_utf8_lossy(&buf[..read.min(max_bytes)]).into_owned();
    Ok(json!({
        "path": path.to_string_lossy(),
        "kind": "text",
        "content": text,
        "sizeBytes": size,
        "truncated": truncated,
    }))
}

/// Replace a text file's content. The previous content is backed up first
/// and the returned undoToken restores it. Caller enforces confirm.
pub fn write(params: &Value) -> AgentResult<Value> {
    let path = param_path(params, "path")?;
    ensure_not_protected(&path, "edit")?;
    let content = params
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::invalid("content is required"))?;
    if content.len() > MAX_WRITE_BYTES {
        return Err(AgentError::invalid("content exceeds the edit size limit"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| AgentError::refused("cannot write /"))?;
    if !parent.is_dir() {
        return Err(AgentError::new(
            "not_found",
            format!("folder {} does not exist", parent.display()),
        ));
    }
    let mut backup: Option<PathBuf> = None;
    if path.exists() {
        if !path.is_file() {
            return Err(AgentError::invalid("can only edit a regular file"));
        }
        let dir = data_base()?.join(BACKUP_RELATIVE_DIR);
        std::fs::create_dir_all(&dir)?;
        let backup_path = dir.join(new_token());
        std::fs::copy(&path, &backup_path)?;
        backup = Some(backup_path);
    }
    // Write in place: keeps inode, owner and permissions.
    std::fs::write(&path, content)?;
    let token = backup.and_then(|backup_path| {
        save_undo(json!({
            "kind": "restoreFile",
            "path": path.to_string_lossy(),
            "backup": backup_path.to_string_lossy(),
        }))
        .ok()
    });
    Ok(json!({
        "ok": true,
        "message": format!("saved {}", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
        "path": path.to_string_lossy(),
        "undoToken": token,
    }))
}

// ==================== Trash + undo ====================

pub fn trash_dir() -> AgentResult<PathBuf> {
    Ok(data_base()?.join(TRASH_RELATIVE_DIR))
}

fn manifest_path() -> AgentResult<PathBuf> {
    Ok(trash_dir()?.join(TRASH_MANIFEST_FILE))
}

fn load_manifest() -> Vec<Value> {
    manifest_path()
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn save_manifest(entries: &[Value]) -> AgentResult<()> {
    let dir = trash_dir()?;
    std::fs::create_dir_all(dir.join("files"))?;
    let text = serde_json::to_string_pretty(entries).unwrap_or_else(|_| "[]".into());
    let tmp = dir.join("manifest.json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, manifest_path()?)?;
    Ok(())
}

/// Drop manifest entries whose stored file is gone (e.g. after cleanup
/// emptied the trash folder directly).
pub fn prune_manifest() {
    let entries = load_manifest();
    let kept: Vec<Value> = entries
        .into_iter()
        .filter(|e| {
            e["id"].as_str().is_some_and(|id| {
                trash_dir()
                    .map(|d| d.join("files").join(id).exists())
                    .unwrap_or(false)
            })
        })
        .collect();
    let _ = save_manifest(&kept);
}

fn trash_one(src: &Path, entries: &mut Vec<Value>) -> AgentResult<Value> {
    ensure_not_protected(src, "trash")?;
    if src.symlink_metadata().is_err() {
        return Err(AgentError::new(
            "not_found",
            format!("no such path: {}", src.display()),
        ));
    }
    let (size, _) = tree_size(src);
    let id = new_token();
    let dir = trash_dir()?;
    std::fs::create_dir_all(dir.join("files"))?;
    let dest = dir.join("files").join(&id);
    if std::fs::rename(src, &dest).is_err() {
        copy_tree(src, &dest)?;
        remove_tree(src)?;
    }
    let entry = json!({
        "id": id,
        "name": src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        "originalPath": src.to_string_lossy(),
        "trashedAtUnix": now_unix(),
        "deletedAt": iso8601_utc(now_unix()),
        "sizeBytes": size,
    });
    entries.push(entry.clone());
    Ok(entry)
}

pub fn trash(params: &Value) -> AgentResult<Value> {
    let paths = param_paths(params, "paths", "path")?;
    let mut entries = load_manifest();
    let mut trashed = Vec::new();
    for path in &paths {
        trashed.push(trash_one(path, &mut entries)?);
    }
    save_manifest(&entries)?;
    let ids: Vec<String> = trashed
        .iter()
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    let token = save_undo(json!({"kind": "trash", "ids": ids.clone()})).ok();
    Ok(json!({
        "ok": true,
        "message": format!("moved {} item(s) to trash", trashed.len()),
        "trashed": trashed,
        "trashIds": ids,
        "undoToken": token,
    }))
}

fn public_trash_entry(entry: &Value) -> Value {
    let original = entry["originalPath"].as_str().unwrap_or("");
    json!({
        "id": entry["id"],
        "name": entry["name"].as_str().map(str::to_string)
            .unwrap_or_else(|| original.rsplit('/').next().unwrap_or(original).to_string()),
        "originalPath": original,
        "sizeBytes": entry["sizeBytes"],
        "deletedAt": entry["deletedAt"].as_str().map(str::to_string)
            .or_else(|| entry["trashedAtUnix"].as_u64().map(iso8601_utc)),
    })
}

pub fn trash_list() -> AgentResult<Value> {
    let entries: Vec<Value> = load_manifest().iter().map(public_trash_entry).collect();
    let total: u64 = entries.iter().filter_map(|e| e["sizeBytes"].as_u64()).sum();
    Ok(json!({"entries": entries, "totalSizeBytes": total}))
}

fn restore_one(id: &str, entries: &mut Vec<Value>) -> AgentResult<Value> {
    let index = entries
        .iter()
        .position(|e| e["id"] == id)
        .ok_or_else(|| AgentError::new("not_found", format!("no trash entry {id}")))?;
    let entry = entries[index].clone();
    let original = normalize_path(entry["originalPath"].as_str().unwrap_or(""))?;
    ensure_destination_free(&original, false)?;
    if let Some(parent) = original.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let stored = trash_dir()?.join("files").join(id);
    if std::fs::rename(&stored, &original).is_err() {
        copy_tree(&stored, &original)?;
        remove_tree(&stored)?;
    }
    entries.remove(index);
    Ok(entry)
}

pub fn trash_restore(params: &Value) -> AgentResult<Value> {
    let ids: Vec<String> = match params.get("ids").and_then(Value::as_array) {
        Some(array) => array
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| AgentError::invalid("ids must be strings"))
            })
            .collect::<AgentResult<Vec<_>>>()?,
        None => match params.get("id").and_then(Value::as_str) {
            Some(id) => vec![id.to_string()],
            None => return Err(AgentError::invalid("ids array is required")),
        },
    };
    if ids.is_empty() {
        return Err(AgentError::invalid("ids must not be empty"));
    }
    let mut entries = load_manifest();
    let mut restored = Vec::new();
    for id in &ids {
        restored.push(restore_one(id, &mut entries)?);
    }
    save_manifest(&entries)?;
    Ok(json!({
        "ok": true,
        "message": format!("restored {} item(s)", restored.len()),
        "restored": restored,
    }))
}

/// Permanently delete everything in Harbor's trash. Caller enforces confirm.
pub fn trash_empty() -> AgentResult<Value> {
    let entries = load_manifest();
    let dir = trash_dir()?;
    let mut freed: u64 = 0;
    for entry in &entries {
        freed += entry["sizeBytes"].as_u64().unwrap_or(0);
        if let Some(id) = entry["id"].as_str() {
            let stored = dir.join("files").join(id);
            if stored.symlink_metadata().is_ok() {
                let _ = remove_tree(&stored);
            }
        }
    }
    save_manifest(&[])?;
    Ok(json!({
        "ok": true,
        "message": format!("trash emptied ({} item(s))", entries.len()),
        "freedBytes": freed,
    }))
}

/// Undo the operation a token was issued for. Legacy form: `{id}` restores
/// that trash entry, `{}` restores the most recent one.
pub fn undo(params: &Value) -> AgentResult<Value> {
    if let Some(token) = params.get("undoToken").and_then(Value::as_str) {
        let record = load_undo(token)?;
        return apply_undo(&record);
    }
    let mut entries = load_manifest();
    let id = match params.get("id").and_then(Value::as_str) {
        Some(id) => id.to_string(),
        None => entries
            .last()
            .and_then(|e| e["id"].as_str().map(str::to_string))
            .ok_or_else(|| AgentError::new("not_found", "trash is empty, nothing to undo"))?,
    };
    let restored = restore_one(&id, &mut entries)?;
    save_manifest(&entries)?;
    Ok(json!({"ok": true, "message": "restored from trash", "restored": restored}))
}

fn apply_undo(record: &Value) -> AgentResult<Value> {
    match record["kind"].as_str().unwrap_or("") {
        "trash" => {
            let ids: Vec<String> = record["ids"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            trash_restore(&json!({"ids": ids}))
        }
        "removeCreated" => {
            // Undoing a copy/mkdir/compress sends the created items to
            // trash rather than deleting them outright.
            let paths: Vec<String> = record["paths"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let existing: Vec<String> = paths
                .into_iter()
                .filter(|p| Path::new(p).symlink_metadata().is_ok())
                .collect();
            if existing.is_empty() {
                return Ok(json!({"ok": true, "message": "nothing left to undo"}));
            }
            trash(&json!({"paths": existing}))
        }
        "moveBack" => {
            let pairs = record["pairs"].as_array().cloned().unwrap_or_default();
            for pair in &pairs {
                let (Some(from), Some(to)) = (pair[0].as_str(), pair[1].as_str()) else {
                    continue;
                };
                let from = normalize_path(from)?;
                let to = normalize_path(to)?;
                ensure_destination_free(&to, false)?;
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                if std::fs::rename(&from, &to).is_err() {
                    copy_tree(&from, &to)?;
                    remove_tree(&from)?;
                }
            }
            Ok(json!({"ok": true, "message": "move undone"}))
        }
        "restoreFile" => {
            let path = normalize_path(record["path"].as_str().unwrap_or(""))?;
            let backup = PathBuf::from(record["backup"].as_str().unwrap_or(""));
            let content = std::fs::read(&backup)
                .map_err(|_| AgentError::new("not_found", "backup for undo no longer exists"))?;
            std::fs::write(&path, content)?;
            let _ = std::fs::remove_file(&backup);
            Ok(json!({"ok": true, "message": "file restored to its previous content"}))
        }
        other => Err(AgentError::invalid(format!(
            "unknown undo record kind {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Tests share the process-wide XDG_DATA_HOME; serialize those that set it.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn temp_home(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("harbor-agent-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn trash_and_undo_roundtrip() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("trash");
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        let file = home.join("note.txt");
        std::fs::write(&file, "hello").unwrap();
        let result = trash(&json!({"paths": [file.to_string_lossy()]})).unwrap();
        assert!(!file.exists());
        assert_eq!(
            result["trashed"][0]["originalPath"],
            file.to_string_lossy().as_ref()
        );
        assert_eq!(result["trashIds"].as_array().unwrap().len(), 1);
        let token = result["undoToken"].as_str().unwrap().to_string();
        undo(&json!({"undoToken": token})).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello");
        assert!(undo(&json!({})).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn trash_restore_and_empty() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("trash2");
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        let file = home.join("a.txt");
        std::fs::write(&file, "a").unwrap();
        let result = trash(&json!({"path": file.to_string_lossy()})).unwrap();
        let id = result["trashIds"][0].as_str().unwrap().to_string();
        let listed = trash_list().unwrap();
        assert_eq!(listed["entries"][0]["name"], "a.txt");
        trash_restore(&json!({"ids": [id]})).unwrap();
        assert!(file.exists());
        trash(&json!({"paths": [file.to_string_lossy()]})).unwrap();
        let emptied = trash_empty().unwrap();
        assert_eq!(emptied["ok"], true);
        assert!(trash_list().unwrap()["entries"]
            .as_array()
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn trash_refuses_protected() {
        assert!(trash(&json!({"path": "/etc/passwd"})).is_err());
        assert!(move_path(&json!({"source": "/usr/bin", "destination": "/tmp/x"})).is_err());
        assert!(rename(&json!({"path": "/etc/hosts", "newName": "x"})).is_err());
        assert!(write(&json!({"path": "/etc/hosts", "content": "x"})).is_err());
    }

    #[test]
    fn rename_rejects_path_traversal_name() {
        assert!(rename(&json!({"path": "/tmp/a", "newName": "../b"})).is_err());
        assert!(mkdir(&json!({"path": "/tmp", "name": "../b"})).is_err());
    }

    #[test]
    fn copy_move_mkdir_undo() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("ops");
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        let made = mkdir(&json!({"path": home.to_string_lossy(), "name": "sub"})).unwrap();
        assert!(home.join("sub").is_dir());
        let file = home.join("f.txt");
        std::fs::write(&file, "data").unwrap();
        let copied = copy(&json!({
            "sources": [file.to_string_lossy()],
            "destination": home.join("sub").to_string_lossy(),
        }))
        .unwrap();
        assert!(home.join("sub/f.txt").exists());
        undo(&json!({"undoToken": copied["undoToken"]})).unwrap();
        assert!(!home.join("sub/f.txt").exists());
        let moved = move_path(&json!({
            "sources": [file.to_string_lossy()],
            "destination": home.join("sub").to_string_lossy(),
        }))
        .unwrap();
        assert!(home.join("sub/f.txt").exists() && !file.exists());
        undo(&json!({"undoToken": moved["undoToken"]})).unwrap();
        assert!(file.exists());
        undo(&json!({"undoToken": made["undoToken"]})).unwrap();
        assert!(!home.join("sub").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn preview_and_write_with_undo() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("preview");
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        let file = home.join("doc.txt");
        std::fs::write(&file, "line one\nline two\n").unwrap();
        let shown = preview(&json!({"path": file.to_string_lossy(), "maxBytes": 4})).unwrap();
        assert_eq!(shown["kind"], "text");
        assert_eq!(shown["truncated"], true);
        let saved = write(&json!({"path": file.to_string_lossy(), "content": "changed"})).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed");
        undo(&json!({"undoToken": saved["undoToken"]})).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "line one\nline two\n"
        );
        let bin = home.join("x.bin");
        std::fs::write(&bin, [0u8, 1, 2]).unwrap();
        assert_eq!(
            preview(&json!({"path": bin.to_string_lossy()})).unwrap()["kind"],
            "binary"
        );
        let png = home.join("x.png");
        std::fs::write(&png, b"\x89PNG").unwrap();
        let image = preview(&json!({"path": png.to_string_lossy()})).unwrap();
        assert_eq!(image["kind"], "image");
        assert!(image["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn search_by_name_and_content() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("search");
        std::fs::write(home.join("alpha.txt"), "hello harbor world").unwrap();
        std::fs::write(home.join("beta.txt"), "nothing here").unwrap();
        let by_name =
            search(&json!({"path": home.to_string_lossy(), "query": "alpha", "mode": "name"}))
                .unwrap();
        assert_eq!(by_name["results"].as_array().unwrap().len(), 1);
        let by_content =
            search(&json!({"path": home.to_string_lossy(), "query": "HARBOR", "mode": "content"}))
                .unwrap();
        let results = by_content["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["line"], 1);
        assert!(results[0]["snippet"].as_str().unwrap().contains("harbor"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn list_hides_hidden_and_reports_parent() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("list");
        std::fs::write(home.join(".secret"), "x").unwrap();
        std::fs::write(home.join("visible.txt"), "x").unwrap();
        let shown = list(&json!({"path": home.to_string_lossy(), "showHidden": false})).unwrap();
        assert_eq!(shown["entries"].as_array().unwrap().len(), 1);
        assert_eq!(
            shown["parent"],
            home.parent().unwrap().to_string_lossy().as_ref()
        );
        assert!(shown["entries"][0]["permissions"]
            .as_str()
            .unwrap()
            .starts_with('-'));
        assert!(shown["entries"][0]["modifiedAt"]
            .as_str()
            .unwrap()
            .ends_with('Z'));
        let sizes = folder_sizes(&json!({"paths": [home.to_string_lossy()]})).unwrap();
        assert_eq!(sizes["sizes"][0]["sizeBytes"], 2);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn duplicates_found_and_verified() {
        let _guard = ENV_LOCK.lock().unwrap();
        let home = temp_home("dup");
        std::fs::write(home.join("a.bin"), b"same-content").unwrap();
        std::fs::write(home.join("b.bin"), b"same-content").unwrap();
        std::fs::write(home.join("c.bin"), b"other-content!").unwrap();
        let result = duplicates(&json!({"path": home.to_string_lossy()})).unwrap();
        let groups = result["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["paths"].as_array().unwrap().len(), 2);
        assert!(groups[0]["hash"].as_str().is_some());
        let _ = std::fs::remove_dir_all(&home);
    }
}
