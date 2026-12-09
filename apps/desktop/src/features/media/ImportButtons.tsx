import { FolderInput, Upload } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { pickFilesToImport, pickFolderToImport } from "@/lib/backend";
import { useAppStore } from "@/store/app";

/** Buttons that start an import. Dropping files on the window works everywhere. */
export function ImportButtons() {
  const { t } = useTranslation();
  const importing = useAppStore((state) => state.importing);
  return (
    <div className="flex items-center gap-3">
      <Button variant="primary" disabled={importing} onClick={() => void pickFilesToImport()}>
        <Upload aria-hidden />
        {t("import.files")}
      </Button>
      <Button disabled={importing} onClick={() => void pickFolderToImport()}>
        <FolderInput aria-hidden />
        {t("import.folder")}
      </Button>
      {importing && (
        <span role="status" className="text-sm text-muted">
          {t("import.running")}
        </span>
      )}
    </div>
  );
}

/** Empty state of a project without media. */
export function ImportPrompt() {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-center gap-4 rounded-lg border border-dashed border-border px-10 py-12">
      <h2 className="text-base font-semibold">{t("import.title")}</h2>
      <p className="text-sm text-muted">{t("import.hint")}</p>
      <ImportButtons />
    </div>
  );
}
