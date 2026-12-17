import { Film, Image, Music, RotateCcw, Trash2 } from "lucide-react";
import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  addMusic,
  addOverlay,
  adjustDuckRegion,
  deleteMusic,
  deleteOverlay,
  pickMusicFile,
  pickOverlayFile,
  setDucking,
  setMusicDucked,
  setMusicFades,
  setMusicVolume,
  setOverlayPlacement,
} from "@/lib/backend";
import { formatPrecise } from "@/lib/format";
import type { AssetView } from "@/lib/types";
import { useAppStore, useSequenceOnScreen } from "@/store/app";
import { playhead } from "@/store/playhead";

import { removedStretches, toOutput } from "./timemap";
import type { MusicClip, OverlayClip, Tracks } from "./types";

const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";
/** Overlay layers the user can choose (`ae-tracks`, `MAX_LAYER`). */
const LAYERS = [0, 1, 2, 3] as const;

/**
 * A number typed in and sent when the field is left or Enter is pressed:
 * one command per change, not one per keystroke.
 */
function NumberField({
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

function times(clip: { startMs: number; endMs: number }): string {
  return `${formatPrecise(clip.startMs)} – ${formatPrecise(clip.endMs)}`;
}

function MusicRow({ asset, clip }: { asset: AssetView; clip: MusicClip }) {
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
          onClick={() => void deleteMusic(asset.id, clip.id)}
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
        <NumberField
          label={t("tracks.music.volume")}
          unit="dB"
          value={clip.volumeDb}
          min={-40}
          max={6}
          step={0.5}
          onCommit={(volume) => void setMusicVolume(asset.id, clip.id, volume)}
        />
        <NumberField
          label={t("tracks.music.fadeIn")}
          unit="ms"
          value={clip.fadeInMs}
          min={0}
          max={10_000}
          step={50}
          onCommit={(fade) => void setMusicFades(asset.id, clip.id, fade, clip.fadeOutMs)}
        />
        <NumberField
          label={t("tracks.music.fadeOut")}
          unit="ms"
          value={clip.fadeOutMs}
          min={0}
          max={10_000}
          step={50}
          onCommit={(fade) => void setMusicFades(asset.id, clip.id, clip.fadeInMs, fade)}
        />
      </div>
      <label className="flex items-center gap-1">
        <input
          type="checkbox"
          checked={clip.ducked}
          onChange={(event) => void setMusicDucked(asset.id, clip.id, event.currentTarget.checked)}
        />
        {t("tracks.music.ducked")}
      </label>
    </li>
  );
}

function OverlayRow({ asset, clip }: { asset: AssetView; clip: OverlayClip }) {
  const { t } = useTranslation();
  const place = (change: Partial<Pick<OverlayClip, "x" | "y" | "width" | "opacity" | "layer">>) =>
    void setOverlayPlacement(asset.id, clip.id, {
      x: clip.x,
      y: clip.y,
      width: clip.width,
      opacity: clip.opacity,
      layer: clip.layer,
      ...change,
    });
  const Icon = clip.image ? Image : Film;
  return (
    <li className="flex flex-col gap-1 rounded-md border border-border p-2 text-xs">
      <div className="flex items-center gap-2">
        <Icon aria-hidden className="size-3.5 shrink-0 text-muted" />
        <span className="min-w-0 flex-1 truncate" title={clip.path}>
          {clip.name}
        </span>
        <span className="text-muted">{times(clip)}</span>
        <Button
          size="icon"
          variant="ghost"
          className="size-6"
          aria-label={t("tracks.overlay.delete", { name: clip.name })}
          title={t("tracks.overlay.delete", { name: clip.name })}
          onClick={() => void deleteOverlay(asset.id, clip.id)}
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
        <NumberField
          label={t("tracks.overlay.x")}
          unit="%"
          value={clip.x * 100}
          min={0}
          max={100}
          onCommit={(x) => place({ x: x / 100 })}
        />
        <NumberField
          label={t("tracks.overlay.y")}
          unit="%"
          value={clip.y * 100}
          min={0}
          max={100}
          onCommit={(y) => place({ y: y / 100 })}
        />
        <NumberField
          label={t("tracks.overlay.width")}
          unit="%"
          value={clip.width * 100}
          min={2}
          max={100}
          onCommit={(width) => place({ width: width / 100 })}
        />
        <NumberField
          label={t("tracks.overlay.opacity")}
          unit="%"
          value={clip.opacity * 100}
          min={0}
          max={100}
          step={5}
          onCommit={(opacity) => place({ opacity: opacity / 100 })}
        />
        <label className="col-span-2 flex flex-col gap-0.5">
          <span className="text-muted">{t("tracks.overlay.layer")}</span>
          <select
            className={FIELD}
            value={clip.layer}
            onChange={(event) => place({ layer: Number(event.currentTarget.value) })}
          >
            {LAYERS.map((layer) => (
              <option key={layer} value={layer}>
                {t("tracks.overlay.layerName", { layer: layer + 1 })}
              </option>
            ))}
          </select>
        </label>
      </div>
    </li>
  );
}

function DuckingSection({ asset, tracks }: { asset: AssetView; tracks: Tracks }) {
  const { t } = useTranslation();
  const ducking = tracks.ducking;
  const change = (update: Partial<Tracks["ducking"]>) =>
    void setDucking(asset.id, { ...ducking, ...update });
  const adjusted = tracks.regions.filter((region) => region.adjusted);
  const ducked = tracks.music.some((clip) => clip.ducked);
  return (
    <section aria-labelledby="ducking-title" className="flex flex-col gap-2 text-xs">
      <h3 id="ducking-title" className="font-semibold">
        {t("tracks.ducking.title")}
      </h3>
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
      {tracks.waitingForAnalysis && ducked ? (
        <p role="status" className="text-warning">
          {t("tracks.ducking.waiting")}
        </p>
      ) : (
        <p className="text-muted">
          {t("tracks.ducking.regions", { count: tracks.regions.length })}
        </p>
      )}
      <p className="text-muted">{t("tracks.ducking.hint")}</p>
      {adjusted.length > 0 && (
        <ul aria-label={t("tracks.ducking.adjusted")} className="flex flex-col gap-1">
          {adjusted.map((region) => (
            <li key={region.sourceAtUs} className="flex items-center gap-2">
              <span className="flex-1">
                {formatPrecise(region.speechStartMs)}:{" "}
                {region.depthDb <= 0
                  ? t("tracks.ducking.off")
                  : t("tracks.ducking.depthValue", { depth: Math.round(region.depthDb) })}
              </span>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void adjustDuckRegion(asset.id, region.sourceAtUs, "default")}
              >
                <RotateCcw aria-hidden />
                {t("tracks.ducking.reset")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * The music, its ducking and the overlays of one video (Sprint 8). Pieces
 * are added where the playhead is, on the edited timeline; the timeline
 * moves, trims and deletes them.
 */
export function TracksPanel({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const allTracks = useAppStore((state) => state.tracks);
  const tracks = allTracks !== null && allTracks.assetId === asset.id ? allTracks : null;
  const allEdits = useAppStore((state) => state.edits);
  // The export of the sequence leaves these out (ADR 0025, item 17).
  const inSequence = useSequenceOnScreen();
  const operations = allEdits !== null && allEdits.assetId === asset.id ? allEdits.operations : [];
  /** Where the playhead is on the edited timeline. */
  const here = (): number => toOutput(removedStretches(operations), playhead.seconds * 1000);
  const add = async (kind: "music" | "overlay"): Promise<void> => {
    const path = kind === "music" ? await pickMusicFile() : await pickOverlayFile();
    if (path === null) return;
    if (kind === "music") await addMusic(asset.id, path, here());
    else await addOverlay(asset.id, path, here());
  };
  return (
    <section aria-labelledby="tracks-title" className="flex flex-col gap-3">
      <div className="flex items-baseline justify-between gap-2">
        <h2 id="tracks-title" className="text-sm font-semibold">
          {t("tracks.title")}
        </h2>
        <span role="status" className="text-xs text-muted">
          {tracks === null
            ? t("tracks.loading")
            : t("tracks.count", { music: tracks.music.length, overlays: tracks.overlays.length })}
        </span>
      </div>
      <p className="text-xs text-muted">{t("tracks.hint")}</p>
      {inSequence && (
        <p role="status" className="text-xs text-warning">
          {t("tracks.outOfSequence")}
        </p>
      )}
      {tracks?.inOnedrive === true && (
        <p role="status" className="text-xs text-warning">
          {t("tracks.onedrive")}
        </p>
      )}
      <section aria-labelledby="music-title" className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <h3 id="music-title" className="text-xs font-semibold">
            {t("tracks.music.title")}
          </h3>
          <Button
            size="sm"
            variant="ghost"
            disabled={tracks === null}
            onClick={() => void add("music")}
          >
            <Music aria-hidden />
            {t("tracks.music.add")}
          </Button>
        </div>
        {tracks !== null && tracks.music.length === 0 && (
          <p className="text-xs text-muted">{t("tracks.music.empty")}</p>
        )}
        {tracks !== null && tracks.music.length > 0 && (
          <ul aria-label={t("tracks.music.list")} className="flex flex-col gap-1">
            {tracks.music.map((clip) => (
              <MusicRow key={clip.id} asset={asset} clip={clip} />
            ))}
          </ul>
        )}
      </section>
      {tracks !== null && <DuckingSection asset={asset} tracks={tracks} />}
      <section aria-labelledby="overlays-title" className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <h3 id="overlays-title" className="text-xs font-semibold">
            {t("tracks.overlay.title")}
          </h3>
          <Button
            size="sm"
            variant="ghost"
            disabled={tracks === null}
            onClick={() => void add("overlay")}
          >
            <Film aria-hidden />
            {t("tracks.overlay.add")}
          </Button>
        </div>
        {tracks !== null && tracks.overlays.length === 0 && (
          <p className="text-xs text-muted">{t("tracks.overlay.empty")}</p>
        )}
        {tracks !== null && tracks.overlays.length > 0 && (
          <ul aria-label={t("tracks.overlay.list")} className="flex flex-col gap-1">
            {tracks.overlays.map((clip) => (
              <OverlayRow key={clip.id} asset={asset} clip={clip} />
            ))}
          </ul>
        )}
      </section>
    </section>
  );
}
