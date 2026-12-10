import { TriangleAlert, Upload } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { importFont } from "@/lib/backend";
import type { FontView } from "@/lib/types";
import { useAppStore } from "@/store/app";

/** Faces whose licence flags do not allow embedding the font in a document. */
function restricted(font: FontView): boolean {
  return font.faces.some(
    (face) => face.embedding === "restricted" || face.embedding === "previewAndPrint",
  );
}

function FontRow({ font, highlighted }: { font: FontView; highlighted: boolean }) {
  const { t } = useTranslation();
  const face = font.faces[0];
  return (
    <li
      className={
        highlighted
          ? "flex flex-col gap-1 rounded-md border border-accent p-2 text-xs"
          : "flex flex-col gap-1 rounded-md border border-border p-2 text-xs"
      }
    >
      <span className="text-sm">
        {face?.family ?? font.fileName}
        <span className="ml-2 text-muted">{font.fileName}</span>
      </span>
      <span className="text-muted">
        {face?.license ?? t("captions.fonts.noLicense")}
        {face?.licenseUrl !== null && face?.licenseUrl !== undefined && ` · ${face.licenseUrl}`}
      </span>
      {face?.copyright !== null && face?.copyright !== undefined && (
        <span className="text-muted">{face.copyright}</span>
      )}
      {restricted(font) && (
        <span className="flex items-start gap-1 text-warning">
          <TriangleAlert aria-hidden className="mt-0.5 size-3 shrink-0" />
          {t("captions.fonts.restricted")}
        </span>
      )}
    </li>
  );
}

/** The fonts imported for the subtitles, with what each says about its licence. */
export function FontsSection() {
  const { t } = useTranslation();
  const fonts = useAppStore((state) => state.fonts);
  const [imported, setImported] = useState<string | null>(null);
  return (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-muted">{t("captions.fonts.warning")}</p>
      {fonts.length === 0 ? (
        <p className="text-xs text-muted">{t("captions.fonts.empty")}</p>
      ) : (
        <ul aria-label={t("captions.fonts.label")} className="flex flex-col gap-1">
          {fonts.map((font) => (
            <FontRow key={font.fileName} font={font} highlighted={font.fileName === imported} />
          ))}
        </ul>
      )}
      <Button
        variant="ghost"
        size="sm"
        className="self-start"
        onClick={() => {
          void importFont().then((font) => setImported(font?.fileName ?? null));
        }}
      >
        <Upload aria-hidden />
        {t("captions.fonts.import")}
      </Button>
    </div>
  );
}
