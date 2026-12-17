import { Crosshair, Palette, RotateCcw, Trash2, ZoomIn } from "lucide-react";
import { useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  addFrameHold,
  addWordZoom,
  deleteFrameHold,
  deleteWordZoom,
  importLutFile,
  setColour,
  setFrameFormat,
  setFrameHold,
  setWordZoom,
  zoomMarkedWords,
  type ZoomChoice,
} from "@/lib/backend";
import { formatPrecise } from "@/lib/format";
import type { AssetView } from "@/lib/types";
import { useAppStore, useSequenceOnScreen } from "@/store/app";
import { useUiStore } from "@/store/ui";
import { playhead } from "@/store/playhead";

import { ASPECTS, NEUTRAL_COLOUR, type Colour, type Hold, type WordZoom } from "./types";

/** The names of the formats, by their proportion. */
const ASPECT_LABELS = {
  "9:16": "frame.format.9x16",
  "1:1": "frame.format.1x1",
  "4:5": "frame.format.4x5",
} as const;

const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";
/** How long a fixed framing added at the cursor lasts. */
const HOLD_MS = 2_000;
/** The scale of a zoom added by hand, as the automatic one of an impact. */
const DEFAULT_ZOOM: ZoomChoice = { scale: 1.25, style: "smooth", point: null };

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-xs font-semibold text-muted uppercase">{title}</h3>
      {children}
    </section>
  );
}

/**
 * A number typed in and sent when the field is left or Enter is pressed.
 * A value out of range is sent as typed: the backend refuses it with a
 * message, it is never clamped in silence (ADR 0020, items 12 and 18).
 */
function NumberField({
  label,
  value,
  step,
  unit,
  onCommit,
}: {
  label: string;
  value: number;
  step: number;
  unit: string;
  onCommit: (value: number) => void;
}) {
  const [text, setText] = useState<string | null>(null);
  const commit = (): void => {
    if (text === null) return;
    setText(null);
    // An emptied field changes nothing: `Number("")` would send a zero.
    if (text.trim() === "") return;
    const number = Number(text.replace(",", "."));
    if (Number.isFinite(number) && number !== value) onCommit(number);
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
        step={step}
        value={text ?? String(Math.round(value / step) * step)}
        onChange={(event) => setText(event.currentTarget.value)}
        onBlur={commit}
        onKeyDown={onKeyDown}
      />
    </label>
  );
}

/** A factor as the warnings say it: "1,78". */
function factor(value: number): string {
  return value.toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

function HoldRow({ asset, hold }: { asset: AssetView; hold: Hold }) {
  const { t } = useTranslation();
  const save = (change: Partial<Hold>): void => {
    const next = { ...hold, ...change };
    void setFrameHold(asset.id, hold.id, next.startMs, next.endMs, next.x, next.y);
  };
  return (
    <li className="flex flex-col gap-1 rounded-md border border-border p-2 text-xs">
      <div className="flex items-center gap-2">
        <Crosshair aria-hidden className="size-3.5 shrink-0 text-muted" />
        <span className="flex-1">
          {formatPrecise(hold.startMs)} – {formatPrecise(hold.endMs)}
        </span>
        <Button
          size="icon"
          variant="ghost"
          className="size-6"
          aria-label={t("frame.holds.delete", { at: formatPrecise(hold.startMs) })}
          title={t("frame.holds.delete", { at: formatPrecise(hold.startMs) })}
          onClick={() => void deleteFrameHold(asset.id, hold.id)}
        >
          <Trash2 aria-hidden />
        </Button>
      </div>
      <div className="grid grid-cols-4 gap-1">
        <NumberField
          label={t("frame.holds.start")}
          unit="s"
          step={0.1}
          value={hold.startMs / 1000}
          onCommit={(seconds) => save({ startMs: seconds * 1000 })}
        />
        <NumberField
          label={t("frame.holds.end")}
          unit="s"
          step={0.1}
          value={hold.endMs / 1000}
          onCommit={(seconds) => save({ endMs: seconds * 1000 })}
        />
        <NumberField
          label={t("frame.holds.x")}
          unit="%"
          step={1}
          value={hold.x * 100}
          onCommit={(x) => save({ x: x / 100 })}
        />
        <NumberField
          label={t("frame.holds.y")}
          unit="%"
          step={1}
          value={hold.y * 100}
          onCommit={(y) => save({ y: y / 100 })}
        />
      </div>
    </li>
  );
}

function ZoomRow({ asset, zoom }: { asset: AssetView; zoom: WordZoom }) {
  const { t } = useTranslation();
  const save = (change: Partial<ZoomChoice>): void => {
    void setWordZoom(asset.id, zoom.id, {
      scale: zoom.scale,
      style: zoom.style,
      point: zoom.point,
      ...change,
    });
  };
  return (
    <li className="flex flex-col gap-1 rounded-md border border-border p-2 text-xs">
      <div className="flex items-center gap-2">
        <ZoomIn aria-hidden className="size-3.5 shrink-0 text-muted" />
        <span className="min-w-0 flex-1 truncate">
          “{zoom.word}” · {formatPrecise(zoom.startMs)}
        </span>
        {zoom.auto && <span className="text-muted">{t("frame.zooms.auto")}</span>}
        <Button
          size="icon"
          variant="ghost"
          className="size-6"
          aria-label={t("frame.zooms.delete", { word: zoom.word })}
          title={t("frame.zooms.delete", { word: zoom.word })}
          onClick={() => void deleteWordZoom(asset.id, zoom.id)}
        >
          <Trash2 aria-hidden />
        </Button>
      </div>
      {zoom.cut && <p className="text-muted">{t("frame.zooms.cut")}</p>}
      {zoom.upscale !== null && (
        <p role="status" className="text-warning">
          {t("frame.zooms.upscale", { factor: factor(zoom.upscale) })}
        </p>
      )}
      <div className="grid grid-cols-2 gap-1">
        <NumberField
          label={t("frame.zooms.scale")}
          unit="×"
          step={0.01}
          value={zoom.scale}
          onCommit={(scale) => save({ scale })}
        />
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("frame.zooms.style")}</span>
          <select
            className={FIELD}
            value={zoom.style}
            onChange={(event) =>
              save({ style: event.currentTarget.value === "punch" ? "punch" : "smooth" })
            }
          >
            <option value="smooth">{t("frame.zooms.smooth")}</option>
            <option value="punch">{t("frame.zooms.punch")}</option>
          </select>
        </label>
      </div>
    </li>
  );
}

