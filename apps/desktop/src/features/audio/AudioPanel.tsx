import { AudioLines, Link2, RotateCcw, Unlink } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  disableAudioChain,
  removeExternalAudio,
  renderVoicePreview,
  setAudioChain,
  syncExternalAudio,
} from "@/lib/backend";
import { cn } from "@/lib/cn";
import type {
  AssetView,
  AudioChainInput,
  AudioChainView,
  AudioView,
  VoicePreviewView,
} from "@/lib/types";
import { activeTaskOf, lastTaskOf, useAppStore, useSequenceOnScreen } from "@/store/app";
import { playhead } from "@/store/playhead";
import { useUiStore } from "@/store/ui";

export const AUDIO_PRESETS = [
  "natural_voice",
  "podcast",
  "interview",
  "corporate",
  "cinematic",
] as const;

/** Noise reduction steps offered, in dB; 20 is the default of the chain. */
export const DENOISE_STEPS = [0, 6, 12, 20, 40] as const;

/** Loudness targets offered besides the preset's own, in LUFS. */
export const TARGETS = [-14, -16, -19, -23] as const;

export const DEFAULT_CHAIN: AudioChainView = {
  preset: "natural_voice",
  denoiseDb: 20,
  targetLufs: null,
};

/** Range of the meter, in LUFS. */
const METER_FLOOR = -40;
const METER_TOP = 0;

const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";

/** The momentary loudness of `curve` at `seconds`, or `null` outside it. */
export function loudnessAt(
  curve: readonly (number | null)[],
  stepMs: number,
  seconds: number,
): number | null {
  const index = Math.floor((seconds * 1000) / stepMs);
  return index >= 0 && index < curve.length ? (curve[index] ?? null) : null;
}

/** Where `lufs` sits on the meter, from 0 to 1. */
export function meterFraction(lufs: number): number {
  return Math.min(1, Math.max(0, (lufs - METER_FLOOR) / (METER_TOP - METER_FLOOR)));
}

function formatLufs(value: number | null): string {
  return value === null || value <= -70 ? "—" : value.toFixed(1).replace(".", ",");
}

/**
 * The loudness at the playhead, before or after the chain as the player is
 * heard. Written to the DOM in an animation frame: no React render per frame.
 */
function Meter({
  preview,
  bypass,
  target,
}: {
  preview: VoicePreviewView;
  bypass: boolean;
  target: number | null;
}) {
  const { t } = useTranslation();
  const bar = useRef<HTMLDivElement>(null);
  const value = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const curve = bypass ? preview.before : preview.after;
    let handle = 0;
    let shown = "";
    const draw = (): void => {
      const lufs = loudnessAt(curve, preview.stepMs, playhead.seconds);
      const text = formatLufs(lufs);
      if (text !== shown && value.current !== null && bar.current !== null) {
        shown = text;
        value.current.textContent = text;
        bar.current.style.width = `${meterFraction(lufs ?? METER_FLOOR) * 100}%`;
      }
      handle = requestAnimationFrame(draw);
    };
    handle = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(handle);
  }, [preview, bypass]);

  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-baseline justify-between text-xs">
        <span className="text-muted">
          {bypass ? t("audio.meter.before") : t("audio.meter.after")}
        </span>
        <span className="font-mono tabular-nums">
          <span ref={value} data-testid="lufs-now">
            —
          </span>{" "}
          LUFS
        </span>
      </div>
      <div
        role="meter"
        aria-label={t("audio.meter.label")}
        aria-valuemin={METER_FLOOR}
        aria-valuemax={METER_TOP}
        className="relative h-2 overflow-hidden rounded-sm bg-background"
      >
        <div ref={bar} className="h-full bg-accent transition-[width] duration-75" />
        {target !== null && (
          <div
            className="absolute top-0 h-full w-px bg-foreground"
            style={{ left: `${meterFraction(target) * 100}%` }}
            title={t("audio.meter.target", { value: formatLufs(target) })}
          />
        )}
      </div>
    </div>
  );
}

