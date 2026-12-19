/**
 * The tracks of the timeline (docs/adr/0019-decisoes-da-sprint-8.md,
 * item 15): where each lane is, what is under the pointer, and how a drag
 * changes a piece. Pure functions; the canvas only draws.
 */

export type LaneKind = "video" | "overlay" | "music" | "effects" | "captions";

export interface Lane {
  kind: LaneKind;
  /** Layer of an overlay lane. */
  layer: number;
  top: number;
  height: number;
}

export const RULER_HEIGHT = 18;
export const OVERLAY_HEIGHT = 16;
export const MUSIC_HEIGHT = 30;
/** The top of the music lane where the ducking envelope is drawn and dragged. */
export const ENVELOPE_HEIGHT = 10;
export const EFFECTS_HEIGHT = 14;
export const CAPTIONS_HEIGHT = 20;
/** Overlay lanes always shown: B-roll (layer 0) and logo (layer 1). */
export const BASE_OVERLAY_LAYERS = 2;
/** The shortest piece of music or overlay, as in `ae-tracks`. */
export const MIN_PIECE_MS = 100;

/**
 * The lanes from top to bottom: the video takes what the others leave.
 * `layers` is the number of overlay lanes (at least two).
 */
export function layoutLanes(height: number, layers: number): Lane[] {
  const overlayLanes = Math.max(BASE_OVERLAY_LAYERS, layers);
  const fixed = overlayLanes * OVERLAY_HEIGHT + MUSIC_HEIGHT + EFFECTS_HEIGHT + CAPTIONS_HEIGHT;
  const video = Math.max(20, height - RULER_HEIGHT - fixed);
  const lanes: Lane[] = [{ kind: "video", layer: 0, top: RULER_HEIGHT, height: video }];
  let top = RULER_HEIGHT + video;
  // The highest layer on top, as on the picture.
  for (let layer = overlayLanes - 1; layer >= 0; layer -= 1) {
    lanes.push({ kind: "overlay", layer, top, height: OVERLAY_HEIGHT });
    top += OVERLAY_HEIGHT;
  }
  for (const [kind, size] of [
    ["music", MUSIC_HEIGHT],
    ["effects", EFFECTS_HEIGHT],
    ["captions", CAPTIONS_HEIGHT],
  ] as const) {
    lanes.push({ kind, layer: 0, top, height: size });
    top += size;
  }
  return lanes;
}

export function laneAt(lanes: readonly Lane[], y: number): Lane | null {
  return lanes.find((lane) => y >= lane.top && y < lane.top + lane.height) ?? null;
}

/** A piece as drawn: where it is on the source timeline. */
export interface Placed {
  id: number;
  startMs: number;
  endMs: number;
}

/**
 * The running maximum of the ends of `items` (sorted by start), so the
 * pieces that reach into a stretch are found by bisection even when some
 * overlap: only the visible ones are drawn (item 16).
 */
export function reachIndex(items: readonly Placed[]): Float64Array {
  const reach = new Float64Array(items.length);
  let most = Number.NEGATIVE_INFINITY;
  items.forEach((item, index) => {
    most = Math.max(most, item.endMs);
    reach[index] = most;
  });
  return reach;
}

/** Indices `[first, last)` of the items that may show between `fromMs` and `toMs`. */
export function visibleSpan(
  items: readonly Placed[],
  reach: Float64Array,
  fromMs: number,
  toMs: number,
): [number, number] {
  let low = 0;
  let high = items.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((reach[middle] ?? 0) < fromMs) low = middle + 1;
    else high = middle;
  }
  const first = low;
  high = items.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((items[middle]?.startMs ?? 0) <= toMs) low = middle + 1;
    else high = middle;
  }
  return [first, low];
}

export type Grip = "move" | "start" | "end";

/**
 * The piece under `ms` and which part of it: an edge within `slackMs`, or
 * the body. The last drawn (on top) wins.
 */
export function pieceAt(
  items: readonly Placed[],
  reach: Float64Array,
  ms: number,
  slackMs: number,
): { index: number; grip: Grip } | null {
  const [first, last] = visibleSpan(items, reach, ms - slackMs, ms + slackMs);
  for (let index = last - 1; index >= first; index -= 1) {
    const item = items[index];
    if (item === undefined) continue;
    const width = item.endMs - item.startMs;
    // A short piece keeps a body to grab between its edges.
    const slack = Math.min(slackMs, width / 3);
    if (Math.abs(ms - item.startMs) <= slack) return { index, grip: "start" };
    if (Math.abs(ms - item.endMs) <= slack) return { index, grip: "end" };
    if (ms > item.startMs && ms < item.endMs) return { index, grip: "move" };
  }
  return null;
}

/** A piece on the output timeline and where its file starts. */
export interface Span {
  startMs: number;
  endMs: number;
  trimMs: number;
}

export interface SpanLimits {
  /** Length of the file; `null` for a still picture, which lasts as long as wanted. */
  fileMs: number | null;
  /** The earliest start: 0, or the end of the piece before on the music track. */
  minStartMs: number;
  /** The latest end: the next piece on the music track, or none. */
  maxEndMs: number;
}

