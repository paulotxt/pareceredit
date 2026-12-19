/**
 * Where the picture goes on a stage, shared by the player of one video and
 * the stages of the sequence (ADR 0027, item 4). Pure functions, tested
 * without a browser.
 */

import type { Frame, WindowKey } from "./types";

/** A box inside its parent, in CSS pixels. */
export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * What the export does to the picture, shown the same way (ADR 0020,
 * items 14, 17 and 19): the output proportions, the window of each frame
 * and the colour table.
 */
export interface PlayerFrame {
  /** Output width over height. */
  aspect: number;
  /** The output size, in pixels of the export of the video. */
  output: { width: number; height: number };
  /** The window by source time; empty shows the whole picture. */
  windows: WindowKey[];
  /** The colour table Rust serves, or null without colour. */
  colour: { url: string; size: number } | null;
}

/** The window that shows the whole picture. */
export const WHOLE: WindowKey = { atUs: 0, x: 0, y: 0, width: 1, height: 1 };

/**
 * The largest box of proportions `aspect` (width over height) inside a
 * parent of `width` × `height`, centred: what the `fit_filter` of the export
 * does to a clip in the format of the sequence (scale to fit, then bars).
 */
export function fitBox(width: number, height: number, aspect: number): Box {
  if (!(aspect > 0) || width <= 0 || height <= 0) return { left: 0, top: 0, width: 0, height: 0 };
  const fitted = Math.min(width, height * aspect);
  const tall = fitted / aspect;
  return { left: (width - fitted) / 2, top: (height - tall) / 2, width: fitted, height: tall };
}

/**
 * Where the export of a sequence puts a clip whose picture is `output`
 * pixels, in the format of the sequence (`format` pixels), drawn in `box`
 * on screen. It mirrors `fit_filter` (ADR 0025, item 14): scaled to fit, to
 * an even size (FFmpeg's `force_divisible_by=2`, rounding down), then
 * centred by `pad`, which rounds the offset down to an even pixel for the
 * chroma of 4:2:0. With the box of `fitBox`, a 406-pixel 9:16 clip in a
 * 1280 × 720 sequence started at 437.5 pixels on the stage and at 436 in
 * the export: half a pixel of blur on every frame (S14-A3).
 */
export function exportFitBox(
  box: Box,
  format: { width: number; height: number },
  output: { width: number; height: number },
): Box {
  const { width, height } = format;
  if (width <= 0 || height <= 0 || output.width <= 0 || output.height <= 0) return box;
  const even = (value: number): number => Math.floor(value / 2) * 2;
  const fitted = even(Math.min(Math.round((height * output.width) / output.height), width));
  const tall = even(Math.min(Math.round((width * output.height) / output.width), height));
  const scale = box.width / width;
  return {
    left: box.left + even((width - fitted) / 2) * scale,
    top: box.top + even((height - tall) / 2) * scale,
    width: fitted * scale,
    height: tall * scale,
  };
}

/** Size and transform that put the whole picture of a video on screen. */
export interface Placement {
  width: number;
  height: number;
  x: number;
  y: number;
  scale: number;
}

/**
 * Where the picture of a `videoWidth` × `videoHeight` video goes for the
 * window `shown` to fill `box`: the picture at the width of the box, scaled
 * by the window and moved so the window lands on the box.
 */
export function windowPlacement(
  box: Box,
  videoWidth: number,
  videoHeight: number,
  shown: WindowKey,
): Placement {
  const scale = 1 / shown.width;
  const width = box.width;
  const height = videoWidth > 0 ? (box.width * videoHeight) / videoWidth : box.height;
  return {
    width,
    height,
    x: box.left - shown.x * width * scale,
    y: box.top - shown.y * height * scale,
    scale,
  };
}

/** Writes `placement` on the style of `target` (its origin is top left). */
export function place(target: HTMLElement, placement: Placement): void {
  target.style.width = `${placement.width}px`;
  target.style.height = `${placement.height}px`;
  target.style.transform = `translate(${placement.x}px, ${placement.y}px) scale(${placement.scale})`;
}

/**
 * What the player shows of the picture of `frame`: null when it changes
 * nothing (no window, no colour). With `whole`, the window is taken away and
 * the whole source is shown, at its own proportions, when it moves.
 */
export function playerFrameOf(frame: Frame | null, whole: boolean): PlayerFrame | null {
  if (frame === null || frame.outputHeight === 0) return null;
  if (frame.windows.length === 0 && frame.colourTableUrl === null) return null;
  const outlined = whole && frame.windows.length > 0;
  const output = outlined
    ? { width: frame.sourceWidth, height: frame.sourceHeight }
    : { width: frame.outputWidth, height: frame.outputHeight };
  return {
    aspect: output.width / output.height,
    output,
    windows: outlined ? [] : frame.windows,
    colour:
      frame.colourTableUrl === null
        ? null
        : { url: frame.colourTableUrl, size: frame.colourTableSize },
  };
}
