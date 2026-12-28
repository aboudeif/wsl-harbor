/**
 * WSL Harbor frontend configuration (Technical Requirements §6).
 *
 * Every Harbor limit, default, manager id, method name and protected-package
 * name lives here — components must not hardcode them. User-visible text lives
 * in the `harbor` i18n namespace (en + ar), never in this file.
 */

/** Tauri command that fronts the in-distro Harbor agent. */
export const HARBOR_COMMAND = "harbor_agent_request" as const;

/** Host commands for the agent lifecycle (status / install / remove). */
export const HARBOR_AGENT_COMMANDS = {
  status: "harbor_agent_status",
  install: "harbor_agent_install",
  remove: "harbor_agent_remove",
} as const;

/** Where the agent is installed inside a distro (shown in the consent prompt). */
export const HARBOR_AGENT_INSTALL_PATH = "~/.local/share/wsl-harbor/harbor-agent";

/** Error codes the host/agent use that the UI branches on. */
export const HARBOR_ERROR_CODES = {
  distroStopped: "distro_stopped",
  agentNotInstalled: "agent_not_installed",
  agentIncompatible: "agent_incompatible",
  consentRequired: "consent_required",
} as const;

/**
 * Agent method names sent as `request.method` to {@link HARBOR_COMMAND}.
 * The backend contract is:
 *   invoke("harbor_agent_request", { distro, request: { method, params } })
 * returning JSON (either the result itself or `{ ok: true, result }` /
 * `{ ok: false, error: { code?, message } }`).
 */
export const HARBOR_METHODS = {
  systemInfo: "system.info",
  packagesList: "packages.list",
  packagesSearch: "packages.search",
  packagesPreview: "packages.preview",
  packagesApply: "packages.apply",
  packagesRefresh: "packages.refresh",
  packagesSources: "packages.sources",
  packagesSourceSetEnabled: "packages.sourceSetEnabled",
  filesList: "files.list",
  filesFolderSizes: "files.folderSizes",
  filesSearch: "files.search",
  filesCopy: "files.copy",
  filesMove: "files.move",
  filesRename: "files.rename",
  filesMkdir: "files.mkdir",
  filesCompress: "files.compress",
  filesTrash: "files.trash",
  filesTrashList: "files.trashList",
  filesTrashRestore: "files.trashRestore",
  filesTrashEmpty: "files.trashEmpty",
  filesUndo: "files.undo",
  filesDuplicates: "files.duplicates",
  filesPreview: "files.preview",
  filesWrite: "files.write",
  filesImportWindows: "files.importWindows",
  filesExportWindows: "files.exportWindows",
  filesOpenExternal: "files.openExternal",
  cleanupScan: "cleanup.scan",
  cleanupPreview: "cleanup.preview",
  cleanupApply: "cleanup.apply",
  usersList: "users.list",
  usersCreate: "users.create",
  usersDelete: "users.delete",
  usersSetGroups: "users.setGroups",
  usersSetSudo: "users.setSudo",
  usersSetShell: "users.setShell",
  groupsCreate: "groups.create",
  groupsDelete: "groups.delete",
  monitorSnapshot: "monitor.snapshot",
  monitorProcessKill: "monitor.processKill",
  monitorServiceAction: "monitor.serviceAction",
  diagnosticsExport: "diagnostics.export",
} as const;

export type HarborMethod = (typeof HARBOR_METHODS)[keyof typeof HARBOR_METHODS];

/** Package managers Harbor knows how to drive, in display order. */
export const PACKAGE_MANAGERS = [
  "apt",
  "snap",
  "flatpak",
  "apk",
  "zypper",
  "pacman",
  "dnf",
] as const;

export type PackageManagerId = (typeof PACKAGE_MANAGERS)[number];

/**
 * Packages whose removal can break the distro. The UI refuses to queue them
 * for removal even if the backend forgets to flag them `essential`.
 * Names are matched exactly (case-insensitive) per manager, plus the
 * manager-agnostic list.
 */
export const ESSENTIAL_PACKAGES: Record<PackageManagerId | "any", readonly string[]> = {
  any: ["systemd", "bash", "coreutils", "sudo", "libc6", "glibc", "busybox", "util-linux"],
  apt: [
    "apt", "dpkg", "base-files", "base-passwd", "libc6", "libstdc++6",
    "init", "systemd-sysv", "udev", "login", "passwd", "dash", "grep", "sed",
    "tar", "gzip", "hostname", "debianutils", "adduser",
  ],
  snap: ["snapd", "core", "core18", "core20", "core22", "core24", "bare"],
  flatpak: ["flatpak"],
  apk: ["apk-tools", "alpine-baselayout", "musl", "busybox", "openrc"],
  zypper: ["zypper", "libzypp", "rpm", "aaa_base", "systemd", "bash"],
  pacman: ["pacman", "base", "filesystem", "linux", "systemd", "bash", "glibc"],
  dnf: ["dnf", "rpm", "systemd", "bash", "glibc", "coreutils", "setup"],
};

export function isEssentialPackage(manager: PackageManagerId, name: string): boolean {
  const lower = name.toLowerCase();
  return (
    ESSENTIAL_PACKAGES.any.some((p) => p.toLowerCase() === lower) ||
    ESSENTIAL_PACKAGES[manager].some((p) => p.toLowerCase() === lower)
  );
}

export const HARBOR_TABS = [
  "apps",
  "files",
  "cleanup",
  "users",
  "monitoring",
  "diagnostics",
] as const;

export type HarborTab = (typeof HARBOR_TABS)[number];

