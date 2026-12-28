/**
 * WSL Harbor agent contract types.
 *
 * All Harbor data flows through one Tauri command:
 *   invoke("harbor_agent_request", { distro, request: { method, params } })
 * The agent answers JSON: either the result object directly, or an envelope
 * `{ ok: true, result }` / `{ ok: false, error: { code?, message } }`.
 * Field names below are the contract the frontend sends/expects; unknown
 * extra fields from the agent are ignored.
 */
import type { PackageManagerId } from "../constants/harbor";

export type { PackageManagerId };

/** harbor_agent_status / install / remove result from the host. */
export interface HarborAgentStatus {
  distro: string;
  installed: boolean;
  state?: string;
  wslVersion?: number;
  limitations?: string[];
  agentVersion?: string;
  protocol?: number;
  compatible?: boolean;
  updateAvailable?: boolean;
  expectedAgentVersion?: string;
  path?: string;
}

export interface HarborManagerInfo {
  id: PackageManagerId;
  available: boolean;
  version?: string;
}

export interface HarborSystemInfo {
  distro?: string;
  osName?: string;
  osVersion?: string;
  kernel?: string;
  homeDir?: string;
  currentUser?: string;
  managers?: HarborManagerInfo[];
  /** Feature flags the agent supports, e.g. { trash: true, duplicates: true }. */
  features?: Record<string, boolean>;
}

// ==================== Apps / packages ====================

export type PackageAction = "install" | "remove" | "update";

export interface HarborPackage {
  name: string;
  manager: PackageManagerId;
  description?: string;
  installed: boolean;
  installedVersion?: string;
  availableVersion?: string;
  updateAvailable?: boolean;
  sizeBytes?: number;
  /** Backend-flagged essential package (removal is blocked in the UI). */
  essential?: boolean;
  source?: string;
}

export interface PackageListResult {
  packages: HarborPackage[];
  total?: number;
}

export interface PackagePreviewItem {
  name: string;
  version?: string;
  sizeBytes?: number;
  /** What will happen to this item: install / remove / update / dependency… */
  action?: string;
}

export interface PackagePreview {
  manager: PackageManagerId;
  action: PackageAction;
  /** Requested names (empty for "update everything"). */
  names: string[];
  items: PackagePreviewItem[];
  downloadBytes?: number;
  /** Signed change in installed size. */
  installedBytesDelta?: number;
  warnings?: string[];
  /** Equivalent shell command, when the agent provides one. */
  command?: string;
}

export interface PackageSource {
  id: string;
  name: string;
  uri?: string;
  kind?: string;
  enabled: boolean;
}

// ==================== Files ====================

export type HarborFileKind = "file" | "directory" | "symlink" | "other";

export interface HarborFileEntry {
  name: string;
  path: string;
  kind: HarborFileKind;
  sizeBytes?: number;
  modifiedAt?: string;
  hidden?: boolean;
  permissions?: string;
  owner?: string;
}

export interface FileListResult {
  path: string;
  parent?: string | null;
  entries: HarborFileEntry[];
}

export interface FolderSize {
  path: string;
  sizeBytes: number;
}

export interface FileSearchResult {
  path: string;
  name: string;
  kind: HarborFileKind;
  sizeBytes?: number;
  /** Matching line for content search. */
  snippet?: string;
  line?: number;
}

export interface TrashEntry {
  id: string;
  name: string;
  originalPath: string;
  sizeBytes?: number;
  deletedAt?: string;
}

export interface DuplicateGroup {
  sizeBytes: number;
  hash?: string;
  paths: string[];
}

export interface FilePreview {
  path: string;
  kind: "text" | "image" | "binary";
  content?: string;
  /** data: URL for images, when the agent provides one. */
  dataUrl?: string;
  mime?: string;
  sizeBytes?: number;
  truncated?: boolean;
}

/** Result of a mutating file operation; undoToken enables the Undo button. */
export interface FileOperationResult {
  ok?: boolean;
  message?: string;
  undoToken?: string;
  trashIds?: string[];
}

// ==================== Cleanup ====================

export type CleanupCategoryId = "cache" | "logs" | "temp" | "trash" | "other";

export interface CleanupItem {
  path: string;
  label?: string;
  sizeBytes: number;
}

export interface CleanupCategory {
  id: CleanupCategoryId;
  sizeBytes: number;
  items: CleanupItem[];
}

export interface CleanupScan {
  largestFolders: FolderSize[];
  categories: CleanupCategory[];
  trashSizeBytes?: number;
  vhdx?: {
    fileSizeBytes?: number;
    virtualSizeBytes?: number;
    reclaimableBytes?: number;
    /** Agent's plain-language suggestion, if any. */
    suggestion?: string;
  };
}

export interface CleanupPreview {
  paths: string[];
  sizeBytes: number;
  warnings?: string[];
}

// ==================== Users & groups ====================

export interface HarborUser {
  name: string;
  uid?: number;
  shell?: string;
  home?: string;
  groups: string[];
  isSudo: boolean;
  system?: boolean;
}

export interface HarborGroup {
  name: string;
  gid?: number;
  members: string[];
}

export interface UsersResult {
  users: HarborUser[];
  groups: HarborGroup[];
}

// ==================== Monitoring ====================

export interface HarborProcess {
  pid: number;
  name: string;
  user?: string;
  cpuPercent?: number;
  memoryBytes?: number;
  command?: string;
}

export interface HarborService {
  name: string;
  state: string;
  enabled?: boolean;
  description?: string;
}

export interface HarborPort {
  protocol: string;
  address: string;
  port: number;
  process?: string;
  pid?: number;
}

export interface HarborStartupEntry {
  name: string;
  command?: string;
  source?: string;
  enabled?: boolean;
}

export interface HarborCronEntry {
  schedule: string;
  command: string;
  user?: string;
  source?: string;
}

export interface HarborEnvEntry {
  name: string;
  value: string;
  source?: string;
}

export interface MonitorSnapshot {
  processes: HarborProcess[];
  services: HarborService[];
  ports: HarborPort[];
  startup: HarborStartupEntry[];
  cron: HarborCronEntry[];
  env: HarborEnvEntry[];
}

export type ServiceAction = "start" | "stop" | "restart" | "enable" | "disable";

/** Generic acknowledgement from a mutating agent call. */
export interface HarborAck {
  ok?: boolean;
  message?: string;
  output?: string;
  command?: string;
  undoToken?: string;
}