/** The limits of a piece of music: it never overlaps its neighbours. */
export function musicLimits(
  clips: readonly { id: number; startMs: number; endMs: number }[],
  clip: { id: number; startMs: number; endMs: number; fileMs: number },
): SpanLimits {
  let minStartMs = 0;
  let maxEndMs = Number.POSITIVE_INFINITY;
  for (const other of clips) {
    if (other.id === clip.id) continue;
    if (other.endMs <= clip.startMs) minStartMs = Math.max(minStartMs, other.endMs);
    else if (other.startMs >= clip.endMs) maxEndMs = Math.min(maxEndMs, other.startMs);
  }
  return { fileMs: clip.fileMs, minStartMs, maxEndMs };
}

/**
 * Where a drag puts a piece: `move` keeps its length, `start` and `end`
 * trim it. `pointerMs` and `grabMs` (where in the piece it was grabbed)
 * are output time. The file is never run past, and the piece never shorter
 * than `MIN_PIECE_MS`.
 */
export function dragSpan(
  original: Span,
  grip: Grip,
  pointerMs: number,
  grabMs: number,
  limits: SpanLimits,
): Span {
  const length = original.endMs - original.startMs;
  if (grip === "move") {
    const latest = limits.maxEndMs - length;
    const start = Math.max(limits.minStartMs, Math.min(latest, pointerMs - grabMs));
    return { ...original, startMs: Math.round(start), endMs: Math.round(start + length) };
  }
  if (grip === "start") {
    // The file cannot start before its beginning.
    const earliest = Math.max(
      limits.minStartMs,
      limits.fileMs === null ? Number.NEGATIVE_INFINITY : original.startMs - original.trimMs,
    );
    const start = Math.round(
      Math.max(earliest, Math.min(original.endMs - MIN_PIECE_MS, pointerMs)),
    );
    const trimMs = limits.fileMs === null ? 0 : original.trimMs + start - original.startMs;
    return { startMs: start, endMs: original.endMs, trimMs };
  }
  const latest = Math.min(
    limits.maxEndMs,
    limits.fileMs === null
      ? Number.POSITIVE_INFINITY
      : original.startMs + limits.fileMs - original.trimMs,
  );
  const end = Math.round(Math.min(latest, Math.max(original.startMs + MIN_PIECE_MS, pointerMs)));
  return { ...original, endMs: end };
}

/**
 * The pointer of a drag pulled onto the nearest beat of the music (ADR
 * 0019, item 17): the start of a moved piece, or the edge being trimmed,
 * lands on a beat within `toleranceMs`; failing the start, the end of a
 * moved piece does. `beats` are sorted, in output time.
 */
export function snapPointer(
  pointerMs: number,
  grip: Grip,
  grabMs: number,
  lengthMs: number,
  beats: readonly number[],
  toleranceMs: number,
): number {
  const nearest = (ms: number): number | null => {
    let low = 0;
    let high = beats.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if ((beats[middle] ?? 0) < ms) low = middle + 1;
      else high = middle;
    }
    let best: number | null = null;
    for (const beat of [beats[low - 1], beats[low]]) {
      if (beat === undefined || Math.abs(beat - ms) > toleranceMs) continue;
      if (best === null || Math.abs(beat - ms) < Math.abs(best - ms)) best = beat;
    }
    return best;
  };
  if (grip !== "move") return nearest(pointerMs) ?? pointerMs;
  const start = pointerMs - grabMs;
  const onStart = nearest(start);
  if (onStart !== null) return onStart + grabMs;
  const onEnd = nearest(start + lengthMs);
  return onEnd === null ? pointerMs : onEnd - lengthMs + grabMs;
}

/**
 * Moves the border between two subtitle blocks to the word boundary
 * nearest `pointerMs` (source time): words pass from one block to the
 * other (item 16). Each keeps at least one word. `null` when nothing moves.
 */
export function moveBorder(
  left: readonly (readonly number[])[],
  right: readonly (readonly number[])[],
  startOf: (wordId: number) => number | undefined,
  pointerMs: number,
): { left: number[][]; right: number[][] } | null {
  const leftWords = left.flat();
  const rightWords = right.flat();
  const words = [...leftWords, ...rightWords];
  // The border goes before the first word that starts after the pointer.
  let split = words.findIndex((id) => (startOf(id) ?? Number.POSITIVE_INFINITY) > pointerMs);
  if (split === -1) split = words.length;
  split = Math.max(1, Math.min(words.length - 1, split));
  if (split === leftWords.length) return null;
  if (split < leftWords.length) {
    // Words of the left block go to the start of the right one.
    const moved = leftWords.slice(split);
    const keep = new Set(leftWords.slice(0, split));
    const newLeft = left
      .map((line) => line.filter((id) => keep.has(id)))
      .filter((line) => line.length > 0);
    const [firstLine = [], ...rest] = right.map((line) => [...line]);
    return { left: newLeft, right: [[...moved, ...firstLine], ...rest] };
  }
  const moved = rightWords.slice(0, split - leftWords.length);
  const gone = new Set(moved);
  const newRight = right
    .map((line) => line.filter((id) => !gone.has(id)))
    .filter((line) => line.length > 0);
  const lines = left.map((line) => [...line]);
  const lastLine = lines.pop() ?? [];
  return { left: [...lines, [...lastLine, ...moved]], right: newRight };
}
