import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { HARBOR_CONFIG } from "../../constants/harbor";
import { harborService } from "../../services/harborService";
import { wslService } from "../../services/wslService";
import type { MonitorSnapshot, ServiceAction } from "../../types/harbor";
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

const SERVICE_ACTIONS: { action: ServiceAction; labelKey: string }[] = [
  { action: "start", labelKey: "monitoring.serviceStart" },
  { action: "stop", labelKey: "monitoring.serviceStop" },
  { action: "restart", labelKey: "monitoring.serviceRestart" },
  { action: "enable", labelKey: "monitoring.serviceEnable" },
  { action: "disable", labelKey: "monitoring.serviceDisable" },
];

export function MonitoringPanel({ distro, unavailable, onUnavailable }: HarborPanelProps) {
  const { t } = useTranslation("harbor");
  const bytes = useHarborBytes();
  const { busy, error, message, setMessage, setError, run } = useHarborAction(onUnavailable);
  const [snapshot, setSnapshot] = useState<MonitorSnapshot | null>(null);
  const [revealedEnv, setRevealedEnv] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState<ConfirmRequest | null>(null);
  const disabled = unavailable || busy;

  const load = useCallback(async () => {
    if (unavailable) return;
    const result = await run(() => harborService.monitorSnapshot(distro));
    if (result) {
      setSnapshot({
        processes: result.processes ?? [],
        services: result.services ?? [],
        ports: result.ports ?? [],
        startup: result.startup ?? [],
        cron: result.cron ?? [],
        env: result.env ?? [],
      });
    }
  }, [distro, run, unavailable]);

  useEffect(() => {
    void load();
  }, [load]);

  // Service actions run as root: confirm first, like every other
  // system-changing Harbor action.
  const serviceAction = (name: string, action: ServiceAction, labelKey: string) => {
    setConfirm({
      title: t(labelKey),
      body: (
        <p>
          {t("monitoring.serviceConfirm", {
            action: t(labelKey),
            name,
          })}
        </p>
      ),
      confirmLabel: t(labelKey),
      danger: action === "stop" || action === "disable",
      onConfirm: async () => {
        const ack = await run(() => harborService.serviceAction(distro, name, action));
        if (ack) {
          setMessage(ack.message ?? t("done"));
          await load();
        }
      },
    });
  };

  return (
    <div className="space-y-4">
      <ErrorLine error={error} />
      <MessageLine message={message} />

      <Section
        title={t("monitoring.terminalTitle")}
        actions={
          <Button variant="secondary" size="sm" disabled={disabled} onClick={() => void load()}>
            {t("refresh")}
          </Button>
        }
      >
        <div className="flex flex-wrap items-center gap-3">
          {/* No embedded terminal exists in this build: disabled with a reason,
              never simulated. The external terminal below is the real one. */}
          <Button variant="secondary" size="sm" disabled title={t("monitoring.embeddedUnavailable")}>
            {t("monitoring.embeddedTerminal")}
          </Button>
          <span className="text-sm text-theme-text-muted">{t("monitoring.embeddedUnavailable")}</span>
          <Button
            variant="accent"
            size="sm"
            onClick={async () => {
              try {
                await wslService.openTerminal(distro);
                setMessage(t("done"));
              } catch (err) {
                setError(err instanceof Error ? err.message : String(err));
              }
            }}
          >
            {t("monitoring.openExternalTerminal")}
          </Button>
        </div>
      </Section>

      <Section title={t("monitoring.processes")}>
        <div className="max-h-[45vh] overflow-auto">
          <table className={tableClass}>
            <thead>
              <tr>
                <th className={thClass}>{t("monitoring.colPid")}</th>
                <th className={thClass}>{t("monitoring.colName")}</th>
                <th className={thClass}>{t("monitoring.colUser")}</th>
                <th className={thClass}>{t("monitoring.colCpu")}</th>
                <th className={thClass}>{t("monitoring.colMemory")}</th>
                <th className={thClass}>{t("monitoring.colCommand")}</th>
                <th className={thClass} />
              </tr>
            </thead>
            <tbody>
              {(!snapshot || snapshot.processes.length === 0) && <EmptyRow colSpan={7} />}
              {snapshot?.processes.map((proc) => (
                <tr key={proc.pid}>
                  <td className={tdClass}>{proc.pid}</td>
                  <td className={tdClass}><Ltr className="text-theme-text-primary">{proc.name}</Ltr></td>
                  <td className={tdClass}><Ltr>{proc.user ?? ""}</Ltr></td>
                  <td className={tdClass}>{proc.cpuPercent !== undefined ? `${proc.cpuPercent}%` : ""}</td>
                  <td className={tdClass}>{bytes(proc.memoryBytes)}</td>
                  <td className={`${tdClass} max-w-md truncate`}><Ltr>{proc.command ?? ""}</Ltr></td>
                  <td className={tdClass}>
                    <div className="flex gap-1">
                      {HARBOR_CONFIG.killSignals.map((signal) => (
                        <Button
                          key={signal}
                          variant="danger"
                          size="sm"
                          disabled={disabled}
                          onClick={() =>
                            setConfirm({
                              title: t("monitoring.endProcess"),
                              body: (
                                <p>
                                  {t("monitoring.killConfirm", {
                                    signal: `SIG${signal}`,
                                    pid: proc.pid,
                                    name: proc.name,
                                  })}
                                </p>
                              ),
                              confirmLabel: `SIG${signal}`,
                              danger: true,
                              onConfirm: async () => {
                                const ack = await run(() =>
                                  harborService.killProcess(distro, proc.pid, signal),
                                );
                                if (ack) {
                                  setMessage(ack.message ?? t("done"));
                                  await load();
                                }
                              },
                            })
                          }
                        >
                          {signal}
                        </Button>
                      ))}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Section>

      <Section title={t("monitoring.services")}>
        <div className="max-h-[45vh] overflow-auto">
          <table className={tableClass}>
            <thead>
              <tr>
                <th className={thClass}>{t("monitoring.colName")}</th>
                <th className={thClass}>{t("monitoring.colState")}</th>
                <th className={thClass}>{t("monitoring.colEnabled")}</th>
                <th className={thClass}>{t("monitoring.colCommand")}</th>
                <th className={thClass} />
              </tr>
            </thead>
            <tbody>
              {(!snapshot || snapshot.services.length === 0) && <EmptyRow colSpan={5} />}
              {snapshot?.services.map((service) => (
                <tr key={service.name}>
                  <td className={tdClass}><Ltr className="text-theme-text-primary">{service.name}</Ltr></td>
                  <td className={tdClass}>{service.state}</td>
                  <td className={tdClass}>
                    {service.enabled === undefined ? "" : service.enabled ? t("apps.sourceEnabled") : t("apps.sourceDisabled")}
                  </td>
                  <td className={tdClass}>{service.description ?? ""}</td>
                  <td className={tdClass}>
                    <div className="flex flex-wrap gap-1">
                      {SERVICE_ACTIONS.map(({ action, labelKey }) => (
                        <Button key={action} variant="secondary" size="sm" disabled={disabled}
                          onClick={() => serviceAction(service.name, action, labelKey)}>
                          {t(labelKey)}
                        </Button>
                      ))}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Section>

      <div className="grid gap-4 lg:grid-cols-2">
        <Section title={t("monitoring.ports")}>
          <div className="max-h-[40vh] overflow-auto">
            <table className={tableClass}>
              <thead>
                <tr>
                  <th className={thClass}>{t("monitoring.colProtocol")}</th>
                  <th className={thClass}>{t("monitoring.colAddress")}</th>
                  <th className={thClass}>{t("monitoring.colPort")}</th>
                  <th className={thClass}>{t("monitoring.colProcess")}</th>
                </tr>
              </thead>
              <tbody>
                {(!snapshot || snapshot.ports.length === 0) && <EmptyRow colSpan={4} />}
                {snapshot?.ports.map((port, index) => (
                  <tr key={`${port.protocol}-${port.address}-${port.port}-${index}`}>
                    <td className={tdClass}><Ltr>{port.protocol}</Ltr></td>
                    <td className={tdClass}><Ltr>{port.address}</Ltr></td>
                    <td className={tdClass}>{port.port}</td>
                    <td className={tdClass}>
                      <Ltr>{port.process ?? ""}{port.pid !== undefined ? ` (${port.pid})` : ""}</Ltr>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Section>

        <Section title={t("monitoring.startup")}>
          <div className="max-h-[40vh] overflow-auto">
            <table className={tableClass}>
              <thead>
                <tr>
                  <th className={thClass}>{t("monitoring.colName")}</th>
                  <th className={thClass}>{t("monitoring.colCommand")}</th>
                  <th className={thClass}>{t("monitoring.colSource")}</th>
                  <th className={thClass}>{t("monitoring.colEnabled")}</th>
                </tr>
              </thead>
              <tbody>
                {(!snapshot || snapshot.startup.length === 0) && <EmptyRow colSpan={4} />}
                {snapshot?.startup.map((entry, index) => (
                  <tr key={`${entry.name}-${index}`}>
                    <td className={tdClass}>{entry.name}</td>
                    <td className={`${tdClass} max-w-xs truncate`}><Ltr>{entry.command ?? ""}</Ltr></td>
                    <td className={tdClass}><Ltr>{entry.source ?? ""}</Ltr></td>
                    <td className={tdClass}>
                      {entry.enabled === undefined ? "" : entry.enabled ? t("apps.sourceEnabled") : t("apps.sourceDisabled")}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Section>

        <Section title={t("monitoring.cron")}>
          <div className="max-h-[40vh] overflow-auto">
            <table className={tableClass}>
              <thead>
                <tr>
                  <th className={thClass}>{t("monitoring.colSchedule")}</th>
                  <th className={thClass}>{t("monitoring.colCommand")}</th>
                  <th className={thClass}>{t("monitoring.colUser")}</th>
                  <th className={thClass}>{t("monitoring.colSource")}</th>
                </tr>
              </thead>
              <tbody>
                {(!snapshot || snapshot.cron.length === 0) && <EmptyRow colSpan={4} />}
                {snapshot?.cron.map((entry, index) => (
                  <tr key={`${entry.schedule}-${entry.command}-${index}`}>
                    <td className={tdClass}><Ltr>{entry.schedule}</Ltr></td>
                    <td className={`${tdClass} max-w-xs truncate`}><Ltr>{entry.command}</Ltr></td>
                    <td className={tdClass}><Ltr>{entry.user ?? ""}</Ltr></td>
                    <td className={tdClass}><Ltr>{entry.source ?? ""}</Ltr></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Section>

        <Section title={t("monitoring.env")}>
          <p className="mb-2 text-xs text-theme-text-muted">{t("monitoring.envMasked")}</p>
          <div className="max-h-[40vh] overflow-auto">
            <table className={tableClass}>
              <thead>
                <tr>
                  <th className={thClass}>{t("monitoring.colName")}</th>
                  <th className={thClass}>{t("monitoring.colValue")}</th>
                  <th className={thClass}>{t("monitoring.colSource")}</th>
                  <th className={thClass} />
                </tr>
              </thead>
              <tbody>
                {(!snapshot || snapshot.env.length === 0) && <EmptyRow colSpan={4} />}
                {snapshot?.env.map((entry) => {
                  const revealed = revealedEnv.has(entry.name);
                  return (
                    <tr key={`${entry.name}-${entry.source ?? ""}`}>
                      <td className={tdClass}><Ltr className="text-theme-text-primary">{entry.name}</Ltr></td>
                      <td className={`${tdClass} max-w-xs truncate`}>
                        <Ltr>{revealed ? entry.value : "••••••••"}</Ltr>
                      </td>
                      <td className={tdClass}><Ltr>{entry.source ?? ""}</Ltr></td>
                      <td className={tdClass}>
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() =>
                            setRevealedEnv((prev) => {
                              const next = new Set(prev);
                              if (revealed) next.delete(entry.name);
                              else next.add(entry.name);
                              return next;
                            })
                          }
                        >
                          {revealed ? t("monitoring.hide") : t("monitoring.reveal")}
                        </Button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Section>
      </div>

      <ConfirmModal request={confirm} busy={busy} onClose={() => setConfirm(null)} />
    </div>
  );
}
