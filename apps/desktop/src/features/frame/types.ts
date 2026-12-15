/**
 * The picture of one asset as the interface uses it: format, fixed
 * framings, zooms and colour (docs/adr/0020-decisoes-da-sprint-9.md). The
 * generated bindings type every float as `number | null` (a NaN would be
 * sent as null); Rust never sends one here, and a null becomes the neutral
 * value.
 */
import type { ColourView_Serialize, FrameView_Serialize } from "@/bindings";

export const ASPECTS = ["9:16", "1:1", "4:5"] as const;
export type AspectLabel = (typeof ASPECTS)[number];

export interface Hold {
  id: number;
  /** Source time. */
  startMs: number;
  endMs: number;
  /** Centre of the window, as fractions of the frame. */
  x: number;
  y: number;
}

export interface WordZoom {
  id: number;
  wordId: number;
  word: string;
  /** The word, in source time. */
  startMs: number;
  endMs: number;
  scale: number;
  style: "smooth" | "punch";
  /** A fixed point of the window; null follows the target. */
  point: [number, number] | null;
  auto: boolean;
  /** The word is cut: the zoom is kept but leaves the output. */
  cut: boolean;
  /** Enlargement at the peak past the resolution available. */
  upscale: number | null;
}

/** The window of the frames from `atUs` of the source on, as fractions. */
export interface WindowKey {
  atUs: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Lut {
  sha256: string;
  title: string;
  size: number;
}

export interface Colour {
  lut: Lut | null;
  /** 0 to 100 %. */
  intensity: number;
  /** -2 to +2 EV. */
  exposure: number;
  /** -50 to +50. */
  contrast: number;
  /** 0 to 200 %. */
  saturation: number;
}

export const NEUTRAL_COLOUR: Colour = {
  lut: null,
  intensity: 100,
  exposure: 0,
  contrast: 0,
  saturation: 100,
};

export interface Frame {
  assetId: number;
  /** The export preset the view was computed for. */
  preset: string;
  sourceWidth: number;
  sourceHeight: number;
  format: { aspect: AspectLabel; mode: string } | null;
  facesAvailable: boolean;
  /** The format the export applies: the Vertical preset forces 9:16. */
  effectiveAspect: AspectLabel | null;
  outputWidth: number;
  outputHeight: number;
  formatUpscale: number | null;
  holds: Hold[];
  zooms: WordZoom[];
  /** Empty when every frame shows the whole picture. */
  windows: WindowKey[];
  colour: Colour | null;
  colourTableUrl: string | null;
  colourTableSize: number;
  /** The title of the LUT of the colour when it is gone from the LUT folder. */
  missingLut: string | null;
  /** HDR source: the export is SDR, with or without colour. */
  hdr: boolean;
}

const or = (value: number | null, fallback: number): number => value ?? fallback;

const aspect = (text: string | null): AspectLabel | null =>
  ASPECTS.find((label) => label === text) ?? null;

export function colourFrom(view: ColourView_Serialize): Colour {
  return {
    lut: view.lut,
    intensity: or(view.intensity, 100),
    exposure: or(view.exposure, 0),
    contrast: or(view.contrast, 0),
    saturation: or(view.saturation, 100),
  };
}

export function frameFrom(assetId: number, preset: string, view: FrameView_Serialize): Frame {
  const format = view.format === null ? null : aspect(view.format.aspect);
  return {
    assetId,
    preset,
    sourceWidth: view.sourceWidth,
    sourceHeight: view.sourceHeight,
    format:
      format === null || view.format === null ? null : { aspect: format, mode: view.format.mode },
    facesAvailable: view.facesAvailable,
    effectiveAspect: aspect(view.effectiveAspect),
    outputWidth: view.outputWidth,
    outputHeight: view.outputHeight,
    formatUpscale: view.formatUpscale,
    holds: view.holds.map((hold) => ({ ...hold, x: or(hold.x, 0.5), y: or(hold.y, 0.5) })),
    zooms: view.zooms.map((zoom) => ({
      id: zoom.id,
      wordId: zoom.wordId,
      word: zoom.word,
      startMs: zoom.startMs,
      endMs: zoom.endMs,
      scale: or(zoom.scale, 1),
      style: zoom.style === "punch" ? "punch" : "smooth",
      point: zoom.point === null ? null : [or(zoom.point[0], 0.5), or(zoom.point[1], 0.5)],
      auto: zoom.auto,
      cut: zoom.cut,
      upscale: zoom.upscale,
    })),
    windows: view.windows.map((key) => ({
      atUs: or(key.atUs, 0),
      x: or(key.x, 0),
      y: or(key.y, 0),
      width: or(key.width, 1),
      height: or(key.height, 1),
    })),
    colour: view.colour === null ? null : colourFrom(view.colour),
    colourTableUrl: view.colourTableUrl,
    colourTableSize: view.colourTableSize,
    missingLut: view.missingLut,
    hdr: view.hdr === true,
  };
}

/**
 * The window shown at `seconds` of the source: the last key at or before
 * it (binary search: the player asks on every frame). Null when every
 * frame shows the whole picture.
 */
export function windowAt(windows: WindowKey[], seconds: number): WindowKey | null {
  if (windows.length === 0) return null;
  const us = seconds * 1_000_000;
  let low = 0;
  let high = windows.length - 1;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if ((windows[middle]?.atUs ?? 0) <= us) low = middle;
    else high = middle - 1;
  }
  return windows[low] ?? null;
}

/** Whether the colour changes nothing: the export then skips it. */
export function isNeutral(colour: Colour): boolean {
  return (
    (colour.lut === null || colour.intensity === 0) &&
    colour.exposure === 0 &&
    colour.contrast === 0 &&
    colour.saturation === 100
  );
}