/** Before and after, side by side, measured over the whole source. */
function Summary({ preview }: { preview: VoicePreviewView }) {
  const { t } = useTranslation();
  return (
    <dl className="grid grid-cols-3 gap-2 text-xs">
      <div>
        <dt className="text-muted">{t("audio.summary.before")}</dt>
        <dd className="font-mono tabular-nums">{formatLufs(preview.beforeLufs)} LUFS</dd>
      </div>
      <div>
        <dt className="text-muted">{t("audio.summary.after")}</dt>
        <dd className="font-mono tabular-nums">{formatLufs(preview.afterLufs)} LUFS</dd>
      </div>
      <div>
        <dt className="text-muted">{t("audio.summary.gain")}</dt>
        <dd className="font-mono tabular-nums">
          {preview.gainDb === null
            ? "—"
            : `${preview.gainDb >= 0 ? "+" : ""}${preview.gainDb.toFixed(1).replace(".", ",")} dB`}
        </dd>
      </div>
    </dl>
  );
}

/** Seconds with three decimals and a sign, as the offset is shown: "+2,500". */
export function formatOffset(ms: number): string {
  const seconds = (ms / 1000).toLocaleString("pt-BR", {
    minimumFractionDigits: 3,
    maximumFractionDigits: 3,
  });
  return ms > 0 ? `+${seconds}` : seconds;
}

/**
 * The sound recorded apart: lined up with the camera's by a task, then in
 * its place in the preview and the export (ADR 0022, items 10 to 13).
 */
