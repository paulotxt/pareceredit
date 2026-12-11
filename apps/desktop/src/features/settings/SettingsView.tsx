import { FileText } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { ModelsSettings } from "@/features/settings/ModelsSettings";
import { PreferencesSettings } from "@/features/settings/PreferencesSettings";
import { UpdateSettings } from "@/features/settings/UpdateSettings";
import { exportDiagnostics } from "@/lib/backend";

export function SettingsView() {
  const { t } = useTranslation();
  const [savedTo, setSavedTo] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const onExport = async (): Promise<void> => {
    setBusy(true);
    setSavedTo(null);
    try {
      setSavedTo(await exportDiagnostics());
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex w-full max-w-xl flex-col gap-8 self-start">
      <ModelsSettings />
      <PreferencesSettings />
      <UpdateSettings />
      <section aria-labelledby="diagnostics-title" className="flex w-full max-w-xl flex-col gap-3">
        <h2 id="diagnostics-title" className="text-sm font-semibold">
          {t("settings.diagnostics.title")}
        </h2>
        <p className="text-sm text-muted">{t("settings.diagnostics.description")}</p>
        <div>
          <Button disabled={busy} onClick={() => void onExport()}>
            <FileText aria-hidden />
            {t("settings.diagnostics.export")}
          </Button>
        </div>
        {savedTo !== null && (
          <p role="status" className="select-text break-words text-sm text-success">
            {t("settings.diagnostics.done", { path: savedTo })}
          </p>
        )}
      </section>
    </div>
  );
}
