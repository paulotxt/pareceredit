/**
 * The edited time of one asset, for the timeline in its "Edited" mode
 * (docs/adr/0024-decisoes-da-sprint-12.md): the kept stretches of the
 * source laid end to end, the clips between cuts and splits, and fast
 * conversions both ways. `features/tracks/timemap.ts` keeps the linear
 * reference functions, equal to `TimeMap` in Rust; the functions here give
 * the same answers by bisection, because the timeline converts thousands of
 * points on every frame (item 6).
 */
import type { Removed } from "@/features/tracks/timemap";
import type { OperationView } from "@/lib/types";

/** A cut never shrinks below this, as on the source timeline. */
export const MIN_CUT_MS = 40;
/** A clip is never trimmed or split shorter than this. */
export const MIN_CLIP_MS = 40;

/**
 * The removed stretches (sorted and merged, as `removedStretches` gives
 * them) with what bisection needs: the time removed before each stretch,
 * and the edited time at which each stretch sits.
 */
export interface EditedMap {
  removed: readonly Removed[];
  /** `before[i]`: total length of the stretches before stretch `i`. */
  before: Float64Array;
  /** `at[i]`: edited time where stretch `i` is, non-decreasing. */
  at: Float64Array;
  sourceMs: number;
  /** Length of the edited video. */
  editedMs: number;
}

export function editedMap(removed: readonly Removed[], sourceMs: number): EditedMap {
  const before = new Float64Array(removed.length);
  const at = new Float64Array(removed.length);
  let total = 0;
  let inside = 0;
  removed.forEach((stretch, index) => {
    before[index] = total;
    at[index] = stretch.start - total;
    total += stretch.end - stretch.start;
    // Only what falls inside the media shortens it.
    inside += Math.max(0, Math.min(sourceMs, stretch.end) - Math.max(0, stretch.start));
  });
  return { removed, before, at, sourceMs, editedMs: Math.max(0, sourceMs - inside) };
}

/** Number of stretches whose start is before `sourceMs`. */
function startedBefore(removed: readonly Removed[], sourceMs: number): number {
  let low = 0;
  let high = removed.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((removed[middle]?.start ?? 0) < sourceMs) low = middle + 1;
    else high = middle;
  }
  return low;
}

/** Edited time of `sourceMs`; inside a cut, where the cut is. Same as `toOutput`. */
export function editedAt(map: EditedMap, sourceMs: number): number {
  const count = startedBefore(map.removed, sourceMs);
  if (count === 0) return sourceMs;
  const last = map.removed[count - 1];
  if (last === undefined) return sourceMs;
  const removedBefore = (map.before[count - 1] ?? 0) + Math.min(sourceMs, last.end) - last.start;
  return sourceMs - removedBefore;
}

/**
 * Source time shown at `editedMs`: the first kept instant there, or for the
 * `end` of a stretch the last kept instant before it. Same as `toSource`.
 */
export function sourceAt(map: EditedMap, editedMs: number, end = false): number {
  // The stretches passed are those sitting before `editedMs` (at it too,
  // for a start: the first kept instant is after the cut).
  let low = 0;
  let high = map.at.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    const at = map.at[middle] ?? 0;
    if (end ? at < editedMs : at <= editedMs) low = middle + 1;
    else high = middle;
  }
  if (low === 0) return editedMs;
  const last = map.removed[low - 1];
  return editedMs + (map.before[low - 1] ?? 0) + (last === undefined ? 0 : last.end - last.start);
}

/**
 * Source times of evenly spaced edited times, `count` of them from
 * `fromMs` every `stepMs`: one pointer walks the stretches forward, so a
 * whole row of columns costs one pass (item 6).
 */
export function sourceAtSteps(
  map: EditedMap,
  fromMs: number,
  stepMs: number,
  count: number,
): Float64Array {
  const result = new Float64Array(Math.max(0, count));
  let passed = 0;
  for (let index = 0; index < count; index += 1) {
    const edited = fromMs + index * stepMs;
    while (passed < map.at.length && (map.at[passed] ?? 0) <= edited) passed += 1;
    if (passed === 0) {
      result[index] = edited;
    } else {
      const last = map.removed[passed - 1];
      result[index] =
        edited + (map.before[passed - 1] ?? 0) + (last === undefined ? 0 : last.end - last.start);
    }
  }
  return result;
}