export const HARBOR_CONFIG = {
  /** Default tab when Harbor opens. */
  defaultTab: "apps" as HarborTab,
  /** Home directory placeholder; the agent reports the real one in system.info. */
  defaultPath: "~",
  /** Rows requested per package list/search call. */
  packagePageSize: 200,
  /** Max file-search results requested. */
  fileSearchLimit: 200,
  /** Max duplicate groups requested. */
  duplicatesLimit: 100,
  /** Largest-folders rows requested in a cleanup scan. */
  largestFoldersLimit: 30,
  /** Bytes of a text file requested for preview/edit. */
  previewMaxBytes: 256 * 1024,
  /** Debounce for search inputs. */
  searchDebounceMs: 350,
  /** Archive formats offered for compression. */
  archiveFormats: ["tar.gz", "tar.xz", "zip"] as const,
  /** Signals offered when ending a process (SIGTERM first — the polite one). */
  killSignals: ["TERM", "KILL"] as const,
  /** Shells offered when creating a user / changing a shell. */
  shells: ["/bin/bash", "/bin/sh", "/bin/zsh", "/bin/fish", "/usr/sbin/nologin"] as const,
  /** Diagnostics categories the user may include (all non-sensitive). */
  diagnosticsCategories: [
    "system",
    "packages",
    "services",
    "ports",
    "disk",
    "users",
  ] as const,
  /** Filename for the downloaded diagnostics report. */
  diagnosticsFilename: "wsl-harbor-diagnostics.json",
} as const;

export type ArchiveFormat = (typeof HARBOR_CONFIG.archiveFormats)[number];
export type DiagnosticsCategory = (typeof HARBOR_CONFIG.diagnosticsCategories)[number];

/**
 * Object keys that must never leave the machine in a diagnostics export.
 * Matching is case-insensitive and substring-based, applied recursively as a
 * second line of defence on top of whatever the agent already excluded.
 */
export const DIAGNOSTICS_SENSITIVE_KEY_PARTS = [
  "password",
  "passwd",
  "secret",
  "token",
  "apikey",
  "api_key",
  "privatekey",
  "private_key",
  "credential",
  "authorization",
  "cookie",
  "session",
  "envvalue",
  "env_value",
  "environmentvalue",
] as const;

/** Equivalent-command templates shown before user/group changes run. */
export const USER_COMMAND_TEMPLATES = {
  create: "sudo useradd -m -s {shell} {name}",
  createWithGroups: "sudo useradd -m -s {shell} -G {groups} {name}",
  delete: "sudo userdel {name}",
  deleteWithHome: "sudo userdel -r {name}",
  setGroups: "sudo usermod -G {groups} {name}",
  grantSudo: "sudo usermod -aG sudo {name}",
  revokeSudo: "sudo gpasswd -d {name} sudo",
  setShell: "sudo usermod -s {shell} {name}",
  groupCreate: "sudo groupadd {name}",
  groupDelete: "sudo groupdel {name}",
} as const;

export function fillTemplate(template: string, values: Record<string, string>): string {
  return Object.entries(values).reduce(
    (acc, [key, value]) => acc.split(`{${key}}`).join(value),
    template,
  );
}

/**
 * Mutating methods: the service attaches `confirm: true`. Every call site
 * is behind an explicit user action (confirm dialog, prompt submit, or a
 * direct action button); the agent refuses these methods without the flag.
 */
export const HARBOR_CONFIRM_METHODS: ReadonlySet<HarborMethod> = new Set([
  HARBOR_METHODS.packagesApply,
  HARBOR_METHODS.packagesRefresh,
  HARBOR_METHODS.packagesSourceSetEnabled,
  HARBOR_METHODS.cleanupApply,
  HARBOR_METHODS.usersCreate,
  HARBOR_METHODS.usersDelete,
  HARBOR_METHODS.usersSetGroups,
  HARBOR_METHODS.usersSetSudo,
  HARBOR_METHODS.usersSetShell,
  HARBOR_METHODS.groupsCreate,
  HARBOR_METHODS.groupsDelete,
  HARBOR_METHODS.monitorProcessKill,
  HARBOR_METHODS.monitorServiceAction,
  HARBOR_METHODS.filesTrashEmpty,
  HARBOR_METHODS.filesWrite,
]);

/** Methods that always run as root (with the user's confirm dialog as consent). */
export const HARBOR_ROOT_METHODS: ReadonlySet<HarborMethod> = new Set([
  HARBOR_METHODS.usersCreate,
  HARBOR_METHODS.usersDelete,
  HARBOR_METHODS.usersSetGroups,
  HARBOR_METHODS.usersSetSudo,
  HARBOR_METHODS.usersSetShell,
  HARBOR_METHODS.groupsCreate,
  HARBOR_METHODS.groupsDelete,
  HARBOR_METHODS.monitorServiceAction,
]);

/** Package mutations that need root unless the manager is per-user. */
export const HARBOR_PACKAGE_ROOT_METHODS: ReadonlySet<HarborMethod> = new Set([
  HARBOR_METHODS.packagesApply,
  HARBOR_METHODS.packagesRefresh,
  HARBOR_METHODS.packagesSourceSetEnabled,
]);

/** Managers that operate per-user and never need root. */
export const PER_USER_MANAGERS: ReadonlySet<PackageManagerId> = new Set([
  "snap",
  "flatpak",
]);

/** Cleanup roots that need root to clean. */
export const HARBOR_ROOT_CLEANUP_PREFIXES = ["/var/log", "/var/cache"] as const;
