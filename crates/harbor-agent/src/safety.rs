//! Path safety, secret redaction, and package-name validation.

use crate::constants::{PROTECTED_PREFIXES, REDACTED, SECRET_MARKERS};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AgentError {
    pub code: &'static str,
    pub message: String,
}

impl AgentError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_params", message)
    }
    pub fn refused(message: impl Into<String>) -> Self {
        Self::new("refused", message)
    }
}

pub type AgentResult<T> = Result<T, AgentError>;

impl From<std::io::Error> for AgentError {
    fn from(e: std::io::Error) -> Self {
        let code = match e.kind() {
            std::io::ErrorKind::NotFound => "not_found",
            std::io::ErrorKind::PermissionDenied => "permission_denied",
            std::io::ErrorKind::AlreadyExists => "already_exists",
            _ => "io_error",
        };
        Self::new(code, e.to_string())
    }
}

pub fn home_dir() -> AgentResult<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| AgentError::new("no_home", "HOME is not set"))
}

/// Expand `~` / `~/...`, require an absolute path, normalize `.`/`..` lexically.
/// Does not require the path to exist and never follows symlinks.
pub fn normalize_path(raw: &str) -> AgentResult<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(AgentError::invalid("path is empty or contains NUL"));
    }
    let expanded: PathBuf = if raw == "~" {
        home_dir()?
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home_dir()?.join(rest)
    } else {
        PathBuf::from(raw)
    };
    if !expanded.is_absolute() {
        return Err(AgentError::invalid(format!("path must be absolute: {raw}")));
    }
    let mut out = PathBuf::from("/");
    for component in expanded.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
            Component::Prefix(_) => {
                return Err(AgentError::invalid(format!("unsupported path: {raw}")))
            }
        }
    }
    Ok(out)
}

/// True if `path` is a protected system location (or inside one).
/// `/` itself and direct children of `/` that are protected are covered;
/// e.g. `/home/user/file` is not, `/etc/passwd` is.
pub fn is_protected(path: &Path) -> bool {
    let p = path.to_string_lossy();
    PROTECTED_PREFIXES.iter().any(|prefix| {
        if *prefix == "/" {
            p == "/"
        } else {
            p == *prefix || p.starts_with(&format!("{prefix}/"))
        }
    })
}

/// Refuse destructive file operations on protected paths.
pub fn ensure_not_protected(path: &Path, action: &str) -> AgentResult<()> {
    if is_protected(path) {
        return Err(AgentError::refused(format!(
            "refusing to {action} protected system path {}",
            path.display()
        )));
    }
    Ok(())
}

/// True if a variable/argument name looks secret-bearing.
pub fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|m| lower.contains(m))
}

/// Redact an env value when its name looks secret-bearing.
pub fn redact_env_value(name: &str, value: &str) -> String {
    if is_secret_name(name) {
        REDACTED.to_string()
    } else {
        value.to_string()
    }
}

/// Redact `name=value` / `--name=value` / `--name value` style arguments and
/// credentials embedded in URLs (`scheme://user:pass@host`).
pub fn redact_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for token in text.split_inclusive(char::is_whitespace) {
        let trimmed = token.trim_end();
        let suffix = &token[trimmed.len()..];
        out.push_str(&redact_token(trimmed));
        out.push_str(suffix);
    }
    out
}

fn redact_token(token: &str) -> String {
    if let Some((name, _)) = token.split_once('=') {
        let bare = name.trim_start_matches('-');
        if is_secret_name(bare) {
            return format!("{name}={REDACTED}");
        }
    }
    if let Some(scheme_end) = token.find("://") {
        let rest = &token[scheme_end + 3..];
        if let Some(at) = rest.find('@') {
            if rest[..at].contains(':') {
                return format!("{}://{REDACTED}@{}", &token[..scheme_end], &rest[at + 1..]);
            }
        }
    }
    token.to_string()
}

/// Package names: conservative charset, never starting with `-` (option injection).
pub fn validate_package_name(name: &str) -> AgentResult<()> {
    let ok = !name.is_empty()
        && name.len() <= 256
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+._:-/".contains(c));
    if ok {
        Ok(())
    } else {
        Err(AgentError::invalid(format!(
            "invalid package name: {name:?}"
        )))
    }
}