/** A clip of the edited video: a kept stretch, or part of one cut by a split. */
export interface Clip {
  sourceStart: number;
  sourceEnd: number;
  editedStart: number;
  editedEnd: number;
  /** What is before the clip: the start of the media, a cut or a split. */
  before: "media" | "cut" | "split";
  /** What is after it. */
  after: "media" | "cut" | "split";
}

/**
 * The clips, in order: the kept stretches of the source, each divided at
 * the splits that fall inside it (`splits` in source ms, any order). A
 * split within `MIN_CLIP_MS` of an edge or of another split is ignored.
 */
export function clipsOf(map: EditedMap, splits: readonly number[]): Clip[] {
  const kept: [number, number][] = [];
  let from = 0;
  for (const stretch of map.removed) {
    const start = Math.max(0, Math.min(map.sourceMs, stretch.start));
    if (start > from) kept.push([from, start]);
    from = Math.max(from, Math.min(map.sourceMs, stretch.end));
  }
  if (map.sourceMs > from) kept.push([from, map.sourceMs]);
  const sorted = [...splits].sort((a, b) => a - b);
  const clips: Clip[] = [];
  let next = 0;
  kept.forEach(([start, end]) => {
    const first: Clip["before"] = start === 0 ? "media" : "cut";
    const last: Clip["after"] = end === map.sourceMs ? "media" : "cut";
    let clipStart = start;
    let before: Clip["before"] = first;
    while (next < sorted.length && (sorted[next] ?? 0) <= start) next += 1;
    while (next < sorted.length && (sorted[next] ?? 0) < end) {
      const split = sorted[next] ?? 0;
      next += 1;
      if (split - clipStart < MIN_CLIP_MS || end - split < MIN_CLIP_MS) continue;
      clips.push(clip(map, clipStart, split, before, "split"));
      clipStart = split;
      before = "split";
    }
    clips.push(clip(map, clipStart, end, before, last));
  });
  return clips;
}

function clip(
  map: EditedMap,
  sourceStart: number,
  sourceEnd: number,
  before: Clip["before"],
  after: Clip["after"],
): Clip {
  const editedStart = editedAt(map, sourceStart);
  return {
    sourceStart,
    sourceEnd,
    editedStart,
    editedEnd: editedStart + (sourceEnd - sourceStart),
    before,
    after,
  };
}

/** Index of the clip under `editedMs`, or -1 past the end. */
export function clipIndexAt(clips: readonly Clip[], editedMs: number): number {
  let low = 0;
  let high = clips.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((clips[middle]?.editedEnd ?? 0) <= editedMs) low = middle + 1;
    else high = middle;
  }
  return low < clips.length && (clips[low]?.editedStart ?? 0) <= editedMs ? low : -1;
}

/**
 * A boundary of a clip that can be trimmed: the end of clip `index`, or its
 * start. A split is not a trimmable boundary (nothing is removed there).
 */
export interface ClipEdge {
  index: number;
  side: "start" | "end";
}

/** The trimmable edge within `slackMs` of `editedMs`; the nearest wins. */
export function clipEdgeAt(
  clips: readonly Clip[],
  editedMs: number,
  slackMs: number,
): ClipEdge | null {
  const index = clipIndexAt(clips, Math.min(editedMs, (clips.at(-1)?.editedEnd ?? 0) - 1e-6));
  let best: (ClipEdge & { distance: number }) | null = null;
  for (const candidate of [index - 1, index, index + 1]) {
    const clipHere = clips[candidate];
    if (clipHere === undefined) continue;
    // A short clip keeps a body to grab between its edges.
    const slack = Math.min(slackMs, (clipHere.editedEnd - clipHere.editedStart) / 3);
    for (const side of ["start", "end"] as const) {
      const kind = side === "start" ? clipHere.before : clipHere.after;
      if (kind === "split") continue;
      const distance = Math.abs(
        (side === "start" ? clipHere.editedStart : clipHere.editedEnd) - editedMs,
      );
      // At a cut both clips have an edge at the same place: the clip under
      // the pointer gives it, so the side the pointer is on decides.
      const better =
        best === null ||
        distance < best.distance ||
        (distance === best.distance && candidate === index);
      if (distance <= slack && better) {
        best = { index: candidate, side, distance };
      }
    }
  }
  return best === null ? null : { index: best.index, side: best.side };
}

/** An accepted cut beside a clip: its operation and its range in the source. */
export interface CutBeside {
  id: number;
  start: number;
  end: number;
}

