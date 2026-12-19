import { Image, Trash2, Type } from "lucide-react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { useCaptionTemplatesState } from "@/features/captions/CaptionsPanel";
import { parseTemplate, templateLabel } from "@/features/captions/template";
import { overlayLabel, SEQUENCE_LAYERS } from "@/features/timeline/sequenceOverlayLane";
import {
  addSequenceImage,
  addSequenceText,
  deleteSequenceOverlay,
  pickSequencePicture,
  setSequenceOverlayFades,
  setSequenceOverlayPlacement,
  setSequenceOverlaySpan,
  setSequenceOverlayText,
} from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { sequencePlayhead } from "@/store/playhead";

import { FIELD, NumberField, times } from "./fields";
import type { SequenceOverlayClip } from "./types";

/** The longest text, as `ae-tracks` (`TEXT_MAX_CHARS`). */
const TEXT_MAX_CHARS = 500;
/** The size of a text, as a fraction of the height of the frame (`ae-tracks`). */
const TEXT_MIN_SIZE = 0.02;
const TEXT_MAX_SIZE = 0.2;
const LAYERS = Array.from({ length: SEQUENCE_LAYERS }, (_, layer) => layer);

/**
 * The overlays of the sequence (ADR 0031, item 16): a picture or a text
 * over every clip, added at the cursor of the sequence; the one chosen here
 * or on its lane of the timeline shows its form.
 */
export function SequenceOverlays() {
  const { t } = useTranslation();
  const tracks = useAppStore((state) => state.sequenceTracks);
  const chosen = useAppStore((state) => state.sequenceOverlaySelected);
  const choose = useAppStore((state) => state.selectSequenceOverlay);
  const [text, setText] = useState("");
  const overlays = tracks?.overlays ?? [];
  const selected = overlays.find((overlay) => overlay.id === chosen) ?? null;

  const addPicture = async (): Promise<void> => {
    const path = await pickSequencePicture();
    if (path !== null) void addSequenceImage(path, sequencePlayhead.us / 1000);
  };
  const addText = async (): Promise<void> => {
    const content = text.trim();
    if (content === "") return;
    const added = await addSequenceText(content, sequencePlayhead.us / 1000);
    if (added !== null) setText("");
  };

  return (
    <section aria-labelledby="sequence-overlays-title" className="flex flex-col gap-2 text-xs">
      <div className="flex items-center justify-between gap-2">
        <h3 id="sequence-overlays-title" className="font-semibold">
          {t("tracks.sequenceOverlay.title")}
        </h3>
        <Button
          size="sm"
          variant="ghost"
          disabled={tracks === null}
          onClick={() => void addPicture()}
        >
          <Image aria-hidden />
          {t("tracks.sequenceOverlay.addImage")}
        </Button>
      </div>
      <p className="text-muted">{t("tracks.sequenceOverlay.hint")}</p>
      <div className="flex items-end gap-1">
        <label className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="text-muted">{t("tracks.sequenceOverlay.newText")}</span>
          <input
            className={FIELD}
            value={text}
            maxLength={TEXT_MAX_CHARS}
            onChange={(event) => setText(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") void addText();
            }}
          />
        </label>
        <Button
          size="sm"
          variant="ghost"
          disabled={tracks === null || text.trim() === ""}
          onClick={() => void addText()}
        >
          <Type aria-hidden />
          {t("tracks.sequenceOverlay.addText")}
        </Button>
      </div>
      {tracks !== null && overlays.length === 0 && (
        <p className="text-muted">{t("tracks.sequenceOverlay.empty")}</p>
      )}
      {overlays.length > 0 && (
        <ul aria-label={t("tracks.sequenceOverlay.list")} className="flex flex-col gap-1">
          {overlays.map((overlay) => (
            <OverlayItem
              key={overlay.id}
              overlay={overlay}
              chosen={overlay.id === chosen}
              onChoose={() => choose(overlay.id === chosen ? null : overlay.id)}
            />
          ))}
        </ul>
      )}
      {selected !== null && <OverlayForm key={selected.id} overlay={selected} />}
    </section>
  );
}

