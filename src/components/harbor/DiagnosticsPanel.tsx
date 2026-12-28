import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { HARBOR_CONFIG, type DiagnosticsCategory } from "../../constants/harbor";
import { harborService, sanitizeDiagnostics } from "../../services/harborService";
import {
  ErrorLine,
  MessageLine,
  Section,
  useHarborAction,
  type HarborPanelProps,
} from "./shared";

export function DiagnosticsPanel({ distro, unavailable, onUnavailable }: HarborPanelProps) {
  const { t } = useTranslation("harbor");
  const { busy, error, message, setMessage, run } = useHarborAction(onUnavailable);
  const [include, setInclude] = useState<Set<DiagnosticsCategory>>(
    () => new Set(HARBOR_CONFIG.diagnosticsCategories),
  );
  const [report, setReport] = useState<unknown>(null);
  const disabled = unavailable || busy;

  const reportText = useMemo(
    () => (report === null ? "" : JSON.stringify(report, null, 2)),
    [report],
  );

  const generate = async () => {
    const result = await run(() =>
      harborService.exportDiagnostics(distro, [...include]),
    );
    if (result) {
      // Defence in depth: strip anything sensitive-looking before it is
      // shown or downloaded, whatever the agent returned.
      setReport(sanitizeDiagnostics(result.report ?? result));
      setMessage(t("done"));
    }
  };

  const download = () => {
    const blob = new Blob([reportText], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = HARBOR_CONFIG.diagnosticsFilename;
    anchor.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="space-y-4">
      <ErrorLine error={error} />
      <MessageLine message={message} />
      <Section title={t("diagnostics.title")}>
        <p className="mb-4 text-sm text-theme-text-secondary">{t("diagnostics.body")}</p>
        <fieldset className="mb-4">
          <legend className="mb-2 text-sm font-medium text-theme-text-primary">
            {t("diagnostics.include")}
          </legend>
          <div className="grid gap-2 sm:grid-cols-2">
            {HARBOR_CONFIG.diagnosticsCategories.map((category) => (
              <label key={category} className="flex items-center gap-2 text-sm text-theme-text-secondary">
                <input
                  type="checkbox"
                  checked={include.has(category)}
                  disabled={disabled}
                  onChange={(e) =>
                    setInclude((prev) => {
                      const next = new Set(prev);
                      if (e.target.checked) next.add(category);
                      else next.delete(category);
                      return next;
                    })
                  }
                />
                {t(`diagnostics.category.${category}`)}
              </label>
            ))}
          </div>
        </fieldset>
        <div className="flex flex-wrap gap-2">
          <Button variant="accent" size="sm" disabled={disabled || include.size === 0} loading={busy}
            onClick={() => void generate()}>
            {t("diagnostics.generate")}
          </Button>
          <Button variant="secondary" size="sm" disabled={report === null} onClick={download}>
            {t("diagnostics.download")}
          </Button>
        </div>
        {report !== null && (
          <div className="mt-4">
            <h4 className="mb-2 text-sm font-medium text-theme-text-primary">
              {t("diagnostics.previewTitle")}
            </h4>
            <pre dir="ltr" className="max-h-[50vh] overflow-auto rounded-lg bg-theme-bg-primary p-3 text-start font-mono text-xs text-theme-text-secondary">
              {reportText}
            </pre>
          </div>
        )}
      </Section>
    </div>
  );
}
