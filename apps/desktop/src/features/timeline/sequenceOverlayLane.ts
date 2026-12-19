/**
 * The lane of the overlays of the sequence (ADR 0031, item 16): between
 * the row of the clips and the music lane, one row of 16 px per layer used
 * (one at least, four at most), the highest layer on top as on the
 * picture. Each block shows the name of its picture or the start of its
 * text, and the ramps of its fades. Pure functions and drawing; the
 * gestures live in `SequenceTimeline`, as those of the music lane.
 */

import type { SequenceOverlayClip } from "@/features/tracks/types";

import type { Colors } from "./colors";
import {
  dragSpan,
  OVERLAY_HEIGHT,
  pieceAt,
  reachIndex,
  visibleSpan,
  type Grip,
  type Placed,
  type Span,
} from "./lanes";
import { timeAt, xAt, type TimelineView } from "./timelineModel";

/** The layers of the sequence, as `ae-tracks` (`overlay::MAX_LAYER`). */
export const SEQUENCE_LAYERS = 4;
/** The longest fade, as `ae-tracks` (`set_sequence_overlay_fades`). */
export const MAX_FADE_MS = 10_000;
/** The layer of a row when no overlay is there yet: that of a new picture. */
const EMPTY_LAYER = 1;
/** Half the side of the square of a fade handle, and how near it is grabbed. */
const HANDLE_PIXELS = 3;
const HANDLE_GRAB_PIXELS = 6;
/** The band at the top of a block where its fade handles are grabbed. */
const HANDLE_BAND = 7;
const LABEL_MIN_WIDTH = 40;
const HANDLES_MIN_WIDTH = 16;
/** The characters of a text shown on its block. */
const LABEL_CHARACTERS = 32;

/** The overlays of one layer, sorted by start, with their reach. */
interface LayerRow {
  layer: number;
  overlays: SequenceOverlayClip[];
  placed: Placed[];
  reach: Float64Array;
}

/** The overlays as the lane finds them: a row per layer used, the highest first. */
export interface OverlayRows {
  rows: LayerRow[];
  /** Every overlay by id. */
  byId: Map<number, SequenceOverlayClip>;
}

export function overlayRowsOf(overlays: readonly SequenceOverlayClip[]): OverlayRows {
  const layers = new Map<number, SequenceOverlayClip[]>();
  for (const overlay of overlays) {
    const layer = Math.max(0, Math.min(SEQUENCE_LAYERS - 1, overlay.layer));
    const list = layers.get(layer) ?? [];
    list.push(overlay);
    layers.set(layer, list);
  }
  if (layers.size === 0) layers.set(EMPTY_LAYER, []);
  const rows = [...layers.entries()]
    .sort(([a], [b]) => b - a)
    .map(([layer, list]): LayerRow => {
      const sorted = [...list].sort((a, b) => a.startMs - b.startMs || a.id - b.id);
      const placed = sorted.map((overlay) => ({
        id: overlay.id,
        startMs: overlay.startMs,
        endMs: overlay.endMs,
      }));
      return { layer, overlays: sorted, placed, reach: reachIndex(placed) };
    });
  return { rows, byId: new Map(overlays.map((overlay) => [overlay.id, overlay])) };
}

/** The height of the lane: its rows, and a gap under them. */
export function overlayLaneSpace(rows: OverlayRows): number {
  return rows.rows.length * OVERLAY_HEIGHT + 2;
}

export interface OverlayLane {
  top: number;
}

/** What the name on a block says: the file, or the start of the text. */
export function overlayLabel(overlay: SequenceOverlayClip): string {
  if (overlay.image !== null) return overlay.image.name;
  const text = (overlay.text?.content ?? "").replace(/\s+/g, " ").trim();
  return text.length > LABEL_CHARACTERS ? `${text.slice(0, LABEL_CHARACTERS - 1)}…` : text;
}

export type OverlayHit =
  { kind: "fade"; id: number; fade: "in" | "out" } | { kind: "piece"; id: number; grip: Grip };

/**
 * What is under the point (`x`, `y`) of the lane: a fade handle in the
 * band at the top of a block, a block or its edge below; on the row of the
 * layer under `y`.
 */
export function overlayHit(
  rows: OverlayRows,
  view: TimelineView,
  lane: OverlayLane,
  x: number,
  y: number,
  edgePixels: number,
): OverlayHit | null {
  const index = Math.floor((y - lane.top) / OVERLAY_HEIGHT);
  const row = rows.rows[index];
  if (y < lane.top || row === undefined) return null;
  const rowTop = lane.top + index * OVERLAY_HEIGHT;
  const ms = timeAt(view, x);
  if (y < rowTop + HANDLE_BAND) {
    const slackMs = HANDLE_GRAB_PIXELS * view.msPerPixel;
    const [first, last] = visibleSpan(row.placed, row.reach, ms - slackMs, ms + slackMs);
    for (let at = last - 1; at >= first; at -= 1) {
      const overlay = row.overlays[at];
      if (overlay === undefined) continue;
      if (xAt(view, overlay.endMs) - xAt(view, overlay.startMs) < HANDLES_MIN_WIDTH) continue;
      if (Math.abs(x - xAt(view, overlay.startMs + overlay.fadeInMs)) <= HANDLE_GRAB_PIXELS)
        return { kind: "fade", id: overlay.id, fade: "in" };
      if (Math.abs(x - xAt(view, overlay.endMs - overlay.fadeOutMs)) <= HANDLE_GRAB_PIXELS)
        return { kind: "fade", id: overlay.id, fade: "out" };
    }
  }
  const found = pieceAt(row.placed, row.reach, ms, edgePixels * view.msPerPixel);
  if (found === null) return null;
  const overlay = row.overlays[found.index];
  return overlay === undefined ? null : { kind: "piece", id: overlay.id, grip: found.grip };
}