/**
 * The accepted cut that trimming `side` of `clip` changes (item 8): after
 * the clip, the cut that starts where the clip ends; before it, the cut that
 * ends where the clip starts. When several do, the longest, which leaves
 * the most room to trim. `null` at the ends of the media and at a split.
 */
export function cutBeside(
  operations: readonly OperationView[],
  clip: Clip,
  side: "start" | "end",
): CutBeside | null {
  if ((side === "start" ? clip.before : clip.after) !== "cut") return null;
  let best: CutBeside | null = null;
  for (const operation of operations) {
    if (operation.kind !== "cut" || operation.state !== "accepted") continue;
    const touches =
      side === "end" ? operation.startMs === clip.sourceEnd : operation.endMs === clip.sourceStart;
    if (!touches) continue;
    if (best === null || operation.endMs - operation.startMs > best.end - best.start) {
      best = { id: operation.id, start: operation.startMs, end: operation.endMs };
    }
  }
  return best;
}

/**
 * Where trimming `side` of `clip` to `editedMs` puts `cut` (item 8).
 * Trimming the end of a clip moves the start of the cut after it; trimming
 * the start moves the end of the cut before it: the clip starts where it
 * did, and its first instant changes. Neither the cut nor the clip gets
 * shorter than its limit.
 */
export function trimmedCut(
  clip: Clip,
  side: "start" | "end",
  cut: Removed,
  editedMs: number,
): Removed {
  const wanted = clip.sourceStart + (editedMs - clip.editedStart);
  if (side === "end") {
    const start = Math.round(
      Math.min(cut.end - MIN_CUT_MS, Math.max(clip.sourceStart + MIN_CLIP_MS, wanted)),
    );
    return { start, end: cut.end };
  }
  const end = Math.round(
    Math.max(cut.start + MIN_CUT_MS, Math.min(clip.sourceEnd - MIN_CLIP_MS, wanted)),
  );
  return { start: cut.start, end };
}

/**
 * Where trimming the start or the end of the media to `editedMs` cuts:
 * the stretch of source from the media edge to the new first or last kept
 * instant. `null` when nothing would be removed.
 */
export function trimmedMedia(
  map: EditedMap,
  clips: readonly Clip[],
  side: "start" | "end",
  editedMs: number,
): Removed | null {
  if (side === "start") {
    const first = clips[0];
    if (first === undefined || first.before !== "media") return null;
    const end = Math.round(
      Math.min(first.sourceEnd - MIN_CLIP_MS, first.sourceStart + Math.max(0, editedMs)),
    );
    return end > 0 ? { start: 0, end } : null;
  }
  const last = clips.at(-1);
  if (last === undefined || last.after !== "media") return null;
  const start = Math.round(
    Math.max(last.sourceStart + MIN_CLIP_MS, last.sourceStart + (editedMs - last.editedStart)),
  );
  return start < map.sourceMs ? { start, end: map.sourceMs } : null;
}

/**
 * The stretches removed once one cut changes (`id`) or a new one is added
 * (`id` null): the live picture of a trim, merged as the export merges.
 */
export function removedWith(
  operations: readonly OperationView[],
  id: number | null,
  range: Removed,
): Removed[] {
  // As `removedStretches`: the accepted cuts, sorted and merged.
  const ranges = operations
    .filter((operation) => operation.kind === "cut" && operation.state === "accepted")
    .map((operation) =>
      operation.id === id ? { ...range } : { start: operation.startMs, end: operation.endMs },
    );
  if (id === null) ranges.push({ ...range });
  const merged: Removed[] = [];
  for (const stretch of ranges.filter((r) => r.end > r.start).sort((x, y) => x.start - y.start)) {
    const last = merged.at(-1);
    if (last !== undefined && stretch.start <= last.end) last.end = Math.max(last.end, stretch.end);
    else merged.push(stretch);
  }
  return merged;
}

/**
 * The magnet (item 13): the point of `points` (sorted) nearest `ms` within
 * `toleranceMs`, or `null`.
 */
export function nearestPoint(
  points: readonly number[],
  ms: number,
  toleranceMs: number,
): number | null {
  let low = 0;
  let high = points.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((points[middle] ?? 0) < ms) low = middle + 1;
    else high = middle;
  }
  let best: number | null = null;
  for (const point of [points[low - 1], points[low]]) {
    if (point === undefined || Math.abs(point - ms) > toleranceMs) continue;
    if (best === null || Math.abs(point - ms) < Math.abs(best - ms)) best = point;
  }
  return best;
}
