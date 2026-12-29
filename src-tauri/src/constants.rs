//! Application constants for WSL Harbor.
//!
//! Centralizes all hardcoded values for easier maintenance (Technical
//! Requirements §6). Default settings live in resources/default-settings.json
//! and are embedded at compile time; see settings.rs.

// ==================== Application Metadata ====================

/// Display name (window title, tray tooltip, installer).
pub const PRODUCT_NAME: &str = "WSL Harbor";
/// Internal application identifier used for config directories.
pub const APP_NAME: &str = "wsl-harbor";
/// Tauri bundle identifier (mirrored in tauri.conf.json).
pub const APP_IDENTIFIER: &str = "com.aboudeif.wsl-harbor";
/// Log file base name.
pub const LOG_FILE_NAME: &str = "wsl-harbor";

// ==================== Configuration File Names ====================

/// Settings configuration file
pub const CONFIG_FILE_SETTINGS: &str = "settings.json";

/// Custom actions configuration file
pub const CONFIG_FILE_ACTIONS: &str = "custom-actions.json";

// ==================== Harbor Agent ====================

/// Agent protocol version this host speaks. Mismatched agents are refused
/// with `agent_incompatible` and must be updated via harbor_agent_install.
pub const HARBOR_AGENT_PROTOCOL: u64 = 1;
/// Agent version bundled with this release.
pub const HARBOR_AGENT_VERSION: &str = "1.0.3";
/// Where the agent lives inside a distro, relative to the user's $HOME.
/// Expanded by a fixed in-distro shell snippet; never interpolated with
/// user input.
pub const HARBOR_AGENT_RELATIVE_PATH: &str = ".local/share/wsl-harbor/harbor-agent";
/// Bundled agent binaries (static musl) in src-tauri/resources/.
pub const HARBOR_AGENT_RESOURCE_X86_64: &str = "harbor-agent-x86_64-musl";
pub const HARBOR_AGENT_RESOURCE_AARCH64: &str = "harbor-agent-aarch64-musl";
/// Max bytes of one agent request the host will forward.
pub const HARBOR_MAX_REQUEST_BYTES: usize = 1_048_576;
/// Host-side timeouts (seconds) waiting for one agent response.
pub const HARBOR_TIMEOUT_DEFAULT_SECS: u64 = 180;
pub const HARBOR_TIMEOUT_FILE_SECS: u64 = 660;
pub const HARBOR_TIMEOUT_MUTATE_SECS: u64 = 1_860;
/// Methods that may legitimately run for a long time.
pub const HARBOR_MUTATE_METHODS: &[&str] = &[
    "apps.install",
    "apps.remove",
    "apps.update",
    "packages.apply",
    "packages.refresh",
];
pub const HARBOR_FILE_METHODS: &[&str] = &[
    "files.copy",
    "files.move",
    "files.compress",
    "files.duplicates",
    "files.folderSizes",
    "files.importWindows",
    "files.exportWindows",
    "cleanup.scan",
    "cleanup.apply",
];
/// Methods for which the host may launch the agent as root (`wsl -u root`)
/// when the request carries confirmRoot:true. Anything else never runs as
/// root, whatever the request claims.
pub const HARBOR_ROOT_METHODS: &[&str] = &[
    "apps.install",
    "apps.remove",
    "apps.update",
    "packages.apply",
    "packages.refresh",
    "packages.sourceSetEnabled",
    "users.create",
    "users.delete",
    "users.setGroups",
    "users.setSudo",
    "users.setShell",
    "groups.create",
    "groups.delete",
    "monitor.serviceAction",
    "cleanup.apply",
];
/// Method prefixes the host will forward to the agent; anything else is
/// refused before a process is spawned.
pub const HARBOR_METHOD_PREFIXES: &[&str] = &[
    "ping",
    "version",
    "system.",
    "packages.",
    "apps.",
    "files.",
    "cleanup.",
    "users.",
    "groups.",
    "monitor.",
    "diagnostics",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_name_is_valid() {
        assert!(!APP_NAME.is_empty());
        assert!(!APP_NAME.contains(' '));
        assert!(APP_NAME
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }

    #[test]
    fn test_config_files_have_json_extension() {
        assert!(CONFIG_FILE_SETTINGS.ends_with(".json"));
        assert!(CONFIG_FILE_ACTIONS.ends_with(".json"));
    }

    #[test]
    fn test_identifier_matches_rebrand() {
        assert_eq!(APP_IDENTIFIER, "com.aboudeif.wsl-harbor");
        assert_eq!(PRODUCT_NAME, "WSL Harbor");
    }
}
