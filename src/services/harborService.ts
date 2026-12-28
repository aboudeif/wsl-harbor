/**
 * Harbor service — the only place the frontend talks to the Harbor agent.
 *
 * Contract: invoke("harbor_agent_request", {
 *   distro, allowStart, request: { method, params, confirm?, confirmRoot? }
 * }) returning the agent envelope { ok, result | error }.
 *
 * Consent model (enforced again by host and agent):
 * - Installing/updating the agent needs the user's explicit consent in the
 *   Harbor page prompt; `installAgent` is only called from that prompt.
 * - A stopped distro is never started implicitly. `allowStart` stays false
 *   until the user agrees in the stopped-distro prompt, then is remembered
 *   for the session per distro.
 * - Mutating methods carry `confirm: true`; root methods also carry
 *   `confirmRoot: true`. Every mutating call site sits behind an explicit
 *   user action (confirm dialog, prompt submit, direct action button).
 */
import { invoke } from "@tauri-apps/api/core";
import {
  DIAGNOSTICS_SENSITIVE_KEY_PARTS,
  HARBOR_AGENT_COMMANDS,
  HARBOR_COMMAND,
  HARBOR_CONFIG,
  HARBOR_CONFIRM_METHODS,
  HARBOR_ERROR_CODES,
  HARBOR_METHODS,
  HARBOR_PACKAGE_ROOT_METHODS,
  HARBOR_ROOT_CLEANUP_PREFIXES,
  HARBOR_ROOT_METHODS,
  PER_USER_MANAGERS,
  type ArchiveFormat,
  type DiagnosticsCategory,
  type HarborMethod,
  type PackageManagerId,
} from "../constants/harbor";
import type {
  CleanupPreview,
  CleanupScan,
  DuplicateGroup,
  FileListResult,
  FileOperationResult,
  FilePreview,
  FileSearchResult,
  FolderSize,
  HarborAck,
  HarborAgentStatus,
  HarborSystemInfo,
  MonitorSnapshot,
  PackageAction,
  PackageListResult,
  PackagePreview,
  PackageSource,
  ServiceAction,
  TrashEntry,
  UsersResult,
} from "../types/harbor";
import { debug, info } from "../utils/logger";

export class HarborUnavailableError extends Error {
  readonly code = "harbor_unavailable";
  constructor(message: string) {
    super(message);
    this.name = "HarborUnavailableError";
  }
}

export class HarborAgentError extends Error {
  readonly code?: string;
  constructor(message: string, code?: string) {
    super(message);
    this.name = "HarborAgentError";
    this.code = code;
  }
}

/** Distros the user agreed to start for Harbor this session. */
const allowStartByDistro = new Map<string, boolean>();

export function setHarborAllowStart(distro: string, allow: boolean): void {
  allowStartByDistro.set(distro, allow);
}

