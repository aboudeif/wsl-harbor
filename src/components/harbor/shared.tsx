/** Shared building blocks for Harbor panels. All text comes from i18n. */
import { useCallback, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "../ui/Modal";
import { formatHarborBytes, isHarborUnavailable } from "../../services/harborService";

export interface HarborPanelProps {
  distro: string;
  /** True when the backend command is absent: actions disable, no fake data. */
  unavailable: boolean;
  onUnavailable: (detail: string) => void;
}

export function useHarborBytes() {
  const { t } = useTranslation("harbor");
  return useCallback(
    (bytes: number | undefined) => formatHarborBytes(bytes, t("unknownSize")),
    [t],
  );
}

/** Busy / error / success-message state for one panel's agent calls. */
export function useHarborAction(onUnavailable: (detail: string) => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const run = useCallback(
    async <T,>(fn: () => Promise<T>): Promise<T | undefined> => {
      setBusy(true);
      setError(null);
      try {
        return await fn();
      } catch (err) {
        const detail = err instanceof Error ? err.message : String(err);
        if (isHarborUnavailable(err)) onUnavailable(detail);
        else setError(detail);
        return undefined;
      } finally {
        setBusy(false);
      }
    },
    [onUnavailable],
  );

  return { busy, error, message, setMessage, setError, run };
}

export function Section({
  title,
  actions,
  children,
}: {
  title: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-xl border border-theme-border-secondary bg-theme-bg-secondary p-4">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-base font-semibold text-theme-text-primary">{title}</h3>
        {actions}
      </div>
      {children}
    </section>
  );
}

export function ErrorLine({ error }: { error: string | null }) {
  const { t } = useTranslation("harbor");
  if (!error) return null;
  return (
    <p role="alert" className="mb-3 rounded-lg border border-[rgba(var(--status-error-rgb),0.4)] bg-[rgba(var(--status-error-rgb),0.12)] px-3 py-2 text-sm text-theme-status-error">
      {t("error", { detail: error })}
    </p>
  );
}

export function MessageLine({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <p role="status" className="mb-3 rounded-lg border border-[rgba(var(--status-running-rgb),0.4)] bg-[rgba(var(--status-running-rgb),0.1)] px-3 py-2 text-sm text-theme-status-running">
      {message}
    </p>
  );
}

/** Linux paths and shell commands always render left-to-right, even in RTL. */
export function Ltr({ children, className = "" }: { children: ReactNode; className?: string }) {
  return (
    <span dir="ltr" className={`font-mono text-xs [unicode-bidi:isolate] ${className}`}>
      {children}
    </span>
  );
}

export const tableClass = "w-full border-collapse text-start text-sm";
export const thClass =
  "border-b border-theme-border-secondary px-2 py-1.5 text-start text-xs font-medium uppercase tracking-wide text-theme-text-muted";
export const tdClass = "border-b border-theme-border-secondary/50 px-2 py-1.5 align-top text-theme-text-secondary";

export function EmptyRow({ colSpan }: { colSpan: number }) {
  const { t } = useTranslation("harbor");
  return (
    <tr>
      <td colSpan={colSpan} className={`${tdClass} text-center text-theme-text-muted`}>
        {t("empty")}
      </td>
    </tr>
  );
}

/** Horizontal size bar used by Cleanup's largest-folders map. */
export function SizeBar({ bytes, maxBytes }: { bytes: number; maxBytes: number }) {
  const percent = maxBytes > 0 ? Math.max(1, Math.round((bytes / maxBytes) * 100)) : 0;
  return (
    <div
      className="h-2 min-w-24 flex-1 overflow-hidden rounded-full bg-theme-bg-tertiary"
      role="img"
      aria-label={`${percent}%`}
    >
      <div className="h-full rounded-full bg-theme-accent-primary" style={{ width: `${percent}%` }} />
    </div>
  );
}

export interface ConfirmRequest {
  title: string;
  body: ReactNode;
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => void | Promise<void>;
}

export function ConfirmModal({
  request,
  busy,
  onClose,
}: {
  request: ConfirmRequest | null;
  busy: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation("harbor");
  if (!request) return null;
  return (
    <Modal isOpen onClose={onClose} size="lg">
      <ModalHeader title={request.title} onClose={onClose} />
      <ModalBody>
        <div className="max-h-[60vh] space-y-3 overflow-auto text-sm text-theme-text-secondary">
          {request.body}
        </div>
      </ModalBody>
      <ModalFooter>
        <Button variant="secondary" size="sm" onClick={onClose} disabled={busy}>
          {t("cancel")}
        </Button>
        <Button
          variant={request.danger ? "danger" : "primary"}
          size="sm"
          loading={busy}
          onClick={async () => {
            await request.onConfirm();
            onClose();
          }}
        >
          {request.confirmLabel}
        </Button>
      </ModalFooter>
    </Modal>
  );
}

export function CommandBlock({ command }: { command: string }) {
  const { t } = useTranslation("harbor");
  return (
    <div>
      <p className="mb-1 text-xs font-medium uppercase tracking-wide text-theme-text-muted">
        {t("command")}
      </p>
      <pre dir="ltr" className="overflow-auto rounded-lg bg-theme-bg-primary p-3 text-start font-mono text-xs text-theme-text-primary">
        {command}
      </pre>
    </div>
  );
}
