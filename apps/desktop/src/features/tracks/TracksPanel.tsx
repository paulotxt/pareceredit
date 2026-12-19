import { Film, Image, Music, RotateCcw, Trash2 } from "lucide-react";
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

import { DuckingFields, FIELD, MusicRow, NumberField, times, type MusicActions } from "./fields";
import { SequenceOverlays } from "./SequenceOverlays";
import { SequenceMusic } from "./SequenceMusic";
import { removedStretches, toOutput } from "./timemap";
import type { OverlayClip, Tracks } from "./types";

/** Overlay layers the user can choose (`ae-tracks`, `MAX_LAYER`). */
const LAYERS = [0, 1, 2, 3] as const;

function videoMusic(asset: AssetView): MusicActions {
  return {
    remove: (id) => void deleteMusic(asset.id, id),
    volume: (id, volumeDb) => void setMusicVolume(asset.id, id, volumeDb),
    fades: (id, fadeInMs, fadeOutMs) => void setMusicFades(asset.id, id, fadeInMs, fadeOutMs),
    ducked: (id, ducked) => void setMusicDucked(asset.id, id, ducked),
  };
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
  const adjusted = tracks.regions.filter((region) => region.adjusted);
  const ducked = tracks.music.some((clip) => clip.ducked);
  return (
    <section aria-labelledby="ducking-title" className="flex flex-col gap-2 text-xs">
      <h3 id="ducking-title" className="font-semibold">
        {t("tracks.ducking.title")}
      </h3>
      <DuckingFields
        ducking={tracks.ducking}
        onChange={(next) => void setDucking(asset.id, next)}
      />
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
      {inSequence && <SequenceMusic />}
      {inSequence && <SequenceOverlays />}
      {inSequence && <p className="text-xs text-muted">{t("tracks.inSequence")}</p>}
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
              <MusicRow key={clip.id} clip={clip} actions={videoMusic(asset)} />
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
