import { Music, Trash2 } from "lucide-react";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { formatPrecise } from "@/lib/format";

import type { MusicClip, Tracks } from "./types";

/**
 * The fields shared by the music of a video and the music of the sequence
 * (ADR 0025, item 18).
 */

export const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";

/**
 * A number typed in and sent when the field is left or Enter is pressed:
 * one command per change, not one per keystroke.
 */
export function NumberField({
  label,
  value,
  min,
  max,
  step = 1,
  unit,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit: string;
  onCommit: (value: number) => void;
}) {
  const [text, setText] = useState<string | null>(null);
  const commit = (): void => {
    if (text === null) return;
    setText(null);
    // An emptied field changes nothing: `Number("")` would be a zero, then
    // the low end of the range.
    if (text.trim() === "") return;
    const number = Number(text.replace(",", "."));
    if (!Number.isFinite(number)) return;
    const clamped = Math.min(max, Math.max(min, number));
    if (clamped !== value) onCommit(clamped);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>): void => {
    if (event.key === "Enter") commit();
    if (event.key === "Escape") setText(null);
  };
  return (
    <label className="flex flex-col gap-0.5">
      <span className="text-muted">
        {label} ({unit})
      </span>
      <input
        className={FIELD}
        type="number"
        inputMode="decimal"
        min={min}
        max={max}
        step={step}
        value={text ?? String(Math.round(value / step) * step)}
        onChange={(event) => setText(event.currentTarget.value)}
        onBlur={commit}
        onKeyDown={onKeyDown}
      />
    </label>
  );
}

export function times(clip: { startMs: number; endMs: number }): string {
  return `${formatPrecise(clip.startMs)} – ${formatPrecise(clip.endMs)}`;
}

/** What a row of music does: on a video's music, or on the sequence's. */
export interface MusicActions {
  remove: (id: number) => void;
  volume: (id: number, volumeDb: number) => void;
  fades: (id: number, fadeInMs: number, fadeOutMs: number) => void;
  ducked: (id: number, ducked: boolean) => void;
}

/** One piece of music and its settings; `children` adds fields of its own. */
export function MusicRow({
  clip,
  actions,
  children,
}: {
  clip: MusicClip;
  actions: MusicActions;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <li className="flex flex-col gap-1 rounded-md border border-border p-2 text-xs">
      <div className="flex items-center gap-2">
        <Music aria-hidden className="size-3.5 shrink-0 text-muted" />
        <span className="min-w-0 flex-1 truncate" title={clip.path}>
          {clip.name}
        </span>
        {clip.bpm !== null && (
          <span className="text-muted">{t("tracks.music.bpm", { bpm: Math.round(clip.bpm) })}</span>
        )}
        <span className="text-muted">{times(clip)}</span>
        <Button
          size="icon"
          variant="ghost"
          className="size-6"
          aria-label={t("tracks.music.delete", { name: clip.name })}
          title={t("tracks.music.delete", { name: clip.name })}
          onClick={() => actions.remove(clip.id)}
        >
          <Trash2 aria-hidden />
        </Button>
      </div>
      {clip.missing && (
        <p role="status" className="text-danger">
          {t("tracks.missing", { path: clip.path })}
        </p>
      )}
      <div className="grid grid-cols-3 gap-1">
        {children}
        <NumberField
          label={t("tracks.music.volume")}
          unit="dB"
          value={clip.volumeDb}
          min={-40}
          max={6}
          step={0.5}
          onCommit={(volume) => actions.volume(clip.id, volume)}
        />
        <NumberField
          label={t("tracks.music.fadeIn")}
          unit="ms"
          value={clip.fadeInMs}
          min={0}
          max={10_000}
          step={50}
          onCommit={(fade) => actions.fades(clip.id, fade, clip.fadeOutMs)}
        />
        <NumberField
          label={t("tracks.music.fadeOut")}
          unit="ms"
          value={clip.fadeOutMs}
          min={0}
          max={10_000}
          step={50}
          onCommit={(fade) => actions.fades(clip.id, clip.fadeInMs, fade)}
        />
      </div>
      <label className="flex items-center gap-1">
        <input
          type="checkbox"
          checked={clip.ducked}
          onChange={(event) => actions.ducked(clip.id, event.currentTarget.checked)}
        />
        {t("tracks.music.ducked")}
      </label>
    </li>
  );
}

/** The settings of a ducking: on or off, depth, attack and release. */
export function DuckingFields({
  ducking,
  onChange,
}: {
  ducking: Tracks["ducking"];
  onChange: (ducking: Tracks["ducking"]) => void;
}) {
  const { t } = useTranslation();
  const change = (update: Partial<Tracks["ducking"]>) => onChange({ ...ducking, ...update });
  return (
    <>
      <label className="flex items-center gap-1">
        <input
          type="checkbox"
          checked={ducking.enabled}
          onChange={(event) => change({ enabled: event.currentTarget.checked })}
        />
        {t("tracks.ducking.enabled")}
      </label>
      <div className="grid grid-cols-3 gap-1">
        <NumberField
          label={t("tracks.ducking.depth")}
          unit="dB"
          value={ducking.depthDb}
          min={6}
          max={30}
          onCommit={(depthDb) => change({ depthDb })}
        />
        <NumberField
          label={t("tracks.ducking.attack")}
          unit="ms"
          value={ducking.attackMs}
          min={50}
          max={2000}
          step={10}
          onCommit={(attackMs) => change({ attackMs })}
        />
        <NumberField
          label={t("tracks.ducking.release")}
          unit="ms"
          value={ducking.releaseMs}
          min={50}
          max={2000}
          step={10}
          onCommit={(releaseMs) => change({ releaseMs })}
        />
      </div>
    </>
  );
}
