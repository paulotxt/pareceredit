/**
 * The geometry of the edits of the sequence timeline: where a moved or
 * dropped clip lands, what an edge dragged to a place gives, and where the
 * magnet pulls. Pure functions in microseconds of the sequence, tested
 * without a browser (docs/adr/0025-decisoes-da-sprint-13.md, item 9).
 */

import { outputAt, sourceAt, type SequenceClip, type VideoCuts } from "./sequence";

/**
 * The shortest a clip is dragged to on screen. Rust refuses less than 40 ms
 * of kept time; a millisecond more keeps a drag that ends right at the
 * limit from coming back as an error.
 */
export const MIN_CLIP_US = 41_000;

/**
 * Where a clip lands when the pointer is at `atUs`: its index among the
 * clips without the one moved (`skip`, or -1 for a video dropped from the
 * list). The others are laid end to end as they would be without it, and
 * the clip goes before the first one whose middle is past the pointer.
 */
export function landingIndex(clips: readonly SequenceClip[], skip: number, atUs: number): number {
  let at = 0;
  let index = 0;
  for (let clip = 0; clip < clips.length; clip += 1) {
    if (clip === skip) continue;
    const length = clips[clip]?.durationUs ?? 0;
    if (at + length / 2 > atUs) return index;
    at += length;
    index += 1;
  }
  return index;
}

/** A clip with one edge dragged: its new entry and exit, and its new length. */
export interface Trimmed {
  startUs: number;
  endUs: number;
  durationUs: number;
}

/**
 * Clip `clip` of `video` with an edge dragged to the sequence instant
 * `edgeUs`. The clip keeps its place: dragging the start in shows less of
 * the beginning, dragging the end changes where it stops, and the clips
 * after it close up. The edge stays inside the video and leaves the clip
 * at least `MIN_CLIP_US` long.
 */
export function trimmedClip(
  clip: SequenceClip,
  video: VideoCuts,
  edge: "start" | "end",
  edgeUs: number,
): Trimmed {
  const outputLength = outputAt(video, video.durationUs);
  const outputStart = clip.outputStartUs;
  const outputEnd = outputStart + clip.durationUs;
  if (edge === "end") {
    const length = Math.min(
      outputLength - outputStart,
      Math.max(MIN_CLIP_US, Math.round(edgeUs - clip.atUs)),
    );
    const end = outputStart + length;
    const endUs =
      end >= outputLength ? video.durationUs : (sourceAt(video, end) ?? video.durationUs);
    return { startUs: clip.startUs, endUs, durationUs: length };
  }
  const start = Math.min(
    outputEnd - MIN_CLIP_US,
    Math.max(0, Math.round(outputStart + (edgeUs - clip.atUs))),
  );
  const startUs = start <= 0 ? 0 : (sourceAt(video, start) ?? clip.startUs);
  return { startUs, endUs: clip.endUs, durationUs: outputEnd - start };
}

/**
 * The magnet: the point of `points` (sorted) nearest to `us` when it is
 * within `reachUs`, else `us` itself.
 */
export function snapped(points: readonly number[], us: number, reachUs: number): number {
  let low = 0;
  let high = points.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((points[middle] ?? 0) < us) low = middle + 1;
    else high = middle;
  }
  let best = us;
  let distance = reachUs;
  for (const candidate of [points[low - 1], points[low]]) {
    if (candidate === undefined) continue;
    const gap = Math.abs(candidate - us);
    if (gap <= distance) {
      best = candidate;
      distance = gap;
    }
  }
  return best;
}

/** The lengths of the clips with clip `index` at `durationUs`: the ripple of a trim. */
export function rippled(
  clips: readonly SequenceClip[],
  index: number,
  durationUs: number,
): { atUs: number; durationUs: number }[] {
  let at = 0;
  return clips.map((clip, position) => {
    const length = position === index ? durationUs : clip.durationUs;
    const placed = { atUs: at, durationUs: length };
    at += length;
    return placed;
  });
}
