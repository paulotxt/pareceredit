import { Download } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import type { ExportOptions } from "@/lib/types";

export const EXPORT_PRESETS = ["original", "1080p", "4k", "vertical", "quick_test"] as const;

/** Frame rates offered, as numerator and denominator. */
export const FRAME_RATES: readonly (readonly [number, number])[] = [
  [24_000, 1_001],
  [24, 1],
  [25, 1],
  [30_000, 1_001],
  [30, 1],
  [50, 1],
  [60_000, 1_001],
  [60, 1],
];

type QualityMode = "preset" | "quality" | "bitrate";

/**
 * What the export writes: the edited video, the subtitles alone with alpha
 * (ProRes 4444), or the cuts as a project for another editor (ADR 0022).
 */
export const EXPORT_TARGETS = ["video", "captions", "fcpxml", "edl", "premiere"] as const;
export type ExportTarget = (typeof EXPORT_TARGETS)[number];

/** What the export of the sequence writes: no subtitles alone (ADR 0025, item 21). */
export const SEQUENCE_TARGETS = ["video", "fcpxml", "edl", "premiere"] as const;

/** Whether `target` is a file for another editor, which keeps only the cuts. */
export function isInterchange(target: ExportTarget): target is "fcpxml" | "edl" | "premiere" {
  return target === "fcpxml" || target === "edl" || target === "premiere";
}

/** The warnings of the resolution available for one preset (ADR 0020, item 15). */
export interface Upscale {
  /** The format alone enlarges the picture this much. */
  format: number | null;
  /** The enlargement at the peak of each zoom past the resolution available. */
  zooms: number[];
}

