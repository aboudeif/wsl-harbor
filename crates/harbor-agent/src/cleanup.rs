//! Cleanup: scan first (preview list), apply only allowlisted paths.

use crate::files::{tree_size, walk};
use crate::safety::{home_dir, normalize_path, AgentError, AgentResult};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Roots whose *contents* may be deleted by cleanup.apply.
/// Anything outside this allowlist is refused, even as root.
fn allowed_roots() -> Vec<(PathBuf, &'static str)> {
    let mut roots = Vec::new();
    if let Ok(home) = home_dir() {
        roots.push((home.join(".cache"), "cache"));
        roots.push((home.join(".local/share/Trash"), "trash"));
        roots.push((home.join(".local/share/wsl-harbor/trash/files"), "trash"));
    }
    roots.push((PathBuf::from("/tmp"), "temp"));
    roots.push((PathBuf::from("/var/tmp"), "temp"));
    roots.push((PathBuf::from("/var/cache"), "cache"));
    roots
}

/// Log files under /var/log may be truncated/removed only as root.
const LOG_ROOT: &str = "/var/log";

fn category_for(path: &Path) -> Option<&'static str> {
    for (root, category) in allowed_roots() {
        if path == root || path.starts_with(&root) {
            return Some(category);
        }
    }
    if path.starts_with(LOG_ROOT) {
        return Some("logs");
    }
    None
}

pub fn scan(params: &Value) -> AgentResult<Value> {
    // Largest top-level directories under the requested folder (home default).
    let root = match params.get("path").and_then(Value::as_str) {
        Some(raw) => normalize_path(raw)?,
        None => home_dir()?,
    };
    let mut largest: Vec<Value> = Vec::new();
    if let Ok(read) = std::fs::read_dir(&root) {
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() && !path.is_symlink() {
                let (bytes, files) = tree_size(&path);
                largest.push(json!({
                    "path": path.to_string_lossy(), "sizeBytes": bytes, "fileCount": files,
                }));
            }
        }
    }
    largest.sort_by(|a, b| b["sizeBytes"].as_u64().cmp(&a["sizeBytes"].as_u64()));
    let top = params
        .get("largestFoldersLimit")
        .or_else(|| params.get("limit"))
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, crate::constants::MAX_LIMIT))
        .unwrap_or(crate::constants::DEFAULT_LARGEST_FOLDERS);
    largest.truncate(top);

    // Reclaimable candidates grouped into frontend categories
    // (preview only; nothing is deleted here).
    let mut candidate_paths: Vec<(PathBuf, &'static str)> = allowed_roots();
    candidate_paths.push((PathBuf::from(LOG_ROOT), "logs"));
    let mut by_category: std::collections::BTreeMap<&'static str, Vec<Value>> =
        std::collections::BTreeMap::new();
    let mut trash_size: u64 = 0;
    for (path, category) in candidate_paths {
        if path.exists() {
            let (bytes, files) = tree_size(&path);
            if bytes > 0 {
                if category == "trash" {
                    trash_size += bytes;
                }
                by_category.entry(category).or_default().push(json!({
                    "path": path.to_string_lossy(),
                    "label": path.to_string_lossy(),
                    "sizeBytes": bytes,
                    "fileCount": files,
                    "requiresRoot": category == "logs" || path.starts_with("/var/cache"),
                }));
            }
        }
    }
    let categories: Vec<Value> = by_category
        .into_iter()
        .map(|(id, items)| {
            let size: u64 = items.iter().filter_map(|i| i["sizeBytes"].as_u64()).sum();
            json!({"id": id, "sizeBytes": size, "items": items})
        })
        .collect();
    let total: u64 = categories
        .iter()
        .filter_map(|c| c["sizeBytes"].as_u64())
        .sum();
    Ok(json!({
        "largestFolders": largest,
        "categories": categories,
        "trashSizeBytes": trash_size,
        "totalReclaimableBytes": total,
        // vhdx sizes are added by the Windows host, which owns the disk file.
        "note": "preview only; call cleanup.preview, then cleanup.apply with confirm:true",
    }))
}