export function harborAllowStart(distro: string): boolean {
  return allowStartByDistro.get(distro) ?? false;
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

/** Host errors are JSON strings: {"code":"distro_stopped","message":"..."}. */
export function parseHarborError(error: unknown): { code?: string; message: string } {
  const text = errorText(error);
  try {
    const parsed = JSON.parse(text) as { code?: unknown; message?: unknown };
    if (parsed && typeof parsed === "object" && typeof parsed.message === "string") {
      return {
        code: typeof parsed.code === "string" ? parsed.code : undefined,
        message: parsed.message,
      };
    }
  } catch {
    // Not JSON: fall through to the raw text.
  }
  return { message: text };
}

const UNAVAILABLE_CODES: ReadonlySet<string> = new Set([
  HARBOR_ERROR_CODES.agentNotInstalled,
  HARBOR_ERROR_CODES.agentIncompatible,
]);

export function isHarborUnavailable(error: unknown): boolean {
  if (error instanceof HarborUnavailableError) return true;
  const { code, message } = parseHarborError(error);
  if (code && UNAVAILABLE_CODES.has(code)) return true;
  if (error instanceof HarborAgentError && error.code && UNAVAILABLE_CODES.has(error.code)) {
    return true;
  }
  const text = message.toLowerCase();
  return (
    text.includes("unknown command") ||
    text.includes("command harbor_agent") ||
    text.includes("__tauri__")
  );
}

export function harborErrorCode(error: unknown): string | undefined {
  if (error instanceof HarborAgentError) return error.code;
  return parseHarborError(error).code;
}

/** Unwrap `{ ok, result | error }` envelopes; pass plain results through. */
export function unwrapHarborResult<T>(raw: unknown): T {
  if (raw && typeof raw === "object" && "ok" in raw) {
    const envelope = raw as { ok: unknown; result?: unknown; error?: unknown };
    if (envelope.ok === true) return envelope.result as T;
    if (envelope.ok === false) {
      const err = envelope.error as { code?: string; message?: string } | string | undefined;
      if (typeof err === "string") throw new HarborAgentError(err);
      throw new HarborAgentError(err?.message ?? "Harbor agent error", err?.code);
    }
  }
  return raw as T;
}

/** Does this call need root (and therefore the user's confirmRoot consent)? */
export function harborNeedsRoot(
  method: HarborMethod,
  params: Record<string, unknown>,
): boolean {
  if (HARBOR_ROOT_METHODS.has(method)) return true;
  if (HARBOR_PACKAGE_ROOT_METHODS.has(method)) {
    const manager = params.manager as PackageManagerId | undefined;
    return manager === undefined || !PER_USER_MANAGERS.has(manager);
  }
  if (method === HARBOR_METHODS.cleanupApply) {
    const paths = params.paths;
    return (
      Array.isArray(paths) &&
      paths.some(
        (path) =>
          typeof path === "string" &&
          HARBOR_ROOT_CLEANUP_PREFIXES.some((prefix) => path.startsWith(prefix)),
      )
    );
  }
  return false;
}

async function invokeHarbor<T>(command: string, args: Record<string, unknown>): Promise<T> {
  let raw: unknown;
  try {
    raw = await invoke(command, args);
  } catch (error) {
    const { code, message } = parseHarborError(error);
    if (isHarborUnavailable(error)) {
      throw new HarborUnavailableError(message);
    }
    throw new HarborAgentError(message, code);
  }
  return unwrapHarborResult<T>(raw);
}

async function request<T>(
  distro: string,
  method: HarborMethod,
  params: Record<string, unknown> = {},
): Promise<T> {
  debug(`[harborService] ${method} on ${distro}`);
  const body: Record<string, unknown> = { method, params };
  if (HARBOR_CONFIRM_METHODS.has(method)) body.confirm = true;
  if (harborNeedsRoot(method, params)) body.confirmRoot = true;
  return invokeHarbor<T>(HARBOR_COMMAND, {
    distro,
    allowStart: harborAllowStart(distro),
    request: body,
  });
}

export const harborService = {
  /** Agent presence/version for a distro. Throws distro_stopped (code) when
   * the distro is stopped and the user has not consented to starting it. */
  agentStatus(distro: string): Promise<HarborAgentStatus> {
    return invokeHarbor<HarborAgentStatus>(HARBOR_AGENT_COMMANDS.status, {
      distro,
      allowStart: harborAllowStart(distro),
    });
  },

  /** Install/update the agent. Only call after the user's consent prompt. */
  installAgent(distro: string): Promise<HarborAgentStatus> {
    info(`[harborService] installing harbor-agent in ${distro} (user consented)`);
    return invokeHarbor<HarborAgentStatus>(HARBOR_AGENT_COMMANDS.install, {
      distro,
      consent: true,
      allowStart: harborAllowStart(distro),
    });
  },

  /** Remove the agent. Only call after explicit user consent. */
  removeAgent(distro: string): Promise<HarborAgentStatus> {
    return invokeHarbor<HarborAgentStatus>(HARBOR_AGENT_COMMANDS.remove, {
      distro,
      consent: true,
      allowStart: harborAllowStart(distro),
    });
  },

  systemInfo(distro: string): Promise<HarborSystemInfo> {
    return request(distro, HARBOR_METHODS.systemInfo);
  },

  // ---- Apps ----
  listPackages(
    distro: string,
    manager: PackageManagerId,
    opts: { installedOnly?: boolean; updatesOnly?: boolean } = {},
  ): Promise<PackageListResult> {
    return request(distro, HARBOR_METHODS.packagesList, {
      manager,
      installedOnly: opts.installedOnly ?? false,
      updatesOnly: opts.updatesOnly ?? false,
      limit: HARBOR_CONFIG.packagePageSize,
      offset: 0,
    });
  },

  searchPackages(
    distro: string,
    manager: PackageManagerId,
    query: string,
  ): Promise<PackageListResult> {
    return request(distro, HARBOR_METHODS.packagesSearch, {
      manager,
      query,
      limit: HARBOR_CONFIG.packagePageSize,
      offset: 0,
    });
  },

  /** Dependency/size preview. Empty `names` with action "update" = update all. */
  previewPackages(
    distro: string,
    manager: PackageManagerId,
    action: PackageAction,
    names: string[],
  ): Promise<PackagePreview> {
    return request(distro, HARBOR_METHODS.packagesPreview, { manager, action, names });
  },

  applyPackages(
    distro: string,
    manager: PackageManagerId,
    action: PackageAction,
    names: string[],
  ): Promise<HarborAck> {
    info(`[harborService] packages ${action} (${manager}): ${names.join(", ") || "all"}`);
    return request(distro, HARBOR_METHODS.packagesApply, { manager, action, names });
  },

  refreshPackages(distro: string, manager: PackageManagerId): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.packagesRefresh, { manager });
  },

  listSources(
    distro: string,
    manager: PackageManagerId,
  ): Promise<{ sources: PackageSource[] }> {
    return request(distro, HARBOR_METHODS.packagesSources, { manager });
  },

  setSourceEnabled(
    distro: string,
    manager: PackageManagerId,
    sourceId: string,
    enabled: boolean,
  ): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.packagesSourceSetEnabled, {
      manager,
      sourceId,
      enabled,
    });
  },

  // ---- Files ----
  listFiles(distro: string, path: string, showHidden: boolean): Promise<FileListResult> {
    return request(distro, HARBOR_METHODS.filesList, { path, showHidden });
  },

  folderSizes(distro: string, paths: string[]): Promise<{ sizes: FolderSize[] }> {
    return request(distro, HARBOR_METHODS.filesFolderSizes, { paths });
  },

  searchFiles(
    distro: string,
    path: string,
    query: string,
    mode: "name" | "content",
    showHidden: boolean,
  ): Promise<{ results: FileSearchResult[] }> {
    return request(distro, HARBOR_METHODS.filesSearch, {
      path,
      query,
      mode,
      showHidden,
      limit: HARBOR_CONFIG.fileSearchLimit,
    });
  },

  copyFiles(distro: string, sources: string[], destination: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesCopy, { sources, destination });
  },

  moveFiles(distro: string, sources: string[], destination: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesMove, { sources, destination });
  },

  renameFile(distro: string, path: string, newName: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesRename, { path, newName });
  },

  mkdir(distro: string, path: string, name: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesMkdir, { path, name });
  },

  compressFiles(
    distro: string,
    sources: string[],
    destination: string,
    format: ArchiveFormat,
  ): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesCompress, { sources, destination, format });
  },

  trashFiles(distro: string, paths: string[]): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesTrash, { paths });
  },

  listTrash(distro: string): Promise<{ entries: TrashEntry[] }> {
    return request(distro, HARBOR_METHODS.filesTrashList);
  },

  restoreTrash(distro: string, ids: string[]): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesTrashRestore, { ids });
  },

  emptyTrash(distro: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesTrashEmpty);
  },

  undo(distro: string, undoToken: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesUndo, { undoToken });
  },

  findDuplicates(distro: string, path: string): Promise<{ groups: DuplicateGroup[] }> {
    return request(distro, HARBOR_METHODS.filesDuplicates, {
      path,
      limit: HARBOR_CONFIG.duplicatesLimit,
    });
  },

  previewFile(distro: string, path: string): Promise<FilePreview> {
    return request(distro, HARBOR_METHODS.filesPreview, {
      path,
      maxBytes: HARBOR_CONFIG.previewMaxBytes,
    });
  },

  writeFile(distro: string, path: string, content: string): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesWrite, { path, content });
  },

  /** Copy files dropped from Windows Explorer into the distro. */
  importFromWindows(
    distro: string,
    windowsPaths: string[],
    destination: string,
  ): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesImportWindows, { windowsPaths, destination });
  },

  /** Copy distro files out to a Windows folder (e.g. C:\\Users\\me\\Downloads). */
  exportToWindows(
    distro: string,
    paths: string[],
    windowsDestination: string,
  ): Promise<FileOperationResult> {
    return request(distro, HARBOR_METHODS.filesExportWindows, { paths, windowsDestination });
  },

  openExternal(
    distro: string,
    path: string,
    app: "vscode" | "terminal" | "explorer",
  ): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.filesOpenExternal, { path, app });
  },

  // ---- Cleanup ----
  cleanupScan(distro: string, path: string): Promise<CleanupScan> {
    return request(distro, HARBOR_METHODS.cleanupScan, {
      path,
      largestFoldersLimit: HARBOR_CONFIG.largestFoldersLimit,
    });
  },

  cleanupPreview(distro: string, paths: string[]): Promise<CleanupPreview> {
    return request(distro, HARBOR_METHODS.cleanupPreview, { paths });
  },

  cleanupApply(distro: string, paths: string[]): Promise<HarborAck> {
    info(`[harborService] cleanup apply: ${paths.length} path(s)`);
    return request(distro, HARBOR_METHODS.cleanupApply, { paths });
  },

  // ---- Users & groups ----
  listUsers(distro: string): Promise<UsersResult> {
    return request(distro, HARBOR_METHODS.usersList);
  },

  createUser(
    distro: string,
    input: { name: string; shell: string; groups: string[]; sudo: boolean },
  ): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.usersCreate, { ...input });
  },

  deleteUser(distro: string, name: string, removeHome: boolean): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.usersDelete, { name, removeHome });
  },

  setUserGroups(distro: string, name: string, groups: string[]): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.usersSetGroups, { name, groups });
  },

  setUserSudo(distro: string, name: string, enabled: boolean): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.usersSetSudo, { name, enabled });
  },

  setUserShell(distro: string, name: string, shell: string): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.usersSetShell, { name, shell });
  },

  createGroup(distro: string, name: string): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.groupsCreate, { name });
  },

  deleteGroup(distro: string, name: string): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.groupsDelete, { name });
  },

  // ---- Monitoring ----
  monitorSnapshot(distro: string): Promise<MonitorSnapshot> {
    return request(distro, HARBOR_METHODS.monitorSnapshot);
  },

  killProcess(distro: string, pid: number, signal: string): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.monitorProcessKill, { pid, signal });
  },

  serviceAction(distro: string, name: string, action: ServiceAction): Promise<HarborAck> {
    return request(distro, HARBOR_METHODS.monitorServiceAction, { name, action });
  },

  // ---- Diagnostics ----
  /**
   * Ask the agent for a diagnostics report. The agent must exclude sensitive
   * data; the frontend additionally runs {@link sanitizeDiagnostics} before
   * anything is shown or downloaded.
   */
  exportDiagnostics(
    distro: string,
    include: DiagnosticsCategory[],
  ): Promise<{ report: unknown; generatedAt?: string }> {
    return request(distro, HARBOR_METHODS.diagnosticsExport, { include });
  },
};

