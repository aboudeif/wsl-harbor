//! Centralized constants (Technical Requirements §6: no magic numbers or
//! environment-dependent values scattered through the code).

pub const AGENT_NAME: &str = "harbor-agent";
pub const AGENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Wire protocol version. Host refuses agents whose protocol differs.
pub const PROTOCOL_VERSION: u32 = 1;

/// Max bytes for one JSON-lines request.
pub const MAX_REQUEST_BYTES: usize = 1_048_576;
/// Max bytes of captured stdout/stderr from a child process.
pub const MAX_OUTPUT_BYTES: usize = 4_194_304;
/// Default cap on list/search/process result rows.
pub const DEFAULT_LIMIT: usize = 500;
pub const MAX_LIMIT: usize = 5_000;
/// Directory-walk bounds so scans cannot run unbounded.
pub const MAX_WALK_ENTRIES: usize = 200_000;
pub const MAX_WALK_DEPTH: usize = 24;
pub const DEFAULT_SEARCH_DEPTH: usize = 12;

/// Child-process timeouts (seconds).
pub const TIMEOUT_QUERY_SECS: u64 = 120;
pub const TIMEOUT_PREVIEW_SECS: u64 = 180;
pub const TIMEOUT_MUTATE_SECS: u64 = 1_800;
pub const TIMEOUT_FILE_SECS: u64 = 600;

/// First UID considered a regular human user (most distros; Alpine uses 1000 too).
pub const HUMAN_UID_MIN: u32 = 1000;
/// UIDs below this are system accounts even if they have a login shell.
pub const NOBODY_UID: u32 = 65534;

/// Env var set when the agent re-executes itself under sudo, to stop recursion.
pub const ROOT_CHILD_ENV: &str = "HARBOR_AGENT_ROOT_CHILD";
pub const REDACTED: &str = "***redacted***";

/// Trash location relative to $XDG_DATA_HOME (or ~/.local/share).
pub const TRASH_RELATIVE_DIR: &str = "wsl-harbor/trash";
pub const TRASH_MANIFEST_FILE: &str = "manifest.json";

/// Paths that may never be trashed/moved/renamed away or cleanup-deleted,
/// even as root. Prefix match on normalized absolute paths.
pub const PROTECTED_PREFIXES: &[&str] = &[
    "/", "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/root", "/run", "/sbin",
    "/sys", "/usr", "/var/lib", "/var/log",
];

/// Package names (or prefixes ending in `*`) whose removal is always refused:
/// removing any of these can brick the distro.
pub const ESSENTIAL_PACKAGES: &[&str] = &[
    "apt",
    "apk-tools",
    "base-files",
    "bash",
    "busybox",
    "coreutils",
    "dash",
    "dnf",
    "dpkg",
    "glibc",
    "kernel*",
    "libc6",
    "linux-image*",
    "linux-libc-dev",
    "musl",
    "pacman",
    "rpm",
    "sh",
    "sudo",
    "systemd",
    "util-linux",
    "zypper",
];

/// Substrings (case-insensitive) marking an env var / argument as secret.
pub const SECRET_MARKERS: &[&str] = &[
    "key",
    "token",
    "password",
    "passwd",
    "secret",
    "credential",
    "auth",
    "private",
    "session",
    "cookie",
    "bearer",
];

/// Groups that grant sudo on common distros.
pub const SUDO_GROUPS: &[&str] = &["sudo", "wheel", "admin"];

/// Package-manager binaries in fallback detection order (os-release family wins).
pub const SYSTEM_MANAGERS: &[&str] = &["apt-get", "dnf", "pacman", "zypper", "apk"];
pub const SECONDARY_MANAGERS: &[&str] = &["snap", "flatpak"];

/// File preview / edit bounds.
pub const MAX_PREVIEW_BYTES: usize = 1_048_576;
pub const DEFAULT_PREVIEW_BYTES: usize = 262_144;
pub const MAX_WRITE_BYTES: usize = 1_048_576;
/// Content search: skip files larger than this, cap snippet length.
pub const CONTENT_SEARCH_MAX_FILE_BYTES: u64 = 1_048_576;
pub const SNIPPET_MAX_CHARS: usize = 200;
/// Image extensions the preview can return as a data URL, with MIME types.
pub const IMAGE_MIME_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
];
/// Largest-folders rows in a cleanup scan when the caller does not say.
pub const DEFAULT_LARGEST_FOLDERS: usize = 20;
/// Tail of command output returned to the frontend.
pub const OUTPUT_TAIL_CHARS: usize = 8_000;
pub const SUMMARY_TAIL_CHARS: usize = 4_000;
pub const ERROR_TAIL_CHARS: usize = 2_000;

/// Undo records relative to $XDG_DATA_HOME (or ~/.local/share).
pub const UNDO_RELATIVE_DIR: &str = "wsl-harbor/undo";
/// Backups of files replaced by files.write, same base.
pub const BACKUP_RELATIVE_DIR: &str = "wsl-harbor/backups";

/// User/group names: POSIX-ish, never starting with a dash or digit-only.
pub const ACCOUNT_NAME_MAX: usize = 32;
/// Groups that may never be deleted through Harbor.
pub const PROTECTED_GROUPS: &[&str] = &["root", "sudo", "wheel", "admin", "nogroup", "nobody"];
/// Signals monitor.processKill accepts.
pub const KILL_SIGNALS: &[&str] = &["TERM", "KILL", "INT", "HUP"];
/// Actions monitor.serviceAction accepts.
pub const SERVICE_ACTIONS: &[&str] = &["start", "stop", "restart", "enable", "disable"];
/// Diagnostics categories diagnostics.export accepts.
pub const DIAGNOSTICS_CATEGORIES: &[&str] =
    &["system", "packages", "services", "ports", "disk", "users"];
/// Archive formats files.compress accepts.
pub const ARCHIVE_FORMATS: &[&str] = &["tar.gz", "tar.xz", "zip"];

/// Bytes per kibibyte (apt Installed-Size and /proc RSS are in KiB).
pub const KIB: u64 = 1024;
/// Streaming read buffer for hashing/comparison.
pub const IO_BUFFER_BYTES: usize = 65_536;