function ColourSection({ asset, colour }: { asset: AssetView; colour: Colour | null }) {
  const { t } = useTranslation();
  const frame = useAppStore((state) => state.frame);
  const current = colour ?? NEUTRAL_COLOUR;
  const save = (change: Partial<Colour>): void => {
    void setColour(asset.id, { ...current, ...change });
  };
  const importLut = async (): Promise<void> => {
    const lut = await importLutFile();
    if (lut !== null) save({ lut });
  };
  return (
    <Section title={t("frame.colour.title")}>
      <div className="flex items-center gap-2 text-xs">
        <Palette aria-hidden className="size-3.5 shrink-0 text-muted" />
        <span className="min-w-0 flex-1 truncate">
          {current.lut === null
            ? t("frame.colour.noLut")
            : t("frame.colour.lut", { title: current.lut.title, size: current.lut.size })}
        </span>
        <Button size="sm" variant="secondary" onClick={() => void importLut()}>
          {t("frame.colour.importLut")}
        </Button>
        {current.lut !== null && (
          <Button size="sm" variant="ghost" onClick={() => save({ lut: null })}>
            {t("frame.colour.removeLut")}
          </Button>
        )}
      </div>
      {frame?.hdr === true && (
        <p role="status" className="text-xs text-warning">
          {t("frame.colour.hdr")}
        </p>
      )}
      {frame?.missingLut !== null && frame?.missingLut !== undefined && (
        <p role="alert" className="text-xs text-danger">
          {t("frame.colour.missing", { title: frame.missingLut })}
        </p>
      )}
      <div className="grid grid-cols-2 gap-1 text-xs">
        {current.lut !== null && (
          <NumberField
            label={t("frame.colour.intensity")}
            unit="%"
            step={1}
            value={current.intensity}
            onCommit={(intensity) => save({ intensity })}
          />
        )}
        <NumberField
          label={t("frame.colour.exposure")}
          unit="EV"
          step={0.1}
          value={current.exposure}
          onCommit={(exposure) => save({ exposure })}
        />
        <NumberField
          label={t("frame.colour.contrast")}
          unit="−50 a +50"
          step={1}
          value={current.contrast}
          onCommit={(contrast) => save({ contrast })}
        />
        <NumberField
          label={t("frame.colour.saturation")}
          unit="%"
          step={1}
          value={current.saturation}
          onCommit={(saturation) => save({ saturation })}
        />
      </div>
      {colour !== null && (
        <Button
          size="sm"
          variant="ghost"
          className="self-start"
          onClick={() => void setColour(asset.id, null)}
        >
          <RotateCcw aria-hidden />
          {t("frame.colour.reset")}
        </Button>
      )}
    </Section>
  );
}