/// Preview exactly what cleanup.apply would delete for the chosen paths.
pub fn preview(params: &Value) -> AgentResult<Value> {
    let paths = params
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| AgentError::invalid("paths array is required"))?;
    if paths.is_empty() {
        return Err(AgentError::invalid("paths must not be empty"));
    }
    let mut accepted: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut size: u64 = 0;
    for raw in paths {
        let raw = raw
            .as_str()
            .ok_or_else(|| AgentError::invalid("paths must be strings"))?;
        let path = normalize_path(raw)?;
        match category_for(&path) {
            Some(category) => {
                if category == "logs" || path.starts_with("/var/cache") {
                    warnings.push(format!(
                        "{} needs administrator (root) permission to clean",
                        path.display()
                    ));
                }
                size += tree_size(&path).0;
                accepted.push(path.to_string_lossy().into_owned());
            }
            None => warnings.push(format!(
                "{} is not a cleanup location (cache/logs/temp/trash only) and will be refused",
                path.display()
            )),
        }
    }
    Ok(json!({"paths": accepted, "sizeBytes": size, "warnings": warnings}))
}

/// Delete the contents of allowlisted paths chosen from the scan preview.
/// The root directory itself is kept. Refuses anything off the allowlist.
pub fn apply(params: &Value) -> AgentResult<Value> {
    let paths = params
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| AgentError::invalid("paths array is required (from cleanup.scan)"))?;
    if paths.is_empty() {
        return Err(AgentError::invalid("paths must not be empty"));
    }
    let mut results = Vec::new();
    let mut freed: u64 = 0;
    for raw in paths {
        let raw = raw
            .as_str()
            .ok_or_else(|| AgentError::invalid("paths must be strings"))?;
        let path = normalize_path(raw)?;
        let category = category_for(&path).ok_or_else(|| {
            AgentError::refused(format!(
                "{} is not a cleanup-allowlisted location (cache/logs/temp/trash only)",
                path.display()
            ))
        })?;
        if category == "logs" && !crate::safety::is_root() {
            return Err(AgentError::new(
                "root_required",
                "cleaning /var/log requires root (confirmRoot:true)",
            ));
        }
        let (before, _) = tree_size(&path);
        let mut removed = 0usize;
        let mut errors = Vec::new();
        if path.is_dir() {
            // Delete contents, keep the directory.
            let children: Vec<PathBuf> = std::fs::read_dir(&path)
                .map(|r| r.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            for child in children {
                // Never follow into other users' /tmp entries we cannot own:
                // remove_tree fails with permission errors, which we report.
                match crate::files::remove_tree(&child) {
                    Ok(()) => removed += 1,
                    Err(e) => errors.push(format!("{}: {}", child.display(), e.message)),
                }
            }
        } else if path.exists() {
            match crate::files::remove_tree(&path) {
                Ok(()) => removed += 1,
                Err(e) => errors.push(e.message),
            }
        }
        let (after, _) = tree_size(&path);
        let gained = before.saturating_sub(after);
        freed += gained;
        results.push(json!({
            "path": path.to_string_lossy(), "category": category,
            "removedEntries": removed, "freedBytes": gained, "errors": errors,
        }));
    }
    crate::files::prune_manifest();
    Ok(json!({
        "ok": true,
        "message": format!("cleanup freed {freed} bytes"),
        "freedBytes": freed,
        "results": results,
    }))
}

/// Used by scan tests / walk import sanity.
#[allow(dead_code)]
fn _walk_marker(root: &Path) -> usize {
    walk(root, 1, &mut |_, _| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_refuses_non_allowlisted() {
        let err = apply(&json!({"paths": ["/home/user/documents"]})).unwrap_err();
        assert_eq!(err.code, "refused");
        assert!(apply(&json!({"paths": ["/etc"]})).is_err());
        assert!(apply(&json!({"paths": []})).is_err());
    }

    #[test]
    fn preview_warns_on_non_allowlisted() {
        let result = preview(&json!({"paths": ["/etc", "/tmp"]})).unwrap();
        assert_eq!(result["paths"].as_array().unwrap().len(), 1);
        assert_eq!(result["warnings"].as_array().unwrap().len(), 1);
        assert!(preview(&json!({"paths": []})).is_err());
    }

    #[test]
    fn category_allowlist() {
        assert_eq!(category_for(Path::new("/tmp")), Some("temp"));
        assert_eq!(category_for(Path::new("/var/tmp/x")), Some("temp"));
        assert_eq!(category_for(Path::new("/var/log/syslog")), Some("logs"));
        assert_eq!(category_for(Path::new("/home/u/Documents")), None);
        assert_eq!(category_for(Path::new("/etc/passwd")), None);
    }
}
