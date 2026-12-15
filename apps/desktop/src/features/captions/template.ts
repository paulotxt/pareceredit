import i18n from "@/i18n";

// The subtitle template as crates/ae-subtitles/src/template.rs reads it.
// The interface edits a copy and sends it back whole; the Rust side checks it.

export type Effect =
  | "none"
  | "fade"
  | "pop"
  | "slide"
  | "typewriter"
  | "word_by_word"
  | "word_pop";
export const EFFECTS: readonly Effect[] = [
  "none",
  "fade",
  "pop",
  "slide",
  "typewriter",
  "word_by_word",
  "word_pop",
];
/** Effects that only make sense on the way in. */
export const ENTRY_ONLY: readonly Effect[] = ["typewriter", "word_by_word", "word_pop"];

export type BackgroundShape = "box" | "pill";
export type HighlightKind = "color" | "scale" | "background";
export type Align = "left" | "center" | "right";

export interface Style {
  font_family: string;
  font_weight: number;
  font_size: number;
  /** `#RRGGBB` or `#RRGGBBAA`. */
  color: string;
  uppercase?: boolean;
  outline?: { color: string; width: number } | null;
  shadow?: { color: string; offset_x: number; offset_y: number; blur: number } | null;
  background?: { shape: BackgroundShape; color: string; padding: number } | null;
  position: { align: Align; bottom: number; max_width: number };
  highlight?: {
    kind: HighlightKind;
    color: string;
    scale?: number;
    text_color?: string | null;
  } | null;
}

export interface Template {
  version: number;
  id: string;
  name: string;
  style: Style;
  animation: { enter: Effect; exit: Effect; duration_ms: number };
  segmentation: unknown;
}

/**
 * The name shown for `template`: the translation of a template that ships
 * with the app, or the name in its JSON for one the user made.
 */
export function templateLabel(template: Pick<Template, "id" | "name">): string {
  const key = `captions.templates.${template.id}`;
  return i18n.exists(key) ? i18n.t(key as never) : template.name;
}

export function parseTemplate(json: string): Template {
  return JSON.parse(json) as Template;
}

/** The `#RRGGBB` part of a colour, for a colour input. */
export function opaque(color: string): string {
  return color.slice(0, 7);
}

/** `rgb` with the alpha of `color` kept. */
export function withRgb(color: string, rgb: string): string {
  return `${rgb.slice(0, 7).toUpperCase()}${color.slice(7)}`;
}

/** The families of the fonts that ship with the app (crates/ae-subtitles/src/builtin.rs). */
export const BUILTIN_FAMILIES: readonly string[] = ["Poppins", "Anton", "DM Serif Display"];

/**
 * A scene with one sample block for the template gallery: every word on
 * screen and the last one highlighted at `SAMPLE_AT_US`.
 */
export function sampleScene(template: Template, text: string): string {
  const words = text.split(/\s+/).filter((word) => word !== "");
  const step = Math.floor(1_500_000 / Math.max(1, words.length));
  return JSON.stringify({
    template,
    captions: [
      {
        start_us: 0,
        end_us: 2_500_000,
        lines: [
          words.map((word, index) => ({
            text: word,
            start_us: index * step,
            end_us: index === words.length - 1 ? 2_500_000 : (index + 1) * step,
          })),
        ],
      },
    ],
  });
}

export const SAMPLE_AT_US = 1_800_000;
