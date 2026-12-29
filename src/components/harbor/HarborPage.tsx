import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Select } from "../ui/Input";
import {
  HARBOR_AGENT_INSTALL_PATH,
  HARBOR_CONFIG,
  HARBOR_ERROR_CODES,
  HARBOR_TABS,
  type HarborTab,
} from "../../constants/harbor";
import {
  harborErrorCode,
  harborService,
  isHarborUnavailable,
  setHarborAllowStart,
} from "../../services/harborService";
import { useDistroStore } from "../../store/distroStore";
import type { HarborAgentStatus, HarborSystemInfo } from "../../types/harbor";
import { AppsPanel } from "./AppsPanel";
import { CleanupPanel } from "./CleanupPanel";
import { DiagnosticsPanel } from "./DiagnosticsPanel";
import { FilesPanel } from "./FilesPanel";
import { MonitoringPanel } from "./MonitoringPanel";
import { UsersPanel } from "./UsersPanel";

type ProbeState =
  | "checking"
  | "needsStart"
  | "needsInstall"
  | "ready"
  | "unavailable"
  | "error";

export function HarborPage({
  onBack,
  initialDistro,
  initialTab,
}: {
  onBack: () => void;
  /** Preselected distro when opened from that distro's card. */
  initialDistro?: string;
  /** Preselected feature tab when opened from a card action. */
  initialTab?: HarborTab;
}) {
  const { t } = useTranslation("harbor");
  const distributions = useDistroStore((state) => state.distributions);
  const [tab, setTab] = useState<HarborTab>(initialTab ?? HARBOR_CONFIG.defaultTab);
  const [distroName, setDistroName] = useState<string>(initialDistro ?? "");
  const [probe, setProbe] = useState<ProbeState>("checking");
  const [probeDetail, setProbeDetail] = useState<string>("");
  const [systemInfo, setSystemInfo] = useState<HarborSystemInfo | null>(null);
  const [agentStatus, setAgentStatus] = useState<HarborAgentStatus | null>(null);
  const [installing, setInstalling] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);

  // Default to the default distro, else the first running one, else the first.
  useEffect(() => {
    if (distroName && distributions.some((d) => d.name === distroName)) return;
    const preferred =
      distributions.find((d) => d.isDefault) ??
      distributions.find((d) => d.state === "Running") ??
      distributions[0];
    if (preferred) setDistroName(preferred.name);
  }, [distributions, distroName]);

  const distribution = useMemo(
    () => distributions.find((d) => d.name === distroName),
    [distributions, distroName],
  );

  /**
   * First-use flow, in consent order:
   * 1. agent status (never starts a stopped distro on its own),
   * 2. stopped distro -> ask before starting it,
   * 3. missing/outdated agent -> ask before installing/updating it,
   * 4. only then system.info and the panels.
   */
  const probeBackend = useCallback(async () => {
    if (!distroName) return;
    setProbe("checking");
    try {
      const status = await harborService.agentStatus(distroName);
      setAgentStatus(status);
      if (!status.installed || status.updateAvailable || status.compatible === false) {
        setProbe("needsInstall");
        setProbeDetail("");
        return;
      }
      const info = await harborService.systemInfo(distroName);
      setSystemInfo(info);
      setProbe("ready");
      setProbeDetail("");
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      setProbeDetail(detail);
      if (harborErrorCode(err) === HARBOR_ERROR_CODES.distroStopped) {
        setProbe("needsStart");
      } else if (
        harborErrorCode(err) === HARBOR_ERROR_CODES.agentNotInstalled ||
        harborErrorCode(err) === HARBOR_ERROR_CODES.agentIncompatible
      ) {
        setProbe("needsInstall");
      } else {
        // Unknown command: honest unavailable state, no fake data.
        setProbe(isHarborUnavailable(err) ? "unavailable" : "error");
      }
    }
  }, [distroName]);

  const consentStart = useCallback(async () => {
    setHarborAllowStart(distroName, true);
    await probeBackend();
  }, [distroName, probeBackend]);

  const consentInstall = useCallback(async () => {
    setInstalling(true);
    try {
      await harborService.installAgent(distroName);
      await probeBackend();
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      setProbeDetail(detail);
      setProbe(isHarborUnavailable(err) ? "unavailable" : "error");
    } finally {
      setInstalling(false);
    }
  }, [distroName, probeBackend]);

  const consentRemove = useCallback(async () => {
    setConfirmRemove(false);
    setInstalling(true);
    try {
      await harborService.removeAgent(distroName);
      setSystemInfo(null);
      await probeBackend();
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      setProbeDetail(detail);
      setProbe("error");
    } finally {
      setInstalling(false);
    }
  }, [distroName, probeBackend]);

  useEffect(() => {
    void probeBackend();
  }, [probeBackend]);

  const onUnavailable = useCallback((detail: string) => {
    setProbeDetail(detail);
    setProbe("unavailable");
  }, []);

  // Panels only talk to the agent once consent + install + probe succeeded.
  const unavailable = probe !== "ready";
  const panelProps = { distro: distroName, unavailable, onUnavailable };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="border-b border-theme-border-primary px-6 py-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-xl font-semibold text-theme-text-primary">{t("title")}</h2>
            <p className="text-xs text-theme-text-muted">{t("subtitle")}</p>
            {systemInfo?.osName && (
              <p className="mt-1 text-xs text-theme-text-secondary" dir="ltr">
                {systemInfo.osName}
                {systemInfo.osVersion ? ` ${systemInfo.osVersion}` : ""}
                {systemInfo.currentUser ? ` · ${systemInfo.currentUser}` : ""}
              </p>
            )}
          </div>
          <div className="flex flex-wrap items-end gap-2">
            <div className="w-56">
              <Select
                label={t("distro")}
                value={distroName}
                disabled={distributions.length === 0}
                onChange={(e) => setDistroName(e.target.value)}
                options={distributions.map((d) => ({
                  value: d.name,
                  label: d.isDefault ? `${d.name} ★` : d.name,
                }))}
              />
            </div>
            {probe === "ready" && (
              <Button
                variant="ghost"
                size="sm"
                disabled={installing}
                onClick={() => setConfirmRemove(true)}
              >
                {t("agentRemoveButton")}
              </Button>
            )}
            <Button variant="secondary" size="sm" onClick={onBack}>
              {t("back")}
            </Button>
          </div>
        </div>
        {distribution && distribution.state !== "Running" && (
          <p className="mt-2 text-xs text-theme-status-warning">{t("distroStopped")}</p>
        )}
        <nav className="mt-3 flex flex-wrap gap-1" aria-label={t("title")}>
          {HARBOR_TABS.map((tabId) => (
            <button
              key={tabId}
              type="button"
              aria-current={tab === tabId ? "page" : undefined}
              data-testid={`harbor-tab-${tabId}`}
              onClick={() => setTab(tabId)}
              className={
                tab === tabId
                  ? "rounded-lg border border-[rgba(var(--accent-primary-rgb),0.4)] bg-[rgba(var(--accent-primary-rgb),0.15)] px-3 py-1.5 text-sm font-medium text-theme-accent-primary"
                  : "rounded-lg border border-transparent px-3 py-1.5 text-sm text-theme-text-muted hover:bg-theme-bg-tertiary hover:text-theme-text-primary"
              }
            >
              {t(`tabs.${tabId}`)}
            </button>
          ))}
        </nav>
      </header>

      <main className="flex-1 overflow-auto px-6 py-4">
        {distributions.length === 0 ? (
          <p className="rounded-xl border border-theme-border-secondary bg-theme-bg-secondary p-4 text-sm text-theme-text-secondary">
            {t("noDistro")}
          </p>
        ) : (
          <>
            {probe === "checking" && (
              <p className="mb-4 text-sm text-theme-text-muted">{t("loading")}</p>
            )}
            {probe === "needsStart" && (
              <div
                role="alert"
                data-testid="harbor-start-prompt"
                className="mb-4 rounded-xl border border-[rgba(var(--status-warning-rgb),0.45)] bg-[rgba(var(--status-warning-rgb),0.1)] p-4"
              >
                <h3 className="font-medium text-theme-status-warning">
                  {t("agentStartTitle", { distro: distroName })}
                </h3>
                <p className="mt-1 text-sm text-theme-text-secondary">
                  {t("agentStartBody", { distro: distroName })}
                </p>
                <div className="mt-3 flex gap-2">
                  <Button variant="accent" size="sm" onClick={() => void consentStart()}>
                    {t("agentStartButton", { distro: distroName })}
                  </Button>
                  <Button variant="secondary" size="sm" onClick={() => setProbe("unavailable")}>
                    {t("agentNotNow")}
                  </Button>
                </div>
              </div>
            )}
            {probe === "needsInstall" && (
              <div
                role="alert"
                data-testid="harbor-install-prompt"
                className="mb-4 rounded-xl border border-[rgba(var(--accent-primary-rgb),0.45)] bg-[rgba(var(--accent-primary-rgb),0.08)] p-4"
              >
                <h3 className="font-medium text-theme-text-primary">
                  {agentStatus?.installed
                    ? t("agentUpdateTitle", { distro: distroName })
                    : t("agentInstallTitle", { distro: distroName })}
                </h3>
                <p className="mt-1 text-sm text-theme-text-secondary">
                  {agentStatus?.installed
                    ? t("agentUpdateBody", {
                        distro: distroName,
                        installed: agentStatus.agentVersion ?? "?",
                        expected: agentStatus.expectedAgentVersion ?? "?",
                        path: HARBOR_AGENT_INSTALL_PATH,
                      })
                    : t("agentInstallBody", {
                        distro: distroName,
                        path: HARBOR_AGENT_INSTALL_PATH,
                      })}
                </p>
                <div className="mt-3 flex gap-2">
                  <Button
                    variant="accent"
                    size="sm"
                    loading={installing}
                    disabled={installing}
                    onClick={() => void consentInstall()}
                  >
                    {installing
                      ? t("agentInstalling")
                      : agentStatus?.installed
                        ? t("agentUpdateButton")
                        : t("agentInstallButton")}
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={installing}
                    onClick={() => setProbe("unavailable")}
                  >
                    {t("agentNotNow")}
                  </Button>
                </div>
              </div>
            )}
            {confirmRemove && (
              <div
                role="alert"
                data-testid="harbor-remove-prompt"
                className="mb-4 rounded-xl border border-[rgba(var(--status-error-rgb),0.4)] bg-[rgba(var(--status-error-rgb),0.08)] p-4"
              >
                <h3 className="font-medium text-theme-status-error">
                  {t("agentRemoveTitle", { distro: distroName })}
                </h3>
                <p className="mt-1 text-sm text-theme-text-secondary">
                  {t("agentRemoveBody", {
                    distro: distroName,
                    path: HARBOR_AGENT_INSTALL_PATH,
                  })}
                </p>
                <div className="mt-3 flex gap-2">
                  <Button variant="danger" size="sm" loading={installing} onClick={() => void consentRemove()}>
                    {t("agentRemoveButton")}
                  </Button>
                  <Button variant="secondary" size="sm" onClick={() => setConfirmRemove(false)}>
                    {t("cancel")}
                  </Button>
                </div>
              </div>
            )}
            {probe === "unavailable" && (
              <div
                role="alert"
                data-testid="harbor-unavailable"
                className="mb-4 rounded-xl border border-[rgba(var(--status-warning-rgb),0.45)] bg-[rgba(var(--status-warning-rgb),0.1)] p-4"
              >
                <h3 className="font-medium text-theme-status-warning">{t("unavailableTitle")}</h3>
                <p className="mt-1 text-sm text-theme-text-secondary">
                  {t("unavailableBody", { distro: distroName })}
                </p>
                {probeDetail && (
                  <p className="mt-1 break-all font-mono text-xs text-theme-text-muted" dir="ltr">
                    {t("unavailableDetail", { detail: probeDetail })}
                  </p>
                )}
                <Button variant="secondary" size="sm" className="mt-3" onClick={() => void probeBackend()}>
                  {t("retry")}
                </Button>
              </div>
            )}
            {probe === "error" && (
              <div role="alert" className="mb-4 rounded-xl border border-[rgba(var(--status-error-rgb),0.4)] bg-[rgba(var(--status-error-rgb),0.1)] p-4 text-sm text-theme-status-error">
                {t("error", { detail: probeDetail })}
                <Button variant="secondary" size="sm" className="ms-3" onClick={() => void probeBackend()}>
                  {t("retry")}
                </Button>
              </div>
            )}

            {distroName && tab === "apps" && (
              <AppsPanel key={distroName} {...panelProps} managers={systemInfo?.managers} />
            )}
            {distroName && tab === "files" && (
              <FilesPanel key={distroName} {...panelProps} homeDir={systemInfo?.homeDir} />
            )}
            {distroName && tab === "cleanup" && (
              <CleanupPanel
                key={distroName}
                {...panelProps}
                distribution={distribution}
                homeDir={systemInfo?.homeDir}
              />
            )}
            {distroName && tab === "users" && <UsersPanel key={distroName} {...panelProps} />}
            {distroName && tab === "monitoring" && (
              <MonitoringPanel key={distroName} {...panelProps} />
            )}
            {distroName && tab === "diagnostics" && (
              <DiagnosticsPanel key={distroName} {...panelProps} />
            )}
          </>
        )}
      </main>
    </div>
  );
}