/// Free-text search query passed as a single argv element; still reject a
/// leading dash so it cannot be read as an option.
pub fn validate_query(query: &str) -> AgentResult<()> {
    if query.is_empty() || query.len() > 256 || query.starts_with('-') || query.contains('\0') {
        Err(AgentError::invalid("invalid search query"))
    } else {
        Ok(())
    }
}

/// Effective UID from /proc/self/status (avoids a libc dependency).
pub fn effective_uid() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            // real, effective, saved, fs
            return rest.split_whitespace().nth(1)?.parse().ok();
        }
    }
    None
}

pub fn is_root() -> bool {
    effective_uid() == Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rejects_relative_and_nul() {
        assert!(normalize_path("etc/passwd").is_err());
        assert!(normalize_path("/etc/\0passwd").is_err());
        assert!(normalize_path("").is_err());
    }

    #[test]
    fn normalize_collapses_dotdot() {
        assert_eq!(
            normalize_path("/home/u/../u/./f").unwrap(),
            PathBuf::from("/home/u/f")
        );
        assert_eq!(normalize_path("/../../etc").unwrap(), PathBuf::from("/etc"));
    }

    #[test]
    fn protected_paths() {
        for p in [
            "/",
            "/etc",
            "/etc/passwd",
            "/usr/bin/x",
            "/var/lib/dpkg",
            "/proc/1",
        ] {
            assert!(is_protected(Path::new(p)), "{p}");
        }
        for p in [
            "/home/u/file",
            "/tmp/x",
            "/var/tmp/x",
            "/opt/app",
            "/home/etc",
        ] {
            assert!(!is_protected(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn redaction() {
        assert_eq!(redact_env_value("AWS_SECRET_ACCESS_KEY", "x"), REDACTED);
        assert_eq!(redact_env_value("MY_TOKEN", "x"), REDACTED);
        assert_eq!(redact_env_value("DB_PASSWORD", "x"), REDACTED);
        assert_eq!(redact_env_value("PATH", "/usr/bin"), "/usr/bin");
        assert_eq!(
            redact_text("--token=abc run"),
            format!("--token={REDACTED} run")
        );
        assert_eq!(
            redact_text("https://user:pass@example.com/repo"),
            format!("https://{REDACTED}@example.com/repo")
        );
        assert_eq!(redact_text("plain text"), "plain text");
    }

    #[test]
    fn package_names() {
        assert!(validate_package_name("python3.11").is_ok());
        assert!(validate_package_name("g++").is_ok());
        assert!(validate_package_name("--force").is_err());
        assert!(validate_package_name("a; rm -rf /").is_err());
        assert!(validate_package_name("a b").is_err());
        assert!(validate_package_name("").is_err());
    }
}

/// Account (user/group) names: lowercase POSIX style, no option injection.
pub fn validate_account_name(name: &str) -> AgentResult<()> {
    let ok = !name.is_empty()
        && name.len() <= crate::constants::ACCOUNT_NAME_MAX
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if ok {
        Ok(())
    } else {
        Err(AgentError::invalid(format!(
            "invalid account name {name:?}: use lowercase letters, digits, '_' or '-', starting with a letter or '_'"
        )))
    }
}

/// Format a Unix timestamp as ISO-8601 UTC (`2026-12-28T12:00:00Z`) without
/// a date/time dependency (civil-from-days algorithm).
pub fn iso8601_utc(unix_secs: u64) -> String {
    const SECONDS_PER_DAY: u64 = 86_400;
    const SECONDS_PER_HOUR: u64 = 3_600;
    const SECONDS_PER_MINUTE: u64 = 60;
    let days = (unix_secs / SECONDS_PER_DAY) as i64;
    let secs = unix_secs % SECONDS_PER_DAY;
    // Howard Hinnant's civil_from_days, epoch shifted to 0000-03-01.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!(
        "{year:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / SECONDS_PER_HOUR,
        (secs % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE,
        secs % SECONDS_PER_MINUTE
    )
}

/// Standard base64 (for image previews returned as data URLs).
pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod account_and_encoding_tests {
    use super::*;

    #[test]
    fn account_names() {
        assert!(validate_account_name("abdullah").is_ok());
        assert!(validate_account_name("dev_user-1").is_ok());
        for bad in ["", "Root", "1user", "-x", "a b", "a;rm", "a/b"] {
            assert!(validate_account_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn iso8601_known_dates() {
        assert_eq!(iso8601_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601_utc(1_767_225_600), "2026-01-01T00:00:00Z");
        assert_eq!(iso8601_utc(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn base64_known_values() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");
    }
}