function OverlayItem({
  overlay,
  chosen,
  onChoose,
}: {
  overlay: SequenceOverlayClip;
  chosen: boolean;
  onChoose: () => void;
}) {
  const { t } = useTranslation();
  const name = overlayLabel(overlay);
  const Icon = overlay.image !== null ? Image : Type;
  return (
    <li
      className={`flex flex-col gap-1 rounded-md border p-1 ${chosen ? "border-accent" : "border-border"}`}
    >
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
          aria-pressed={chosen}
          aria-label={t("tracks.sequenceOverlay.choose", { name })}
          onClick={onChoose}
        >
          <Icon aria-hidden className="size-3.5 shrink-0 text-muted" />
          <span className="min-w-0 flex-1 truncate" title={overlay.image?.path ?? name}>
            {name}
          </span>
          <span className="text-muted">{times(overlay)}</span>
        </button>
        <Button
          size="icon"
          variant="ghost"
          className="size-6"
          aria-label={t("tracks.sequenceOverlay.delete", { name })}
          title={t("tracks.sequenceOverlay.delete", { name })}
          onClick={() => void deleteSequenceOverlay(overlay.id)}
        >
          <Trash2 aria-hidden />
        </Button>
      </div>
      {overlay.image?.missing === true && (
        <p role="status" className="text-danger">
          {t("tracks.missing", { path: overlay.image.path })}
        </p>
      )}
    </li>
  );
}

/** The settings of the overlay chosen: its time, its fades, its place and its text. */
function OverlayForm({ overlay }: { overlay: SequenceOverlayClip }) {
  const { t } = useTranslation();
  const lengthMs = useAppStore((state) => (state.sequence?.durationUs ?? 0) / 1000);
  const place = (
    change: Partial<Pick<SequenceOverlayClip, "x" | "y" | "width" | "opacity" | "layer">>,
  ): void => void setSequenceOverlayPlacement(overlay, change);
  const span = (change: { startMs?: number; endMs?: number }): void =>
    void setSequenceOverlaySpan(overlay.id, {
      startMs: change.startMs ?? overlay.startMs,
      endMs: change.endMs ?? overlay.endMs,
    });
  const end = Math.max(overlay.endMs, Math.floor(lengthMs));
  return (
    <div
      role="group"
      aria-label={overlayLabel(overlay)}
      className="flex flex-col gap-1 rounded-md border border-border p-2"
    >
      <div className="grid grid-cols-3 gap-1">
        <NumberField
          label={t("tracks.sequenceOverlay.start")}
          unit="ms"
          value={overlay.startMs}
          min={0}
          max={Math.max(0, overlay.endMs - 100)}
          step={100}
          onCommit={(startMs) => span({ startMs })}
        />
        <NumberField
          label={t("tracks.sequenceOverlay.end")}
          unit="ms"
          value={overlay.endMs}
          min={overlay.startMs + 100}
          max={end}
          step={100}
          onCommit={(endMs) => span({ endMs })}
        />
        <NumberField
          label={t("tracks.sequenceOverlay.opacity")}
          unit="%"
          value={overlay.opacity * 100}
          min={0}
          max={100}
          step={5}
          onCommit={(opacity) => place({ opacity: opacity / 100 })}
        />
        <NumberField
          label={t("tracks.sequenceOverlay.fadeIn")}
          unit="ms"
          value={overlay.fadeInMs}
          min={0}
          max={10_000}
          step={50}
          onCommit={(fade) => void setSequenceOverlayFades(overlay.id, fade, overlay.fadeOutMs)}
        />
        <NumberField
          label={t("tracks.sequenceOverlay.fadeOut")}
          unit="ms"
          value={overlay.fadeOutMs}
          min={0}
          max={10_000}
          step={50}
          onCommit={(fade) => void setSequenceOverlayFades(overlay.id, overlay.fadeInMs, fade)}
        />
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("tracks.sequenceOverlay.layer")}</span>
          <select
            className={FIELD}
            value={overlay.layer}
            onChange={(event) => place({ layer: Number(event.currentTarget.value) })}
          >
            {LAYERS.map((layer) => (
              <option key={layer} value={layer}>
                {t("tracks.overlay.layerName", { layer: layer + 1 })}
              </option>
            ))}
          </select>
        </label>
        {overlay.image !== null && (
          <NumberField
            label={t("tracks.sequenceOverlay.x")}
            unit="%"
            value={overlay.x * 100}
            min={0}
            max={100}
            onCommit={(x) => place({ x: x / 100 })}
          />
        )}
        <NumberField
          label={t(
            overlay.text !== null ? "tracks.sequenceOverlay.baseY" : "tracks.sequenceOverlay.y",
          )}
          unit="%"
          value={overlay.y * 100}
          min={0}
          max={100}
          onCommit={(y) => place({ y: y / 100 })}
        />
        <NumberField
          label={t("tracks.sequenceOverlay.width")}
          unit="%"
          value={overlay.width * 100}
          min={2}
          max={100}
          onCommit={(width) => place({ width: width / 100 })}
        />
      </div>
      {overlay.text !== null && <TextFields overlay={overlay} text={overlay.text} />}
    </div>
  );
}

