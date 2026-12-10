import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import {
  ENTRY_ONLY,
  EFFECTS,
  opaque,
  withRgb,
  type BackgroundShape,
  type Effect,
  type HighlightKind,
  type Style,
  type Template,
} from "./template";

const WEIGHTS = [400, 500, 600, 700, 800] as const;
const FIELD = "h-7 rounded-sm border border-border bg-background px-1 text-xs";

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex items-center justify-between gap-2 text-xs">
      <span className="text-muted">{label}</span>
      {children}
    </label>
  );
}

function Color({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <Row label={label}>
      <input
        type="color"
        aria-label={label}
        value={opaque(value)}
        onChange={(event) => onChange(withRgb(value, event.target.value))}
        className="h-7 w-12 rounded-sm border border-border bg-background"
      />
    </Row>
  );
}

function Percent({
  label,
  value,
  min,
  max,
  step,
  onChange,
}: {
  label: string;
  /** A fraction. */
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
}) {
  return (
    <Row label={label}>
      <span className="flex items-center gap-2">
        <input
          type="range"
          aria-label={label}
          min={min}
          max={max}
          step={step}
          value={Math.round(value * 1000) / 10}
          onChange={(event) => onChange(Number(event.target.value) / 100)}
          className="w-28 accent-accent"
        />
        <span className="w-10 text-right font-mono">{(value * 100).toFixed(1)}%</span>
      </span>
    </Row>
  );
}

/**
 * The look of the subtitles: the font, colours, background, highlight and
 * position. Every change goes back whole; the Rust side checks the ranges.
 */
export function StyleEditor({
  style,
  families,
  onChange,
}: {
  style: Style;
  /** Font families available: those that ship with the app and the imported ones. */
  families: readonly string[];
  onChange: (style: Style) => void;
}) {
  const { t } = useTranslation();
  const set = (patch: Partial<Style>): void => onChange({ ...style, ...patch });
  const choices = families.includes(style.font_family)
    ? families
    : [style.font_family, ...families];
  const background = style.background ?? null;
  const highlight = style.highlight ?? null;

  return (
    <div className="flex flex-col gap-2">
      <Row label={t("captions.style.font")}>
        <select
          className={FIELD}
          value={style.font_family}
          onChange={(event) => set({ font_family: event.target.value })}
        >
          {choices.map((family) => (
            <option key={family} value={family}>
              {family}
            </option>
          ))}
        </select>
      </Row>
      <Row label={t("captions.style.weight")}>
        <select
          className={FIELD}
          value={style.font_weight}
          onChange={(event) => set({ font_weight: Number(event.target.value) })}
        >
          {(WEIGHTS.includes(style.font_weight as (typeof WEIGHTS)[number])
            ? WEIGHTS
            : [style.font_weight, ...WEIGHTS]
          ).map((weight) => (
            <option key={weight} value={weight}>
              {weight}
            </option>
          ))}
        </select>
      </Row>
      <Percent
        label={t("captions.style.size")}
        value={style.font_size}
        min={2}
        max={15}
        step={0.5}
        onChange={(font_size) => set({ font_size })}
      />
      <Color
        label={t("captions.style.color")}
        value={style.color}
        onChange={(color) => set({ color })}
      />
      <Row label={t("captions.style.uppercase")}>
        <input
          type="checkbox"
          checked={style.uppercase === true}
          onChange={(event) => set({ uppercase: event.target.checked })}
          className="accent-accent"
        />
      </Row>
      <Row label={t("captions.style.background")}>
        <select
          className={FIELD}
          value={background?.shape ?? "none"}
          onChange={(event) => {
            const shape = event.target.value as BackgroundShape | "none";
            set({
              background:
                shape === "none"
                  ? null
                  : {
                      shape,
                      color: background?.color ?? "#000000B3",
                      padding: background?.padding ?? 0.3,
                    },
            });
          }}
        >
          <option value="none">{t("captions.style.none")}</option>
          <option value="box">{t("captions.style.box")}</option>
          <option value="pill">{t("captions.style.pill")}</option>
        </select>
      </Row>
      {background !== null && (
        <Color
          label={t("captions.style.backgroundColor")}
          value={background.color}
          onChange={(color) => set({ background: { ...background, color } })}
        />
      )}
      <Row label={t("captions.style.highlight")}>
        <select
          className={FIELD}
          value={highlight?.kind ?? "none"}
          onChange={(event) => {
            const kind = event.target.value as HighlightKind | "none";
            set({
              highlight:
                kind === "none"
                  ? null
                  : {
                      kind,
                      color: highlight?.color ?? "#ADADFB",
                      scale:
                        kind === "scale"
                          ? Math.max(1.15, highlight?.scale ?? 1)
                          : (highlight?.scale ?? 1),
                      text_color: highlight?.text_color ?? null,
                    },
            });
          }}
        >
          <option value="none">{t("captions.style.none")}</option>
          <option value="color">{t("captions.style.highlightColor")}</option>
          <option value="scale">{t("captions.style.highlightScale")}</option>
          <option value="background">{t("captions.style.highlightBackground")}</option>
        </select>
      </Row>
      {highlight !== null && (
        <Color
          label={t("captions.style.highlightTint")}
          value={highlight.color}
          onChange={(color) => set({ highlight: { ...highlight, color } })}
        />
      )}
      <Row label={t("captions.style.align")}>
        <select
          className={FIELD}
          value={style.position.align}
          onChange={(event) =>
            set({
              position: {
                ...style.position,
                align: event.target.value as Style["position"]["align"],
              },
            })
          }
        >
          <option value="left">{t("captions.style.left")}</option>
          <option value="center">{t("captions.style.center")}</option>
          <option value="right">{t("captions.style.right")}</option>
        </select>
      </Row>
      <Percent
        label={t("captions.style.bottom")}
        value={style.position.bottom}
        min={10}
        max={95}
        step={1}
        onChange={(bottom) => set({ position: { ...style.position, bottom } })}
      />
    </div>
  );
}

/** Entry and exit of the blocks. */
export function AnimationEditor({
  animation,
  onChange,
}: {
  animation: Template["animation"];
  onChange: (animation: Template["animation"]) => void;
}) {
  const { t } = useTranslation();
  const select = (which: "enter" | "exit") => (
    <Row label={t(`captions.animation.${which}`)}>
      <select
        className={FIELD}
        value={animation[which]}
        onChange={(event) => {
          const effect = event.target.value as Effect;
          onChange({
            ...animation,
            [which]: effect,
            // An effect needs some time to be seen.
            duration_ms:
              effect === "none" ? animation.duration_ms : Math.max(animation.duration_ms, 150),
          });
        }}
      >
        {EFFECTS.filter((effect) => which === "enter" || !ENTRY_ONLY.includes(effect)).map(
          (effect) => (
            <option key={effect} value={effect}>
              {t(`captions.effect.${effect}`)}
            </option>
          ),
        )}
      </select>
    </Row>
  );
  return (
    <div className="flex flex-col gap-2">
      {select("enter")}
      {select("exit")}
    </div>
  );
}