/** A factor as the warnings say it: "1,78". */
function factor(value: number): string {
  return value.toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

const FIELD = "h-8 w-full rounded-sm border border-border bg-background px-2 text-sm";

export function formatRate([num, den]: readonly [number, number]): string {
  const rate = num / den;
  return Number.isInteger(rate) ? String(rate) : rate.toFixed(3).replace(".", ",");
}

/** The options as the form edits them, back to what the Rust side takes. */
export function readOptions(
  preset: string,
  rate: string,
  mode: QualityMode,
  amount: number,
): ExportOptions {
  const pair = rate === "source" ? null : (FRAME_RATES[Number(rate)] ?? null);
  return {
    preset,
    frameRate: pair === null ? null : [pair[0], pair[1]],
    quality: mode === "quality" ? Math.min(51, Math.max(0, Math.round(amount))) : null,
    bitrateKbps: mode === "bitrate" ? Math.max(100, Math.round(amount)) : null,
  };
}

/** Asks how to export: preset, frame rate and quality or bitrate. */
export function ExportDialog({
  options,
  onExport,
  onClose,
  upscaleFor,
  withTargets = false,
  sequence = false,
}: {
  options: ExportOptions;
  /** `target` is given only when the dialog offers the targets. */
  onExport: (options: ExportOptions, target?: ExportTarget) => void;
  onClose: () => void;
  /** The warnings for a preset; null when they cannot be read (the error is reported). */
  upscaleFor?: (preset: string) => Promise<Upscale | null>;
  /** Offers the subtitles alone and the files for other editors. */
  withTargets?: boolean;
  /** Exports the sequence of several videos (ADR 0025, item 14). */
  sequence?: boolean;
}) {
  const { t } = useTranslation();
  const [target, setTarget] = useState<ExportTarget>("video");
  const interchange = isInterchange(target);
  const [preset, setPreset] = useState(options.preset);
  const [rate, setRate] = useState(() => {
    const index = FRAME_RATES.findIndex(
      ([num, den]) => options.frameRate?.[0] === num && options.frameRate[1] === den,
    );
    return index < 0 ? "source" : String(index);
  });
  const [mode, setMode] = useState<QualityMode>(
    options.quality !== null ? "quality" : options.bitrateKbps !== null ? "bitrate" : "preset",
  );
  const [quality, setQuality] = useState(options.quality ?? 20);
  const [bitrate, setBitrate] = useState(options.bitrateKbps ?? 8_000);
  // Kept with the preset it was read for: another preset shows nothing
  // until its own warnings arrive.
  const [found, setFound] = useState<{ preset: string; upscale: Upscale | null } | null>(null);
  const upscale = found !== null && found.preset === preset ? found.upscale : null;

  useEffect(() => {
    if (upscaleFor === undefined) return;
    let current = true;
    void upscaleFor(preset).then((result) => {
      if (current) setFound({ preset, upscale: result });
    });
    return () => {
      current = false;
    };
  }, [preset, upscaleFor]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60">
      <form
        role="dialog"
        aria-modal="true"
        aria-label={sequence ? t("export.sequenceTitle") : t("export.title")}
        className="flex w-96 flex-col gap-4 rounded-lg border border-border bg-surface p-5"
        onSubmit={(event) => {
          event.preventDefault();
          const chosen = readOptions(preset, rate, mode, mode === "bitrate" ? bitrate : quality);
          if (withTargets) onExport(chosen, target);
          else onExport(chosen);
        }}
      >
        <h2 className="text-base font-semibold">
          {sequence ? t("export.sequenceTitle") : t("export.title")}
        </h2>
        {sequence && <p className="text-xs text-muted">{t("export.sequenceHint")}</p>}
        {withTargets && (
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">{t("export.target")}</span>
            <select
              className={FIELD}
              value={target}
              onChange={(event) => setTarget(event.target.value as ExportTarget)}
            >
              {(sequence ? SEQUENCE_TARGETS : EXPORT_TARGETS).map((name) => (
                <option key={name} value={name}>
                  {t(`export.targets.${name}`)}
                </option>
              ))}
            </select>
          </label>
        )}
        {target !== "video" && (
          <p className="text-xs text-muted">
            {sequence && interchange
              ? t("export.sequenceTargetHint")
              : t(`export.targetHints.${target}`)}
          </p>
        )}
        {!interchange && (
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">{t("export.preset")}</span>
            <select
              className={FIELD}
              value={preset}
              onChange={(event) => setPreset(event.target.value)}
            >
              {EXPORT_PRESETS.map((name) => (
                <option key={name} value={name}>
                  {t(`export.presets.${name}`)}
                </option>
              ))}
            </select>
          </label>
        )}
        {!interchange && (
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">{t("export.frameRate")}</span>
            <select
              className={FIELD}
              value={rate}
              onChange={(event) => setRate(event.target.value)}
            >
              <option value="source">
                {sequence ? t("export.sequenceRate") : t("export.sourceRate")}
              </option>
              {FRAME_RATES.map((pair, index) => (
                <option key={formatRate(pair)} value={String(index)}>
                  {t("export.fps", { value: formatRate(pair) })}
                </option>
              ))}
            </select>
          </label>
        )}
        {target === "video" && (
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">{t("export.quality")}</span>
            <select
              className={FIELD}
              value={mode}
              onChange={(event) => setMode(event.target.value as QualityMode)}
            >
              <option value="preset">{t("export.qualityPreset")}</option>
              <option value="quality">{t("export.qualityConstant")}</option>
              <option value="bitrate">{t("export.qualityBitrate")}</option>
            </select>
          </label>
        )}
        {target === "video" && mode === "quality" && (
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">{t("export.qualityValue")}</span>
            <input
              type="number"
              min={0}
              max={51}
              className={FIELD}
              value={quality}
              onChange={(event) => setQuality(Number(event.target.value))}
            />
          </label>
        )}
        {target === "video" && mode === "bitrate" && (
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-muted">{t("export.bitrateValue")}</span>
            <input
              type="number"
              min={100}
              max={200_000}
              step={100}
              className={FIELD}
              value={bitrate}
              onChange={(event) => setBitrate(Number(event.target.value))}
            />
          </label>
        )}
        {!interchange &&
          upscale !== null &&
          (upscale.format !== null || upscale.zooms.length > 0) && (
            <div role="status" className="flex flex-col gap-1 text-xs text-warning">
              {upscale.format !== null && (
                <p>{t("export.upscaleFormat", { factor: factor(upscale.format) })}</p>
              )}
              {upscale.zooms.length > 0 && (
                <p>
                  {t("export.upscaleZooms", {
                    count: upscale.zooms.length,
                    factor: factor(Math.max(...upscale.zooms)),
                  })}
                </p>
              )}
            </div>
          )}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" size="sm" onClick={onClose}>
            {t("export.cancel")}
          </Button>
          <Button type="submit" variant="primary" size="sm">
            <Download aria-hidden />
            {t("export.confirm")}
          </Button>
        </div>
      </form>
    </div>
  );
}
