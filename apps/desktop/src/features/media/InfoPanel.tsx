import { useTranslation } from "react-i18next";

import { setVoiceTrack } from "@/lib/backend";
import { fileName, formatBytes, formatDuration, formatFps } from "@/lib/format";
import type { AssetView } from "@/lib/types";

import { Relink } from "./Relink";

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-col">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="select-text break-words text-sm">{value}</dd>
    </div>
  );
}

/** Warnings an editor needs before working with this file. */
function useWarnings(asset: AssetView): string[] {
  const { t } = useTranslation();
  return [
    asset.missing && t("info.warning.missing"),
    asset.vfr && t("info.warning.vfr"),
    asset.hdr !== null && t("info.warning.hdr"),
    asset.rotation !== 0 && t("info.warning.rotated", { degrees: asset.rotation }),
    asset.mixedSampleRates && t("info.warning.mixedRates"),
    asset.inOnedrive && t("info.warning.onedrive"),
  ].filter((warning): warning is string => typeof warning === "string");
}

/** Facts about the selected asset. */
export function InfoPanel({ asset }: { asset: AssetView }) {
  const { t, i18n } = useTranslation();
  const warnings = useWarnings(asset);
  const fps = formatFps(asset.frameRate, i18n.language);
  const folder = asset.originalPath.slice(
    0,
    Math.max(0, asset.originalPath.length - fileName(asset.originalPath).length - 1),
  );

  return (
    <section aria-labelledby="info-title" className="flex flex-col gap-3">
      <h2 id="info-title" className="text-sm font-semibold">
        {t("info.title")}
      </h2>
      {warnings.length > 0 && (
        <div className="flex flex-col gap-1 rounded-md border border-warning/40 p-2">
          <h3 className="text-xs font-semibold text-warning">{t("info.warnings")}</h3>
          <ul className="flex list-disc flex-col gap-1 pl-4 text-xs">
            {warnings.map((warning) => (
              <li key={warning}>{warning}</li>
            ))}
          </ul>
          {asset.missing && <Relink asset={asset} />}
        </div>
      )}
      <dl className="flex flex-col gap-2">
        <Row label={t("info.file")} value={asset.fileName} />
        <Row label={t("info.folder")} value={folder} />
        <Row label={t("info.duration")} value={formatDuration(asset.durationMs * 1000)} />
        <Row label={t("info.size")} value={formatBytes(asset.sizeKib * 1024, i18n.language)} />
        <Row label={t("info.resolution")} value={`${asset.width} × ${asset.height}`} />
        {fps !== null && (
          <Row label={t("info.frameRate")} value={t("info.frameRateValue", { fps })} />
        )}
        {asset.videoCodec !== null && <Row label={t("info.videoCodec")} value={asset.videoCodec} />}
        <Row label={t("info.container")} value={asset.container} />
        {asset.audio.length > 1 && (
          <div className="flex flex-col gap-1">
            <dt>
              <label htmlFor="voice-track" className="text-xs text-muted">
                {t("info.voiceTrack")}
              </label>
            </dt>
            <dd className="flex flex-col gap-1">
              <select
                id="voice-track"
                value={asset.voiceTrack}
                disabled={asset.voiceChoice === "pending"}
                onChange={(event) => void setVoiceTrack(asset.id, Number(event.target.value))}
                className="h-7 rounded-sm border border-border bg-background px-1 text-xs"
              >
                {asset.audio.map((track, index) => (
                  <option key={index} value={index}>
                    {t("info.audioTrack", {
                      index: index + 1,
                      codec: track.codec,
                      rate: track.sampleRate,
                      channels: track.channels,
                    })}
                  </option>
                ))}
              </select>
              <span className="text-xs text-muted">
                {t(`info.voiceChoice.${asset.voiceChoice}`)}
              </span>
            </dd>
          </div>
        )}
        <Row
          label={t("info.audio")}
          value={
            asset.audio.length === 0
              ? t("info.noAudio")
              : asset.audio
                  .map((track, index) =>
                    t("info.audioTrack", {
                      index: index + 1,
                      codec: track.codec,
                      rate: track.sampleRate,
                      channels: track.channels,
                    }),
                  )
                  .join("\n")
          }
        />
      </dl>
    </section>
  );
}