function TextFields({
  overlay,
  text,
}: {
  overlay: SequenceOverlayClip;
  text: NonNullable<SequenceOverlayClip["text"]>;
}) {
  const { t } = useTranslation();
  const { templates, failed } = useCaptionTemplatesState();
  const choices = useMemo(
    () =>
      (templates ?? []).map((json) => {
        const template = parseTemplate(json);
        return { id: template.id, label: templateLabel(template) };
      }),
    [templates],
  );
  // What is typed and not applied yet; `null` shows the text as it is.
  const [draft, setDraft] = useState<string | null>(null);
  const content = draft ?? text.content;
  const change = (next: Partial<NonNullable<SequenceOverlayClip["text"]>>): void =>
    void setSequenceOverlayText(overlay.id, { ...text, ...next });
  return (
    <div className="flex flex-col gap-1">
      <label className="flex flex-col gap-0.5">
        <span className="text-muted">{t("tracks.sequenceOverlay.content")}</span>
        <textarea
          className="min-h-14 w-full rounded-sm border border-border bg-background px-1 text-xs"
          value={content}
          maxLength={TEXT_MAX_CHARS}
          onChange={(event) => setDraft(event.currentTarget.value)}
        />
      </label>
      <div className="flex justify-end">
        <Button
          size="sm"
          variant="ghost"
          disabled={content.trim() === "" || content === text.content}
          onClick={() => {
            setDraft(null);
            change({ content });
          }}
        >
          {t("tracks.sequenceOverlay.apply")}
        </Button>
      </div>
      <div className="grid grid-cols-2 gap-1">
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("tracks.sequenceOverlay.template")}</span>
          <select
            className={FIELD}
            value={text.template}
            disabled={templates === null}
            onChange={(event) => change({ template: event.currentTarget.value })}
          >
            {!choices.some((choice) => choice.id === text.template) && (
              <option value={text.template}>{text.template}</option>
            )}
            {choices.map((choice) => (
              <option key={choice.id} value={choice.id}>
                {choice.label}
              </option>
            ))}
          </select>
        </label>
        <NumberField
          label={t("tracks.sequenceOverlay.size")}
          unit="%"
          value={text.size * 100}
          min={TEXT_MIN_SIZE * 100}
          max={TEXT_MAX_SIZE * 100}
          step={0.5}
          onCommit={(size) => change({ size: size / 100 })}
        />
      </div>
      {failed && (
        <p role="status" className="text-warning">
          {t("tracks.sequenceOverlay.templatesFailed")}
        </p>
      )}
    </div>
  );
}