/**
 * Where a drag puts an overlay: inside the sequence, at least
 * `MIN_PIECE_MS` long. Overlays of a layer may overlap, as on the picture
 * the later is drawn over; a still picture or a text has no file to run
 * past.
 */
export function dragOverlaySpan(
  overlay: SequenceOverlayClip,
  grip: Grip,
  pointerMs: number,
  grabMs: number,
  lengthMs: number,
): Span {
  return dragSpan(
    { startMs: overlay.startMs, endMs: overlay.endMs, trimMs: 0 },
    grip,
    pointerMs,
    grabMs,
    { fileMs: null, minStartMs: 0, maxEndMs: Math.max(overlay.endMs, lengthMs) },
  );
}

/**
 * The fades of `overlay` with one of them dragged to `pointerMs`: from 0
 * to the length of the block and to `MAX_FADE_MS`, the two together never
 * longer than the block.
 */
export function dragOverlayFades(
  overlay: SequenceOverlayClip,
  fade: "in" | "out",
  pointerMs: number,
): { fadeInMs: number; fadeOutMs: number } {
  const length = overlay.endMs - overlay.startMs;
  if (fade === "in") {
    const room = Math.min(MAX_FADE_MS, length - overlay.fadeOutMs);
    const fadeInMs = Math.round(Math.max(0, Math.min(room, pointerMs - overlay.startMs)));
    return { fadeInMs, fadeOutMs: overlay.fadeOutMs };
  }
  const room = Math.min(MAX_FADE_MS, length - overlay.fadeInMs);
  const fadeOutMs = Math.round(Math.max(0, Math.min(room, overlay.endMs - pointerMs)));
  return { fadeInMs: overlay.fadeInMs, fadeOutMs };
}

/** What the lane shows of a gesture in progress. */
export interface OverlayDraw {
  /** The block being moved or trimmed, where it is now. */
  span: { id: number; span: Span } | null;
  /** The block whose fades are being dragged, and the fades now. */
  fades: { id: number; fadeInMs: number; fadeOutMs: number } | null;
  selected: number | null;
}

/**
 * Draws the lane; returns how many blocks it drew, so a measurement can
 * tell a lane that draws from one that does not (ADR 0031, item 24).
 */
export function drawOverlayLane(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  width: number,
  lane: OverlayLane,
  rows: OverlayRows,
  state: OverlayDraw,
  colors: Colors,
): number {
  const endMs = timeAt(view, width);
  let drawn = 0;
  rows.rows.forEach((row, index) => {
    const top = lane.top + index * OVERLAY_HEIGHT;
    context.globalAlpha = 0.35;
    context.fillStyle = colors.border;
    context.fillRect(0, top, width, OVERLAY_HEIGHT - 1);
    context.globalAlpha = 1;
    const [first, last] = visibleSpan(row.placed, row.reach, view.startMs, endMs);
    for (let at = first; at < last; at += 1) {
      const original = row.overlays[at];
      if (original === undefined || original.endMs < view.startMs) continue;
      const moving = state.span !== null && state.span.id === original.id;
      const fading = state.fades !== null && state.fades.id === original.id ? state.fades : null;
      const overlay: SequenceOverlayClip = {
        ...original,
        ...(moving && state.span !== null
          ? { startMs: state.span.span.startMs, endMs: state.span.span.endMs }
          : {}),
        ...(fading ?? {}),
      };
      drawBlock(context, view, overlay, top, colors, moving, state.selected === overlay.id);
      drawn += 1;
    }
  });
  return drawn;
}

function drawBlock(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  overlay: SequenceOverlayClip,
  rowTop: number,
  colors: Colors,
  moving: boolean,
  selected: boolean,
): void {
  const x = xAt(view, overlay.startMs);
  const right = xAt(view, overlay.endMs);
  const width = Math.max(2, right - x);
  const top = rowTop + 1;
  const height = OVERLAY_HEIGHT - 3;
  const missing = overlay.image?.missing === true;
  context.globalAlpha = moving ? 0.7 : 1;
  context.fillStyle = missing
    ? colors.muted
    : overlay.text !== null
      ? colors.warning
      : colors.accent;
  context.fillRect(x, top, width, height);
  // The fades, as ramps cut out of the top corners.
  const fadeInX = xAt(view, overlay.startMs + overlay.fadeInMs);
  const fadeOutX = xAt(view, overlay.endMs - overlay.fadeOutMs);
  context.fillStyle = colors.surface;
  context.globalAlpha = 0.55;
  context.beginPath();
  if (overlay.fadeInMs > 0) {
    context.moveTo(x, top);
    context.lineTo(fadeInX, top);
    context.lineTo(x, top + height);
    context.closePath();
  }
  if (overlay.fadeOutMs > 0) {
    context.moveTo(right, top);
    context.lineTo(fadeOutX, top);
    context.lineTo(right, top + height);
    context.closePath();
  }
  context.fill();
  context.globalAlpha = 1;
  if (width >= LABEL_MIN_WIDTH) {
    context.fillStyle = colors.surface;
    context.fillText(overlayLabel(overlay), Math.max(x, 0) + 3, top + 1, width - 6);
  }
  if (width >= HANDLES_MIN_WIDTH) {
    context.fillStyle = colors.foreground;
    for (const handle of [fadeInX, fadeOutX]) {
      context.fillRect(Math.round(handle) - HANDLE_PIXELS, top, HANDLE_PIXELS * 2, HANDLE_PIXELS);
    }
  }
  if (selected) {
    context.strokeStyle = colors.foreground;
    context.lineWidth = 1.5;
    context.strokeRect(x, top + 0.75, width, height - 1.5);
  }
}
