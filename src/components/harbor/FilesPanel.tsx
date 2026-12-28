import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Button } from "../ui/Button";
import { Input, Select, TextArea } from "../ui/Input";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "../ui/Modal";
import { HARBOR_CONFIG, type ArchiveFormat } from "../../constants/harbor";
import { harborService } from "../../services/harborService";
import type {
  DuplicateGroup,
  FilePreview,
  FileSearchResult,
  HarborFileEntry,
  TrashEntry,
} from "../../types/harbor";
import {
  ConfirmModal,
  EmptyRow,
  ErrorLine,
  Ltr,
  MessageLine,
  Section,
  tableClass,
  tdClass,
  thClass,
  useHarborAction,
  useHarborBytes,
  type ConfirmRequest,
  type HarborPanelProps,
} from "./shared";

type SortKey = "name" | "size" | "modified";
type PromptKind = "copy" | "move" | "rename" | "mkdir" | "compress" | "exportWindows";

interface FilesPanelProps extends HarborPanelProps {
  homeDir?: string;
}

export function FilesPanel({ distro, unavailable, onUnavailable, homeDir }: FilesPanelProps) {
  const { t } = useTranslation("harbor");
  const bytes = useHarborBytes();
  const { busy, error, message, setMessage, run } = useHarborAction(onUnavailable);
  const [path, setPath] = useState(homeDir ?? HARBOR_CONFIG.defaultPath);
  const [pathInput, setPathInput] = useState(path);
  const [parent, setParent] = useState<string | null>(null);
  const [entries, setEntries] = useState<HarborFileEntry[]>([]);
  const [folderSizes, setFolderSizes] = useState<Record<string, number>>({});
  const [measuring, setMeasuring] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  const [sortKey, setSortKey] = useState<SortKey>("name");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [searchQuery, setSearchQuery] = useState("");
  const [searchMode, setSearchMode] = useState<"name" | "content">("name");
  const [searchResults, setSearchResults] = useState<FileSearchResult[] | null>(null);
  const [undoToken, setUndoToken] = useState<string | null>(null);
  const [trash, setTrash] = useState<TrashEntry[] | null>(null);
  const [duplicates, setDuplicates] = useState<DuplicateGroup[] | null>(null);
  const [preview, setPreview] = useState<FilePreview | null>(null);
  const [editorContent, setEditorContent] = useState("");
  const [editing, setEditing] = useState(false);
  const [prompt, setPrompt] = useState<PromptKind | null>(null);
  const [promptValue, setPromptValue] = useState("");
  const [archiveFormat, setArchiveFormat] = useState<ArchiveFormat>(HARBOR_CONFIG.archiveFormats[0]);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const loadSeq = useRef(0);

  const disabled = unavailable || busy;
  const selectedPaths = useMemo(() => [...selected], [selected]);
  const singleSelected = selectedPaths.length === 1 ? selectedPaths[0] : null;

  const load = useCallback(
    async (nextPath: string, nextShowHidden = showHidden) => {
      if (unavailable) return;
      const seq = ++loadSeq.current;
      const result = await run(() => harborService.listFiles(distro, nextPath, nextShowHidden));
      if (!result || seq !== loadSeq.current) return;
      setPath(result.path);
      setPathInput(result.path);
      setParent(result.parent ?? null);
      setEntries(result.entries ?? []);
      setSelected(new Set());
      setSearchResults(null);
      setFolderSizes({});
      // Folder sizes are measured in the background; the list is usable now.
      const dirs = (result.entries ?? []).filter((e) => e.kind === "directory").map((e) => e.path);
      if (dirs.length > 0) {
        setMeasuring(true);
        harborService
          .folderSizes(distro, dirs)
          .then((sizes) => {
            if (seq !== loadSeq.current) return;
            setFolderSizes(Object.fromEntries((sizes.sizes ?? []).map((s) => [s.path, s.sizeBytes])));
          })
          .catch(() => undefined)
          .finally(() => {
            if (seq === loadSeq.current) setMeasuring(false);
          });
      }
    },
    [distro, run, showHidden, unavailable],
  );

  useEffect(() => {
    void load(homeDir ?? HARBOR_CONFIG.defaultPath, false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [distro, unavailable]);

  // Drag & drop from Windows Explorer arrives through the Tauri webview.
  useEffect(() => {
    if (unavailable) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    Promise.resolve()
      .then(() =>
        getCurrentWebview().onDragDropEvent(async (event) => {
          const payload = event.payload;
          if (payload.type !== "drop" || payload.paths.length === 0) return;
          const droppedPaths = payload.paths;
          setMessage(t("files.dropped", { count: droppedPaths.length }));
          const result = await run(() =>
            harborService.importFromWindows(distro, droppedPaths, path),
          );
          if (result) {
            if (result.undoToken) setUndoToken(result.undoToken);
            await load(path);
          }
        }),
      )
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => undefined); // Plain browser: no OS drag-drop, hint text explains.
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [distro, load, path, run, setMessage, t, unavailable]);

  const sortedEntries = useMemo(() => {
    const sizeOf = (e: HarborFileEntry) => folderSizes[e.path] ?? e.sizeBytes ?? 0;
    return [...entries].sort((a, b) => {
      if (a.kind === "directory" && b.kind !== "directory") return -1;
      if (b.kind === "directory" && a.kind !== "directory") return 1;
      if (sortKey === "size") return sizeOf(b) - sizeOf(a);
      if (sortKey === "modified") return (b.modifiedAt ?? "").localeCompare(a.modifiedAt ?? "");
      return a.name.localeCompare(b.name);
    });
  }, [entries, folderSizes, sortKey]);

  const afterOperation = async (result: { undoToken?: string; message?: string } | undefined) => {
    if (!result) return;
    setUndoToken(result.undoToken ?? null);
    setMessage(result.message ?? t("done"));
    await load(path);
  };

  const doSearch = async () => {
    if (!searchQuery.trim()) return;
    const result = await run(() =>
      harborService.searchFiles(distro, path, searchQuery.trim(), searchMode, showHidden),
    );
    if (result) setSearchResults(result.results ?? []);
  };

  const openPreview = async (entryPath: string) => {
    const result = await run(() => harborService.previewFile(distro, entryPath));
    if (result) {
      setPreview(result);
      setEditorContent(result.content ?? "");
      setEditing(false);
    }
  };

  const submitPrompt = async () => {
    const value = promptValue.trim();
    if (!prompt || !value) return;
    setPrompt(null);
    if (prompt === "copy") await afterOperation(await run(() => harborService.copyFiles(distro, selectedPaths, value)));
    else if (prompt === "move") await afterOperation(await run(() => harborService.moveFiles(distro, selectedPaths, value)));
    else if (prompt === "rename" && singleSelected)
      await afterOperation(await run(() => harborService.renameFile(distro, singleSelected, value)));
    else if (prompt === "mkdir") await afterOperation(await run(() => harborService.mkdir(distro, path, value)));
    else if (prompt === "compress")
      await afterOperation(await run(() => harborService.compressFiles(distro, selectedPaths, value, archiveFormat)));
    else if (prompt === "exportWindows")
      await afterOperation(await run(() => harborService.exportToWindows(distro, selectedPaths, value)));
    setPromptValue("");
  };

  const promptTitleKeys: Record<PromptKind, string> = {
    copy: "files.copyTo",
    move: "files.moveTo",
    rename: "files.rename",
    mkdir: "files.newFolder",
    compress: "files.compress",
    exportWindows: "files.exportWindows",
  };
  const promptTitle = prompt ? t(promptTitleKeys[prompt]) : "";
  const promptLabel =
    prompt === "rename"
      ? t("files.renameTo")
      : prompt === "mkdir"
        ? t("files.newFolderName")
        : prompt === "exportWindows"
          ? t("files.windowsDestination")
          : t("files.destination");

  return (
    <div className="space-y-4">
      <ErrorLine error={error} />
      <MessageLine message={message} />
      {undoToken && (
        <div className="flex items-center gap-3 rounded-lg border border-theme-border-secondary bg-theme-bg-secondary px-3 py-2 text-sm text-theme-text-secondary">
          <span>{t("files.undoAvailable")}</span>
          <Button
            variant="secondary"
            size="sm"
            disabled={disabled}
            onClick={async () => {
              const result = await run(() => harborService.undo(distro, undoToken));
              if (result) {
                setUndoToken(null);
                setMessage(result.message ?? t("done"));
                await load(path);
              }
            }}
          >
            {t("files.undo")}
          </Button>
        </div>
      )}

      <Section title={t("tabs.files")}>
        <div className="mb-3 flex flex-wrap items-end gap-2">
          <div className="min-w-64 flex-1">
            <Input
              label={t("files.path")}
              value={pathInput}
              disabled={disabled}
              dir="ltr"
              onChange={(e) => setPathInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void load(pathInput);
              }}
            />
          </div>
          <Button variant="secondary" size="sm" disabled={disabled} onClick={() => void load(pathInput)}>
            {t("files.go")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || !parent} onClick={() => parent && void load(parent)}>
            {t("files.up")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled}
            onClick={() => void load(homeDir ?? HARBOR_CONFIG.defaultPath)}>
            {t("files.home")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled} onClick={() => void load(path)}>
            {t("refresh")}
          </Button>
          <label className="flex items-center gap-2 pb-2 text-sm text-theme-text-secondary">
            <input
              type="checkbox"
              checked={showHidden}
              disabled={disabled}
              onChange={(e) => {
                setShowHidden(e.target.checked);
                void load(path, e.target.checked);
              }}
            />
            {t("files.showHidden")}
          </label>
          <div className="w-40">
            <Select
              label={t("files.sortBy")}
              value={sortKey}
              disabled={unavailable}
              onChange={(e) => setSortKey(e.target.value as SortKey)}
              options={[
                { value: "name", label: t("files.sortName") },
                { value: "size", label: t("files.sortSize") },
                { value: "modified", label: t("files.sortModified") },
              ]}
            />
          </div>
        </div>

        <div className="mb-3 flex flex-wrap items-end gap-2">
          <div className="min-w-56 flex-1">
            <Input
              label={t("search")}
              value={searchQuery}
              disabled={disabled}
              placeholder={t("files.searchPlaceholder")}
              onChange={(e) => setSearchQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void doSearch();
              }}
            />
          </div>
          <div className="w-40">
            <Select
              label={t("search")}
              value={searchMode}
              disabled={disabled}
              onChange={(e) => setSearchMode(e.target.value as "name" | "content")}
              options={[
                { value: "name", label: t("files.searchByName") },
                { value: "content", label: t("files.searchByContent") },
              ]}
            />
          </div>
          <Button variant="accent" size="sm" disabled={disabled || !searchQuery.trim()} onClick={() => void doSearch()}>
            {t("search")}
          </Button>
          {searchResults && (
            <Button variant="ghost" size="sm" onClick={() => setSearchResults(null)}>
              {t("files.clearSearch")}
            </Button>
          )}
        </div>

        <div className="mb-3 flex flex-wrap items-center gap-2">
          <span className="text-sm text-theme-text-muted">{t("selectedCount", { count: selected.size })}</span>
          <Button variant="secondary" size="sm" disabled={disabled} onClick={() => { setPrompt("mkdir"); setPromptValue(""); }}>
            {t("files.newFolder")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || !singleSelected}
            onClick={() => { setPrompt("rename"); setPromptValue(singleSelected?.split("/").pop() ?? ""); }}>
            {t("files.rename")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || selected.size === 0}
            onClick={() => { setPrompt("copy"); setPromptValue(path); }}>
            {t("files.copyTo")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || selected.size === 0}
            onClick={() => { setPrompt("move"); setPromptValue(path); }}>
            {t("files.moveTo")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || selected.size === 0}
            onClick={() => { setPrompt("compress"); setPromptValue(path); }}>
            {t("files.compress")}
          </Button>
          <Button variant="danger" size="sm" disabled={disabled || selected.size === 0}
            onClick={async () => afterOperation(await run(() => harborService.trashFiles(distro, selectedPaths)))}>
            {t("files.trash")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || !singleSelected}
            onClick={() => singleSelected && void openPreview(singleSelected)}>
            {t("preview")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled}
            onClick={async () => {
              const result = await run(() => harborService.openExternal(distro, singleSelected ?? path, "vscode"));
              if (result) setMessage(result.message ?? t("done"));
            }}>
            {t("files.openVscode")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled}
            onClick={async () => {
              const result = await run(() => harborService.openExternal(distro, path, "terminal"));
              if (result) setMessage(result.message ?? t("done"));
            }}>
            {t("files.openTerminal")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled}
            onClick={async () => {
              const result = await run(() => harborService.openExternal(distro, path, "explorer"));
              if (result) setMessage(result.message ?? t("done"));
            }}>
            {t("files.openExplorer")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || selected.size === 0}
            onClick={() => { setPrompt("exportWindows"); setPromptValue(""); }}>
            {t("files.exportWindows")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled}
            onClick={async () => {
              const result = await run(() => harborService.findDuplicates(distro, path));
              if (result) setDuplicates(result.groups ?? []);
            }}>
            {t("files.duplicates")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled}
            onClick={async () => {
              const result = await run(() => harborService.listTrash(distro));
              if (result) setTrash(result.entries ?? []);
            }}>
            {t("files.trashTitle")}
          </Button>
        </div>

        <p className="mb-2 text-xs text-theme-text-muted">{t("files.dropHint")}</p>
        {measuring && <p className="mb-2 text-xs text-theme-text-muted">{t("files.computingSizes")}</p>}

        {searchResults ? (
          <>
            <h4 className="mb-2 text-sm font-medium text-theme-text-primary">{t("files.searchResults")}</h4>
            <div className="max-h-[50vh] overflow-auto">
              <table className={tableClass}>
                <thead>
                  <tr>
                    <th className={thClass}>{t("files.colName")}</th>
                    <th className={thClass}>{t("files.colSize")}</th>
                    <th className={thClass}>{t("preview")}</th>
                  </tr>
                </thead>
                <tbody>
                  {searchResults.length === 0 && <EmptyRow colSpan={3} />}
                  {searchResults.map((result, index) => (
                    <tr key={`${result.path}-${result.line ?? index}`}>
                      <td className={tdClass}>
                        <button type="button" className="text-start text-theme-accent-primary hover:underline"
                          disabled={disabled}
                          onClick={() => (result.kind === "directory" ? void load(result.path) : void openPreview(result.path))}>
                          <Ltr>{result.path}</Ltr>
                        </button>
                        {result.snippet && (
                          <div className="mt-1 max-w-xl truncate text-xs text-theme-text-muted">
                            {result.line !== undefined && `${t("files.line", { line: result.line })}: `}
                            <Ltr>{result.snippet}</Ltr>
                          </div>
                        )}
                      </td>
                      <td className={tdClass}>{bytes(result.sizeBytes)}</td>
                      <td className={tdClass}>{result.kind === "directory" ? t("files.folder") : ""}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </>
        ) : (
          <div className="max-h-[55vh] overflow-auto">
            <table className={tableClass}>
              <thead>
                <tr>
                  <th className={thClass} />
                  <th className={thClass}>{t("files.colName")}</th>
                  <th className={thClass}>{t("files.colSize")}</th>
                  <th className={thClass}>{t("files.colModified")}</th>
                  <th className={thClass}>{t("files.colPermissions")}</th>
                </tr>
              </thead>
              <tbody>
                {sortedEntries.length === 0 && <EmptyRow colSpan={5} />}
                {sortedEntries.map((entry) => (
                  <tr
                    key={entry.path}
                    draggable={!disabled}
                    onDragStart={(e) => e.dataTransfer.setData("text/harbor-path", entry.path)}
                    onDragOver={(e) => {
                      if (entry.kind === "directory") e.preventDefault();
                    }}
                    onDrop={async (e) => {
                      e.preventDefault();
                      const dragged = e.dataTransfer.getData("text/harbor-path");
                      if (!dragged || entry.kind !== "directory" || dragged === entry.path) return;
                      await afterOperation(
                        await run(() => harborService.moveFiles(distro, [dragged], entry.path)),
                      );
                    }}
                  >
                    <td className={tdClass}>
                      <input
                        type="checkbox"
                        aria-label={entry.name}
                        checked={selected.has(entry.path)}
                        disabled={disabled}
                        onChange={(e) =>
                          setSelected((prev) => {
                            const next = new Set(prev);
                            if (e.target.checked) next.add(entry.path);
                            else next.delete(entry.path);
                            return next;
                          })
                        }
                      />
                    </td>
                    <td className={tdClass}>
                      <button
                        type="button"
                        disabled={disabled}
                        className="text-start hover:underline disabled:no-underline"
                        onClick={() => (entry.kind === "directory" ? void load(entry.path) : void openPreview(entry.path))}
                      >
                        <span aria-hidden="true">{entry.kind === "directory" ? "📁 " : "📄 "}</span>
                        <Ltr className="text-theme-text-primary">{entry.name}</Ltr>
                      </button>
                    </td>
                    <td className={tdClass}>
                      {entry.kind === "directory"
                        ? folderSizes[entry.path] !== undefined
                          ? bytes(folderSizes[entry.path])
                          : measuring
                            ? "…"
                            : bytes(entry.sizeBytes)
                        : bytes(entry.sizeBytes)}
                    </td>
                    <td className={tdClass}><Ltr>{entry.modifiedAt ?? ""}</Ltr></td>
                    <td className={tdClass}><Ltr>{entry.permissions ?? ""}</Ltr></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Section>

      {duplicates && (
        <Section
          title={t("files.duplicatesTitle")}
          actions={<Button variant="ghost" size="sm" onClick={() => setDuplicates(null)}>{t("close")}</Button>}
        >
          {duplicates.length === 0 ? (
            <p className="text-sm text-theme-text-muted">{t("files.duplicatesEmpty")}</p>
          ) : (
            <ul className="space-y-3">
              {duplicates.map((group, index) => (
                <li key={group.hash ?? index} className="rounded-lg border border-theme-border-secondary/60 p-3">
                  <div className="mb-1 text-sm text-theme-text-primary">
                    {t("files.duplicatesEach", { size: bytes(group.sizeBytes) })}
                  </div>
                  <ul className="space-y-1">
                    {group.paths.map((dupPath) => (
                      <li key={dupPath} className="flex flex-wrap items-center justify-between gap-2">
                        <Ltr className="break-all">{dupPath}</Ltr>
                        <Button variant="danger" size="sm" disabled={disabled}
                          onClick={async () => {
                            await afterOperation(await run(() => harborService.trashFiles(distro, [dupPath])));
                            const result = await run(() => harborService.findDuplicates(distro, path));
                            if (result) setDuplicates(result.groups ?? []);
                          }}>
                          {t("files.trash")}
                        </Button>
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ul>
          )}
        </Section>
      )}

      {trash && (
        <Section
          title={t("files.trashTitle")}
          actions={
            <div className="flex gap-2">
              <Button variant="danger" size="sm" disabled={disabled || trash.length === 0}
                onClick={() =>
                  setConfirm({
                    title: t("files.emptyTrash"),
                    body: <p>{t("files.emptyTrashConfirm")}</p>,
                    confirmLabel: t("files.emptyTrash"),
                    danger: true,
                    onConfirm: async () => {
                      const result = await run(() => harborService.emptyTrash(distro));
                      if (result) {
                        setTrash([]);
                        setMessage(result.message ?? t("done"));
                      }
                    },
                  })
                }>
                {t("files.emptyTrash")}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setTrash(null)}>{t("close")}</Button>
            </div>
          }
        >
          {trash.length === 0 ? (
            <p className="text-sm text-theme-text-muted">{t("files.trashEmpty")}</p>
          ) : (
            <ul className="space-y-2">
              {trash.map((entry) => (
                <li key={entry.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-theme-border-secondary/60 px-3 py-2">
                  <div className="min-w-0">
                    <div className="text-sm text-theme-text-primary">{entry.name}</div>
                    <Ltr className="break-all text-theme-text-muted">{entry.originalPath}</Ltr>
                    <div className="text-xs text-theme-text-muted">{bytes(entry.sizeBytes)}</div>
                  </div>
                  <Button variant="secondary" size="sm" disabled={disabled}
                    onClick={async () => {
                      const result = await run(() => harborService.restoreTrash(distro, [entry.id]));
                      if (result) {
                        setMessage(result.message ?? t("done"));
                        const refreshed = await run(() => harborService.listTrash(distro));
                        if (refreshed) setTrash(refreshed.entries ?? []);
                        await load(path);
                      }
                    }}>
                    {t("files.restore")}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Section>
      )}

      {/* Destination / name prompt */}
      <Modal isOpen={prompt !== null} onClose={() => setPrompt(null)}>
        <ModalHeader title={promptTitle} onClose={() => setPrompt(null)} />
        <ModalBody>
          <div className="space-y-3">
            <Input label={promptLabel} value={promptValue} dir="ltr" autoFocus
              onChange={(e) => setPromptValue(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void submitPrompt();
              }} />
            {prompt === "compress" && (
              <Select
                label={t("files.archiveFormat")}
                value={archiveFormat}
                onChange={(e) => setArchiveFormat(e.target.value as ArchiveFormat)}
                options={HARBOR_CONFIG.archiveFormats.map((format) => ({ value: format, label: format }))}
              />
            )}
          </div>
        </ModalBody>
        <ModalFooter>
          <Button variant="secondary" size="sm" onClick={() => setPrompt(null)}>{t("cancel")}</Button>
          <Button variant="primary" size="sm" disabled={!promptValue.trim() || busy} loading={busy}
            onClick={() => void submitPrompt()}>
            {t("confirm")}
          </Button>
        </ModalFooter>
      </Modal>

      {/* Preview / editor */}
      <Modal isOpen={preview !== null} onClose={() => setPreview(null)} size="xl">
        <ModalHeader title={t("files.previewTitle")} subtitle={preview?.path} onClose={() => setPreview(null)} />
        <ModalBody>
          {preview?.truncated && (
            <p className="mb-2 text-sm text-theme-status-warning">{t("files.truncated")}</p>
          )}
          {preview?.kind === "image" && preview.dataUrl ? (
            <img src={preview.dataUrl} alt={preview.path} className="max-h-[60vh] max-w-full rounded-lg" />
          ) : preview?.kind === "text" ? (
            editing ? (
              <TextArea label={t("files.edit")} value={editorContent} rows={18} dir="ltr"
                onChange={(e) => setEditorContent(e.target.value)} />
            ) : (
              <pre dir="ltr" className="max-h-[60vh] overflow-auto rounded-lg bg-theme-bg-primary p-3 text-start font-mono text-xs text-theme-text-primary">
                {preview.content ?? ""}
              </pre>
            )
          ) : (
            <p className="text-sm text-theme-text-muted">{t("files.binaryPreview")}</p>
          )}
        </ModalBody>
        <ModalFooter>
          {preview?.kind === "text" && !editing && (
            <Button variant="secondary" size="sm" disabled={disabled || preview.truncated}
              title={preview.truncated ? t("files.truncated") : undefined}
              onClick={() => setEditing(true)}>
              {t("files.edit")}
            </Button>
          )}
          {editing && preview && (
            <Button variant="primary" size="sm" disabled={disabled} loading={busy}
              onClick={async () => {
                const result = await run(() => harborService.writeFile(distro, preview.path, editorContent));
                if (result) {
                  setEditing(false);
                  setPreview({ ...preview, content: editorContent });
                  setMessage(result.message ?? t("done"));
                }
              }}>
              {t("save")}
            </Button>
          )}
          <Button variant="secondary" size="sm" onClick={() => setPreview(null)}>{t("close")}</Button>
        </ModalFooter>
      </Modal>

      <ConfirmModal request={confirm} busy={busy} onClose={() => setConfirm(null)} />
    </div>
  );
}