function ExternalSound({ asset, audio }: { asset: AssetView; audio: AudioView }) {
  const { t } = useTranslation();
  const tasks = useAppStore((state) => state.tasks);
  // The task is named after the file chosen, which only this panel knows.
  const [chosen, setChosen] = useState<string | null>(null);
  const running = chosen === null ? null : activeTaskOf(tasks, "sync", chosen);
  const last = chosen === null ? null : lastTaskOf(tasks, "sync", chosen);
  const external = audio.external;
  const start = (): void => {
    void syncExternalAudio(asset.id).then((name) => {
      if (name !== null) setChosen(name);
    });
  };
  return (
    <div className="flex flex-col gap-2 border-t border-border pt-3">
      <h3 className="text-xs font-semibold">{t("audio.external.title")}</h3>
      {external === null ? (
        <p className="text-xs text-muted">{t("audio.external.none")}</p>
      ) : (
        <div className="flex flex-col gap-1 text-xs">
          <span className="break-words">
            {t("audio.external.using", { name: external.path.split(/[\\/]/).pop() })}
          </span>
          <span className="text-muted">
            {t("audio.external.offset", { value: formatOffset(external.offsetMs ?? 0) })} ·{" "}
            {t("audio.external.confidence", { value: Math.round((external.peak ?? 0) * 100) })}
          </span>
          {!external.present && (
            <p className="text-warning" role="alert">
              {t("audio.external.missing")}
            </p>
          )}
        </div>
      )}
      {running !== null ? (
        <p className="text-xs text-muted" role="status">
          {t("audio.external.syncing", { percent: Math.round((running.progress ?? 0) * 100) })}
        </p>
      ) : (
        last !== null &&
        (last.status === "failed" || last.status === "cancelled") && (
          <p className="text-xs text-danger" role="alert">
            {last.status === "failed"
              ? t("audio.external.failed", { detail: last.error ?? "" })
              : t("audio.external.cancelled")}
          </p>
        )
      )}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="ghost" disabled={running !== null} onClick={start}>
          <Link2 aria-hidden />
          {external === null ? t("audio.external.sync") : t("audio.external.again")}
        </Button>
        {external !== null && (
          <Button size="sm" variant="ghost" onClick={() => void removeExternalAudio(asset.id)}>
            <Unlink aria-hidden />
            {t("audio.external.remove")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** The [ÁUDIO] tool: the voice chain of the selection and its preview. */
export function AudioPanel({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const allAudio = useAppStore((state) => state.audio);
  const audio: AudioView | null =
    allAudio !== null && allAudio.assetId === asset.id ? allAudio : null;
  const tasks = useAppStore((state) => state.tasks);
  const bypass = useUiStore((state) => state.audioBypass);
  const setBypass = useUiStore((state) => state.setAudioBypass);
  // The player of the sequence plays the proxies' own sound.
  const inSequence = useSequenceOnScreen();

  if (audio === null) return <p className="text-sm text-muted">{t("audio.loading")}</p>;
  if (!audio.hasAudio) return <p className="text-sm text-muted">{t("audio.noAudio")}</p>;

  const chain = audio.chain;
  const rendering = activeTaskOf(tasks, "voicePreview", asset.fileName);
  const last = lastTaskOf(tasks, "voicePreview", asset.fileName);
  const failed =
    chain !== null &&
    audio.preview === null &&
    rendering === null &&
    last !== null &&
    (last.status === "failed" || last.status === "cancelled");
  const change = (next: Partial<AudioChainInput>): void => {
    void setAudioChain(asset.id, { ...(chain ?? DEFAULT_CHAIN), ...next });
  };

  return (
    <section className="flex flex-col gap-4" aria-label={t("audio.title")}>
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{t("audio.title")}</h2>
        <Button
          size="sm"
          variant={chain === null ? "primary" : "ghost"}
          onClick={() =>
            void (chain === null
              ? setAudioChain(asset.id, DEFAULT_CHAIN)
              : disableAudioChain(asset.id))
          }
        >
          <AudioLines aria-hidden />
          {chain === null ? t("audio.enable") : t("audio.disable")}
        </Button>
      </div>
      {chain === null ? (
        <p className="text-sm text-muted">{t("audio.off")}</p>
      ) : (
        <>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted">{t("audio.preset")}</span>
            <select
              className={FIELD}
              value={chain.preset}
              onChange={(event) => change({ preset: event.target.value })}
            >
              {AUDIO_PRESETS.map((preset) => (
                <option key={preset} value={preset}>
                  {t(`audio.presets.${preset}`)}
                </option>
              ))}
            </select>
          </label>
          <span className="-mt-3 text-xs text-muted">
            {t(`audio.presetHints.${chain.preset as (typeof AUDIO_PRESETS)[number]}`)}
          </span>
          <div className="grid grid-cols-2 gap-2">
            <label className="flex flex-col gap-1 text-xs">
              <span className="text-muted">{t("audio.denoise")}</span>
              <select
                className={FIELD}
                value={chain.denoiseDb}
                onChange={(event) => change({ denoiseDb: Number(event.target.value) })}
              >
                {DENOISE_STEPS.map((step) => (
                  <option key={step} value={step}>
                    {step === 0 ? t("audio.denoiseOff") : t("audio.denoiseDb", { value: step })}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-xs">
              <span className="text-muted">{t("audio.target")}</span>
              <select
                className={FIELD}
                value={chain.targetLufs ?? "preset"}
                onChange={(event) =>
                  change({
                    targetLufs: event.target.value === "preset" ? null : Number(event.target.value),
                  })
                }
              >
                <option value="preset">
                  {t("audio.targetPreset", { value: formatLufs(audio.targetLufs) })}
                </option>
                {TARGETS.map((target) => (
                  <option key={target} value={target}>
                    {t(target === -14 ? "audio.targetSocial" : "audio.targetLufs", {
                      value: formatLufs(target),
                    })}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <div
            role="group"
            aria-label={t("audio.compare")}
            className="grid grid-cols-2 overflow-hidden rounded-md border border-border"
          >
            {[true, false].map((before) => (
              <button
                key={String(before)}
                type="button"
                aria-pressed={bypass === before}
                disabled={audio.preview === null || inSequence}
                title={inSequence ? t("player.sequence.previewOnly") : undefined}
                onClick={() => setBypass(before)}
                className={cn(
                  "px-2 py-1 text-xs transition-colors duration-150 disabled:opacity-50",
                  bypass === before ? "bg-accent text-background" : "text-muted",
                )}
              >
                {before ? t("audio.before") : t("audio.after")}
              </button>
            ))}
          </div>
          {inSequence && <p className="text-xs text-muted">{t("player.sequence.previewOnly")}</p>}
          {audio.preview !== null ? (
            <>
              <Meter preview={audio.preview} bypass={bypass} target={audio.targetLufs} />
              <Summary preview={audio.preview} />
              <p className="text-xs text-muted">{t("audio.previewNote")}</p>
            </>
          ) : rendering !== null ? (
            <p className="text-xs text-muted" role="status">
              {t("audio.rendering", {
                percent: Math.round((rendering.progress ?? 0) * 100),
              })}
            </p>
          ) : failed ? (
            <div className="flex flex-col gap-2">
              <p className="text-xs text-danger" role="alert">
                {last?.status === "failed"
                  ? t("audio.failed", { detail: last.error ?? "" })
                  : t("audio.cancelled")}
              </p>
              <Button size="sm" variant="ghost" onClick={() => void renderVoicePreview(asset.id)}>
                <RotateCcw aria-hidden />
                {t("audio.retry")}
              </Button>
            </div>
          ) : (
            <p className="text-xs text-muted" role="status">
              {t("audio.waiting")}
            </p>
          )}
        </>
      )}
      <ExternalSound asset={asset} audio={audio} />
    </section>
  );
}