/** The "Imagem" tool: format, fixed framings, emphasis zooms and colour. */
export function ImagePanel({ asset }: { asset: AssetView }) {
  const { t } = useTranslation();
  const all = useAppStore((state) => state.frame);
  const frame = all !== null && all.assetId === asset.id ? all : null;
  const transcript = useAppStore((state) => state.transcript);
  const wholeFrame = useUiStore((state) => state.wholeFrame);
  const setWholeFrame = useUiStore((state) => state.setWholeFrame);
  // The window of the export is drawn over the player of one video only.
  const inSequence = useSequenceOnScreen();
  // Said under the zoom buttons when no word is under the cursor.
  const [noWord, setNoWord] = useState(false);
  if (frame === null) {
    return <p className="text-xs text-muted">{t("frame.loading")}</p>;
  }
  const format = frame.format?.aspect ?? null;
  const addHold = (): void => {
    const startMs = Math.round(playhead.seconds * 1000);
    void addFrameHold(asset.id, startMs, startMs + HOLD_MS, 0.5, 0.5);
  };
  // The word under the cursor, among those kept.
  const words = transcript !== null && transcript.assetId === asset.id ? transcript.words : [];
  const cursorMs = (): number => playhead.seconds * 1000;
  const addZoom = (): void => {
    const at = cursorMs();
    const word = words.find((word) => !word.removed && word.startMs <= at && at < word.endMs);
    setNoWord(word === undefined);
    if (word === undefined) return;
    void addWordZoom(asset.id, word.id, DEFAULT_ZOOM);
  };
  return (
    <div className="flex flex-col gap-4">
      <Section title={t("frame.format.title")}>
        <label className="flex flex-col gap-0.5 text-xs">
          <span className="text-muted">{t("frame.format.label")}</span>
          <select
            className={FIELD}
            value={format ?? "source"}
            onChange={(event) => {
              const value = event.currentTarget.value;
              void setFrameFormat(asset.id, value === "source" ? null : value);
            }}
          >
            <option value="source">{t("frame.format.source")}</option>
            {ASPECTS.map((aspect) => (
              <option key={aspect} value={aspect}>
                {t(ASPECT_LABELS[aspect])}
              </option>
            ))}
          </select>
        </label>
        <p className="text-xs text-muted">
          {t("frame.format.output", { width: frame.outputWidth, height: frame.outputHeight })}
        </p>
        {frame.effectiveAspect !== null && frame.effectiveAspect !== format && (
          <p className="text-xs text-muted">
            {t("frame.format.presetWins", { aspect: frame.effectiveAspect })}
          </p>
        )}
        {frame.windows.length > 0 && (
          <label
            className="flex items-center gap-2 text-xs"
            title={inSequence ? t("player.sequence.previewOnly") : undefined}
          >
            <input
              type="checkbox"
              checked={wholeFrame}
              disabled={inSequence}
              onChange={(event) => setWholeFrame(event.currentTarget.checked)}
            />
            {t("frame.whole.label")}
          </label>
        )}
        {frame.windows.length > 0 && inSequence && (
          <p className="text-xs text-muted">{t("player.sequence.previewOnly")}</p>
        )}
        {frame.formatUpscale !== null && (
          <p role="status" className="text-xs text-warning">
            {t("frame.format.upscale", { factor: factor(frame.formatUpscale) })}
          </p>
        )}
      </Section>
      <Section title={t("frame.holds.title")}>
        {format === null ? (
          <p className="text-xs text-muted">{t("frame.holds.needFormat")}</p>
        ) : (
          <>
            <Button size="sm" variant="secondary" className="self-start" onClick={addHold}>
              {t("frame.holds.add")}
            </Button>
            {frame.holds.length === 0 ? (
              <p className="text-xs text-muted">{t("frame.holds.empty")}</p>
            ) : (
              <ul className="flex flex-col gap-1">
                {frame.holds.map((hold) => (
                  <HoldRow key={hold.id} asset={asset} hold={hold} />
                ))}
              </ul>
            )}
          </>
        )}
      </Section>
      <Section title={t("frame.zooms.title")}>
        <div className="flex flex-wrap gap-1">
          <Button size="sm" variant="secondary" onClick={() => void zoomMarkedWords(asset.id)}>
            {t("frame.zooms.marked")}
          </Button>
          <Button size="sm" variant="secondary" disabled={words.length === 0} onClick={addZoom}>
            {t("frame.zooms.add")}
          </Button>
        </div>
        {words.length === 0 && <p className="text-xs text-muted">{t("frame.zooms.needWords")}</p>}
        {noWord && (
          <p role="status" className="text-xs text-muted">
            {t("frame.zooms.noWord")}
          </p>
        )}
        {frame.zooms.length === 0 ? (
          <p className="text-xs text-muted">{t("frame.zooms.empty")}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {frame.zooms.map((zoom) => (
              <ZoomRow key={zoom.id} asset={asset} zoom={zoom} />
            ))}
          </ul>
        )}
      </Section>
      <ColourSection asset={asset} colour={frame.colour} />
    </div>
  );
}