/**
 * Recursively strip anything that looks sensitive from a diagnostics payload:
 * keys containing password/secret/token/… are dropped, environment values are
 * masked, and home-directory usernames in paths are replaced with `<user>`.
 */
export function sanitizeDiagnostics(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sanitizeDiagnostics);
  if (typeof value === "string") {
    return value.replace(/(\/home\/)[^/\s"']+/g, "$1<user>");
  }
  if (value && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const [key, val] of Object.entries(value as Record<string, unknown>)) {
      const lower = key.toLowerCase();
      if (DIAGNOSTICS_SENSITIVE_KEY_PARTS.some((part) => lower.includes(part))) continue;
      // Environment entries: keep the variable name, never its value.
      if ((lower === "env" || lower === "environment") && Array.isArray(val)) {
        out[key] = val.map((entry) => {
          if (entry && typeof entry === "object" && "name" in entry) {
            return { name: (entry as { name: unknown }).name, value: "<redacted>" };
          }
          return "<redacted>";
        });
        continue;
      }
      out[key] = sanitizeDiagnostics(val);
    }
    return out;
  }
  return value;
}

/** Human-readable byte size; `unknownLabel` comes from i18n at the call site. */
export function formatHarborBytes(bytes: number | undefined, unknownLabel: string): string {
  if (bytes === undefined || bytes === null || Number.isNaN(bytes)) return unknownLabel;
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(Math.abs(bytes)) / Math.log(1024)), units.length - 1);
  const value = Math.abs(bytes) / Math.pow(1024, i);
  const sign = bytes < 0 ? "-" : "";
  return `${sign}${value.toFixed(i > 1 ? 1 : 0)} ${units[i]}`;
}
