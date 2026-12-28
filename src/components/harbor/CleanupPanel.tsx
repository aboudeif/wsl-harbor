import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { CompactDistroDialog } from "../CompactDistroDialog";
import { HARBOR_CONFIG } from "../../constants/harbor";
import { harborService } from "../../services/harborService";
import type { Distribution } from "../../types/distribution";
import type { CleanupScan } from "../../types/harbor";
import {
  ConfirmModal,
  ErrorLine,
  Ltr,
  MessageLine,
  Section,
  SizeBar,
  useHarborAction,
  useHarborBytes,
  type ConfirmRequest,
  type HarborPanelProps,
} from "./shared";

interface CleanupPanelProps extends HarborPanelProps {
  distribution?: Distribution;
  homeDir?: string;
}

export function CleanupPanel({ distro, distribution, unavailable, onUnavailable, homeDir }: CleanupPanelProps) {
  const { t } = useTranslation("harbor");
  const bytes = useHarborBytes();
  const { busy, error, message, setMessage, run } = useHarborAction(onUnavailable);
  const [scan, setScan] = useState<CleanupScan | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const [showCompact, setShowCompact] = useState(false);
  const disabled = unavailable || busy;

  const doScan = useCallback(async () => {
    if (unavailable) return;
    const result = await run(() =>
      harborService.cleanupScan(distro, homeDir ?? HARBOR_CONFIG.defaultPath),
    );
    if (result) {
      setScan(result);
      setSelected(new Set());
    }
  }, [distro, homeDir, run, unavailable]);

  useEffect(() => {
    void doScan();
  }, [doScan]);

  const selectedBytes = useMemo(() => {
    if (!scan) return 0;
    return scan.categories
      .flatMap((c) => c.items)
      .filter((item) => selected.has(item.path))
      .reduce((sum, item) => sum + item.sizeBytes, 0);
  }, [scan, selected]);

  const maxFolderBytes = Math.max(0, ...(scan?.largestFolders.map((f) => f.sizeBytes) ?? []));

  const previewThenClean = async () => {
    const paths = [...selected];
    const preview = await run(() => harborService.cleanupPreview(distro, paths));
    if (!preview) return;
    setConfirm({
      title: t("cleanup.previewTitle"),
      confirmLabel: t("cleanup.confirmClean"),
      danger: true,
      body: (
        <>
          <p>{t("cleanup.previewBody", { count: preview.paths.length, size: bytes(preview.sizeBytes) })}</p>
          <ul className="max-h-48 space-y-1 overflow-auto">
            {preview.paths.map((path) => (
              <li key={path}><Ltr className="break-all">{path}</Ltr></li>
            ))}
          </ul>
          {preview.warnings && preview.warnings.length > 0 && (
            <ul className="list-disc ps-5 text-theme-status-warning">
              {preview.warnings.map((warning) => (
                <li key={warning}>{warning}</li>
              ))}
            </ul>
          )}
        </>
      ),
      onConfirm: async () => {
        const ack = await run(() => harborService.cleanupApply(distro, preview.paths));
        if (ack) {
          setMessage(ack.message ?? t("done"));
          await doScan();
        }
      },
    });
  };

  return (
    <div className="space-y-4">
      <ErrorLine error={error} />
      <MessageLine message={message} />

      <Section
        title={t("cleanup.largestFolders")}
        actions={
          <Button variant="accent" size="sm" disabled={disabled} loading={busy} onClick={() => void doScan()}>
            {busy ? t("cleanup.scanning") : t("cleanup.scan")}
          </Button>
        }
      >
        {!scan || scan.largestFolders.length === 0 ? (
          <p className="text-sm text-theme-text-muted">{t("empty")}</p>
        ) : (
          <ul className="space-y-2">
            {scan.largestFolders.map((folder) => (
              <li key={folder.path} className="flex items-center gap-3">
                <Ltr className="w-72 shrink-0 truncate" >{folder.path}</Ltr>
                <SizeBar bytes={folder.sizeBytes} maxBytes={maxFolderBytes} />
                <span className="w-24 shrink-0 text-end text-sm text-theme-text-secondary">
                  {bytes(folder.sizeBytes)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section
        title={t("cleanup.categories")}
        actions={
          <Button
            variant="danger"
            size="sm"
            disabled={disabled || selected.size === 0}
            title={selected.size === 0 ? t("cleanup.nothingSelected") : undefined}
            onClick={() => void previewThenClean()}
          >
            {t("cleanup.previewSelected")} ({bytes(selectedBytes)})
          </Button>
        }
      >
        {!scan || scan.categories.length === 0 ? (
          <p className="text-sm text-theme-text-muted">{t("empty")}</p>
        ) : (
          <div className="space-y-4">
            {scan.categories.map((category) => {
              const allSelected =
                category.items.length > 0 && category.items.every((item) => selected.has(item.path));
              return (
                <div key={category.id}>
                  <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
                    <h4 className="text-sm font-medium text-theme-text-primary">
                      {t(`cleanup.category.${category.id}`)} · {bytes(category.sizeBytes)}
                    </h4>
                    <label className="flex items-center gap-2 text-xs text-theme-text-muted">
                      <input
                        type="checkbox"
                        checked={allSelected}
                        disabled={disabled || category.items.length === 0}
                        aria-label={t("cleanup.selectCategory", {
                          category: t(`cleanup.category.${category.id}`),
                        })}
                        onChange={(e) =>
                          setSelected((prev) => {
                            const next = new Set(prev);
                            for (const item of category.items) {
                              if (e.target.checked) next.add(item.path);
                              else next.delete(item.path);
                            }
                            return next;
                          })
                        }
                      />
                      {t("cleanup.selectCategory", { category: t(`cleanup.category.${category.id}`) })}
                    </label>
                  </div>
                  <ul className="space-y-1">
                    {category.items.map((item) => (
                      <li key={item.path} className="flex items-center gap-2 text-sm">
                        <input
                          type="checkbox"
                          aria-label={item.path}
                          checked={selected.has(item.path)}
                          disabled={disabled}
                          onChange={(e) =>
                            setSelected((prev) => {
                              const next = new Set(prev);
                              if (e.target.checked) next.add(item.path);
                              else next.delete(item.path);
                              return next;
                            })
                          }
                        />
                        <span className="min-w-0 flex-1 truncate">
                          {item.label ?? <Ltr>{item.path}</Ltr>}
                        </span>
                        <span className="text-theme-text-muted">{bytes(item.sizeBytes)}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              );
            })}
          </div>
        )}
      </Section>

      <div className="grid gap-4 md:grid-cols-2">
        <Section title={t("cleanup.trashSection")}>
          <p className="mb-3 text-sm text-theme-text-secondary">
            {t("cleanup.trashSize", { size: bytes(scan?.trashSizeBytes) })}
          </p>
          <Button
            variant="danger"
            size="sm"
            disabled={disabled}
            onClick={() =>
              setConfirm({
                title: t("cleanup.emptyTrash"),
                body: <p>{t("files.emptyTrashConfirm")}</p>,
                confirmLabel: t("cleanup.emptyTrash"),
                danger: true,
                onConfirm: async () => {
                  const result = await run(() => harborService.emptyTrash(distro));
                  if (result) {
                    setMessage(result.message ?? t("done"));
                    await doScan();
                  }
                },
              })
            }
          >
            {t("cleanup.emptyTrash")}
          </Button>
        </Section>

        <Section title={t("cleanup.vhdxTitle")}>
          {scan?.vhdx && (
            <p className="mb-1 text-sm text-theme-text-secondary">
              {t("cleanup.vhdxSizes", {
                file: bytes(scan.vhdx.fileSizeBytes),
                virtual: bytes(scan.vhdx.virtualSizeBytes),
              })}
            </p>
          )}
          {scan?.vhdx?.reclaimableBytes !== undefined && (
            <p className="mb-1 text-sm text-theme-text-secondary">
              {t("cleanup.vhdxReclaimable", { size: bytes(scan.vhdx.reclaimableBytes) })}
            </p>
          )}
          <p className="mb-3 text-sm text-theme-text-muted">
            {scan?.vhdx?.suggestion ?? t("cleanup.vhdxSuggestion")}
          </p>
          <Button
            variant="accent"
            size="sm"
            disabled={!distribution}
            title={!distribution ? t("noDistro") : undefined}
            onClick={() => setShowCompact(true)}
          >
            {t("cleanup.vhdxCompact")}
          </Button>
        </Section>
      </div>

      {distribution && (
        <CompactDistroDialog
          isOpen={showCompact}
          distro={distribution}
          onClose={() => setShowCompact(false)}
        />
      )}
      <ConfirmModal request={confirm} busy={busy} onClose={() => setConfirm(null)} />
    </div>
  );
}
