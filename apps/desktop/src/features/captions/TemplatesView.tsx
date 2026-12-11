import { useTranslation } from "react-i18next";

import { setCaptionTemplate } from "@/lib/backend";
import type { AssetView } from "@/lib/types";
import { useAppStore } from "@/store/app";

import { useCaptionTemplatesState } from "./CaptionsPanel";
import { TemplateGallery } from "./TemplateGallery";
import { parseTemplate } from "./template";

/**
 * The Templates section: the gallery at full width. A click applies the
 * template to the selected video.
 */
export function TemplatesView({ asset }: { asset: AssetView | null }) {
  const { t } = useTranslation();
  const { templates, failed } = useCaptionTemplatesState();
  const captions = useAppStore((state) =>
    asset !== null && state.captions?.assetId === asset.id ? state.captions : null,
  );
  const transcribed = useAppStore(
    (state) =>
      asset !== null && state.transcript?.assetId === asset.id && state.transcript.words.length > 0,
  );
  if (templates === null) {
    return (
      <p role="status" className="text-sm text-muted">
        {failed ? t("captions.gallery.failed") : t("start.loading")}
      </p>
    );
  }
  const usable = asset !== null && transcribed;
  return (
    <div className="flex w-full max-w-4xl flex-col gap-3 self-start">
      <p className="text-sm text-muted">
        {usable
          ? t("captions.gallery.applyTo", { name: asset.fileName })
          : t("captions.gallery.needsVideo")}
      </p>
      <TemplateGallery
        templates={templates}
        current={captions?.template ? parseTemplate(captions.template).id : null}
        width={captions?.width ?? 1920}
        height={captions?.height ?? 1080}
        columns={3}
        onPick={(json) => {
          if (usable) void setCaptionTemplate(asset.id, json);
        }}
      />
    </div>
  );
}
