import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Input, Select } from "../ui/Input";
import {
  HARBOR_CONFIG,
  PACKAGE_MANAGERS,
  isEssentialPackage,
  type PackageManagerId,
} from "../../constants/harbor";
import { harborService } from "../../services/harborService";
import type { HarborManagerInfo, HarborPackage, PackageAction, PackagePreview, PackageSource } from "../../types/harbor";
import {
  CommandBlock,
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

type Filter = "all" | "installed" | "updates";

interface AppsPanelProps extends HarborPanelProps {
  managers?: HarborManagerInfo[];
}

export function AppsPanel({ distro, unavailable, onUnavailable, managers }: AppsPanelProps) {
  const { t } = useTranslation("harbor");
  const bytes = useHarborBytes();
  const { busy, error, message, setMessage, run } = useHarborAction(onUnavailable);
  const [manager, setManager] = useState<PackageManagerId>(PACKAGE_MANAGERS[0]);
  const [filter, setFilter] = useState<Filter>("installed");
  const [query, setQuery] = useState("");
  const [packages, setPackages] = useState<HarborPackage[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [sources, setSources] = useState<PackageSource[]>([]);
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const searchTimer = useRef<number | null>(null);

  // Default to the first manager the agent actually found in this distro.
  useEffect(() => {
    if (!managers || managers.length === 0) return;
    const current = managers.find((m) => m.id === manager);
    if (!current?.available) {
      const firstAvailable = managers.find((m) => m.available);
      if (firstAvailable) setManager(firstAvailable.id);
    }
    // Only when the manager list arrives/changes, not on every selection.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [managers]);

  const managerInfo = managers?.find((m) => m.id === manager);
  const managerUnavailable = managerInfo !== undefined && !managerInfo.available;
  const disabled = unavailable || busy || managerUnavailable;

  const load = useCallback(
    async (nextQuery: string, nextFilter: Filter, nextManager: PackageManagerId) => {
      if (unavailable) return;
      const result = await run(() =>
        nextQuery.trim()
          ? harborService.searchPackages(distro, nextManager, nextQuery.trim())
          : harborService.listPackages(distro, nextManager, {
              installedOnly: nextFilter === "installed",
              updatesOnly: nextFilter === "updates",
            }),
      );
      if (result) {
        setPackages(result.packages ?? []);
        setSelected(new Set());
      }
    },
    [distro, run, unavailable],
  );

  const loadSources = useCallback(async () => {
    if (unavailable) return;
    const result = await run(() => harborService.listSources(distro, manager));
    if (result) setSources(result.sources ?? []);
  }, [distro, manager, run, unavailable]);

  useEffect(() => {
    void load("", filter, manager);
    void loadSources();
    // Reload when distro/manager/filter change; search is debounced separately.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [distro, manager, filter, unavailable]);

  useEffect(() => () => {
    if (searchTimer.current) window.clearTimeout(searchTimer.current);
  }, []);

  const onSearchChange = (value: string) => {
    setQuery(value);
    if (searchTimer.current) window.clearTimeout(searchTimer.current);
    searchTimer.current = window.setTimeout(() => {
      void load(value, filter, manager);
    }, HARBOR_CONFIG.searchDebounceMs);
  };

  const isEssential = (pkg: HarborPackage) =>
    pkg.essential === true || isEssentialPackage(manager, pkg.name);

  const selectedPackages = useMemo(
    () => packages.filter((p) => selected.has(p.name)),
    [packages, selected],
  );
  const removableSelected = selectedPackages.filter((p) => p.installed && !isEssential(p));
  const installableSelected = selectedPackages.filter((p) => !p.installed);
  const updatableSelected = selectedPackages.filter((p) => p.installed && p.updateAvailable);

  /** Preview (dependencies + sizes) first; only the confirm button applies. */
  const previewThenConfirm = async (action: PackageAction, names: string[]) => {
    const preview = await run(() => harborService.previewPackages(distro, manager, action, names));
    if (!preview) return;
    setConfirm({
      title: t("apps.previewTitle", { action: t(`apps.${action}`) }),
      confirmLabel: t("apps.confirmApply", { action: t(`apps.${action}`) }),
      danger: action === "remove",
      body: <PreviewBody preview={preview} />,
      onConfirm: async () => {
        const ack = await run(() => harborService.applyPackages(distro, manager, action, names));
        if (ack) {
          setMessage(ack.message ?? t("done"));
          await load(query, filter, manager);
        }
      },
    });
  };

  function PreviewBody({ preview }: { preview: PackagePreview }) {
    return (
      <>
        {preview.items.length === 0 ? (
          <p>{t("apps.previewEmpty")}</p>
        ) : (
          <div className="overflow-auto">
            <table className={tableClass}>
              <thead>
                <tr>
                  <th className={thClass}>{t("apps.colName")}</th>
                  <th className={thClass}>{t("apps.colState")}</th>
                  <th className={thClass}>{t("apps.colVersion")}</th>
                  <th className={thClass}>{t("apps.colSize")}</th>
                </tr>
              </thead>
              <tbody>
                {preview.items.map((item) => (
                  <tr key={`${item.action ?? ""}-${item.name}`}>
                    <td className={tdClass}><Ltr>{item.name}</Ltr></td>
                    <td className={tdClass}>{item.action ?? ""}</td>
                    <td className={tdClass}><Ltr>{item.version ?? ""}</Ltr></td>
                    <td className={tdClass}>{bytes(item.sizeBytes)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <p>{t("apps.downloadSize", { size: bytes(preview.downloadBytes) })}</p>
        <p>{t("apps.installedDelta", { size: bytes(preview.installedBytesDelta) })}</p>
        {preview.warnings && preview.warnings.length > 0 && (
          <div>
            <p className="font-medium text-theme-status-warning">{t("warnings")}</p>
            <ul className="list-disc ps-5">
              {preview.warnings.map((warning) => (
                <li key={warning}>{warning}</li>
              ))}
            </ul>
          </div>
        )}
        {preview.command && <CommandBlock command={preview.command} />}
      </>
    );
  }

  const toggleSelected = (pkg: HarborPackage, checked: boolean) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (checked) next.add(pkg.name);
      else next.delete(pkg.name);
      return next;
    });
  };

  return (
    <div className="space-y-4">
      <ErrorLine error={error} />
      <MessageLine message={message} />
      <Section
        title={t("tabs.apps")}
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              disabled={disabled}
              title={managerUnavailable ? t("apps.managerUnavailable", { manager }) : undefined}
              onClick={async () => {
                const ack = await run(() => harborService.refreshPackages(distro, manager));
                if (ack) {
                  setMessage(ack.message ?? t("done"));
                  await load(query, filter, manager);
                }
              }}
            >
              {t("apps.refreshIndex")}
            </Button>
            <Button
              variant="accent"
              size="sm"
              disabled={disabled}
              title={managerUnavailable ? t("apps.managerUnavailable", { manager }) : undefined}
              onClick={() => void previewThenConfirm("update", [])}
            >
              {t("apps.updateAll")}
            </Button>
          </div>
        }
      >
        <div className="mb-3 grid gap-3 sm:grid-cols-3">
          <Select
            label={t("apps.manager")}
            value={manager}
            disabled={unavailable || busy}
            onChange={(e) => setManager(e.target.value as PackageManagerId)}
            options={PACKAGE_MANAGERS.map((id) => {
              const info = managers?.find((m) => m.id === id);
              return {
                value: id,
                label: info?.version ? `${id} (${info.version})` : id,
                disabled: info !== undefined && !info.available,
              };
            })}
          />
          <Select
            label={t("apps.colState")}
            value={filter}
            disabled={disabled}
            onChange={(e) => setFilter(e.target.value as Filter)}
            options={[
              { value: "all", label: t("apps.filterAll") },
              { value: "installed", label: t("apps.filterInstalled") },
              { value: "updates", label: t("apps.filterUpdates") },
            ]}
          />
          <Input
            label={t("search")}
            value={query}
            disabled={disabled}
            placeholder={t("apps.searchPlaceholder")}
            onChange={(e) => onSearchChange(e.target.value)}
          />
        </div>

        {managerUnavailable && (
          <p role="alert" className="mb-3 text-sm text-theme-status-warning">
            {t("apps.managerUnavailable", { manager })}
          </p>
        )}

        <div className="mb-3 flex flex-wrap items-center gap-2">
          <span className="text-sm text-theme-text-muted">
            {t("selectedCount", { count: selected.size })}
          </span>
          <Button variant="secondary" size="sm" disabled={disabled || installableSelected.length === 0}
            onClick={() => void previewThenConfirm("install", installableSelected.map((p) => p.name))}>
            {t("apps.bulkInstall")}
          </Button>
          <Button variant="secondary" size="sm" disabled={disabled || updatableSelected.length === 0}
            onClick={() => void previewThenConfirm("update", updatableSelected.map((p) => p.name))}>
            {t("apps.bulkUpdate")}
          </Button>
          <Button variant="danger" size="sm" disabled={disabled || removableSelected.length === 0}
            title={selectedPackages.some((p) => isEssential(p)) ? t("apps.essentialReason") : undefined}
            onClick={() => void previewThenConfirm("remove", removableSelected.map((p) => p.name))}>
            {t("apps.bulkRemove")}
          </Button>
          <Button variant="ghost" size="sm" disabled={selected.size === 0} onClick={() => setSelected(new Set())}>
            {t("clearSelection")}
          </Button>
          {busy && <span className="text-sm text-theme-text-muted">{t("apps.applying")}</span>}
        </div>

        <div className="max-h-[55vh] overflow-auto">
          <table className={tableClass}>
            <thead>
              <tr>
                <th className={thClass} aria-label={t("selectedCount", { count: selected.size })} />
                <th className={thClass}>{t("apps.colName")}</th>
                <th className={thClass}>{t("apps.colVersion")}</th>
                <th className={thClass}>{t("apps.colSize")}</th>
                <th className={thClass}>{t("apps.colSource")}</th>
                <th className={thClass}>{t("apps.colState")}</th>
                <th className={thClass} />
              </tr>
            </thead>
            <tbody>
              {packages.length === 0 && <EmptyRow colSpan={7} />}
              {packages.map((pkg) => {
                const essential = isEssential(pkg);
                return (
                  <tr key={`${pkg.manager}-${pkg.name}`}>
                    <td className={tdClass}>
                      <input
                        type="checkbox"
                        aria-label={pkg.name}
                        checked={selected.has(pkg.name)}
                        disabled={disabled}
                        onChange={(e) => toggleSelected(pkg, e.target.checked)}
                      />
                    </td>
                    <td className={tdClass}>
                      <Ltr className="text-theme-text-primary">{pkg.name}</Ltr>
                      {pkg.description && (
                        <div className="max-w-md text-xs text-theme-text-muted">{pkg.description}</div>
                      )}
                      {essential && (
                        <div className="text-xs text-theme-status-warning" title={t("apps.essentialReason")}>
                          {t("apps.essential")}
                        </div>
                      )}
                    </td>
                    <td className={tdClass}>
                      <Ltr>{pkg.installedVersion ?? pkg.availableVersion ?? ""}</Ltr>
                      {pkg.updateAvailable && pkg.availableVersion && (
                        <div className="text-xs text-theme-accent-primary">
                          {t("apps.updateAvailable", { version: pkg.availableVersion })}
                        </div>
                      )}
                    </td>
                    <td className={tdClass}>{bytes(pkg.sizeBytes)}</td>
                    <td className={tdClass}>{pkg.source ?? ""}</td>
                    <td className={tdClass}>{pkg.installed ? t("apps.installed") : t("apps.notInstalled")}</td>
                    <td className={tdClass}>
                      <div className="flex flex-wrap gap-1">
                        {!pkg.installed && (
                          <Button variant="secondary" size="sm" disabled={disabled}
                            onClick={() => void previewThenConfirm("install", [pkg.name])}>
                            {t("apps.install")}
                          </Button>
                        )}
                        {pkg.installed && pkg.updateAvailable && (
                          <Button variant="secondary" size="sm" disabled={disabled}
                            onClick={() => void previewThenConfirm("update", [pkg.name])}>
                            {t("apps.update")}
                          </Button>
                        )}
                        {pkg.installed && (
                          <Button variant="danger" size="sm" disabled={disabled || essential}
                            title={essential ? t("apps.essentialReason") : undefined}
                            onClick={() => void previewThenConfirm("remove", [pkg.name])}>
                            {t("apps.remove")}
                          </Button>
                        )}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </Section>

      <Section
        title={t("apps.sources")}
        actions={
          <Button variant="secondary" size="sm" disabled={disabled} onClick={() => void loadSources()}>
            {t("refresh")}
          </Button>
        }
      >
        {sources.length === 0 ? (
          <p className="text-sm text-theme-text-muted">{t("apps.sourcesEmpty")}</p>
        ) : (
          <ul className="space-y-2">
            {sources.map((source) => (
              <li key={source.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-theme-border-secondary/60 px-3 py-2">
                <div className="min-w-0">
                  <div className="text-sm text-theme-text-primary">{source.name}</div>
                  {source.uri && <Ltr className="break-all text-theme-text-muted">{source.uri}</Ltr>}
                  <div className="text-xs text-theme-text-muted">
                    {source.enabled ? t("apps.sourceEnabled") : t("apps.sourceDisabled")}
                    {source.kind ? ` · ${source.kind}` : ""}
                  </div>
                </div>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={disabled}
                  onClick={async () => {
                    const ack = await run(() =>
                      harborService.setSourceEnabled(distro, manager, source.id, !source.enabled),
                    );
                    if (ack) await loadSources();
                  }}
                >
                  {source.enabled ? t("apps.disableSource") : t("apps.enableSource")}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <ConfirmModal request={confirm} busy={busy} onClose={() => setConfirm(null)} />
    </div>
  );
}
