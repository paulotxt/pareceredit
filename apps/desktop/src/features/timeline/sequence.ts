/**
 * The sequence of several videos on the interface side: the mirror of
 * `ae_core::sequence::SequenceMap` (docs/adr/0025-decisoes-da-sprint-13.md,
 * item 4). Times are microseconds, exact as numbers up to 2^53.
 *
 * Where each clip sits in the sequence and how long it lasts come from Rust
 * (`atUs`, `durationUs`) and are never summed again here: the export puts
 * the clips there. The mirror maps inside one clip, through the cuts of its
 * video, which close inside every clip of that video.
 */

import type { SequenceView, TransitionKindView } from "../../bindings";

/** The cuts of one video, merged and sorted, with what they remove before each. */
export interface VideoCuts {
  assetId: number;
  durationUs: number;
  starts: Float64Array;
  ends: Float64Array;
  /** Output time at which the kept piece after cut `k` starts: `ends[k]` less all the cut time up to it. */
  removedThrough: Float64Array;
}

export interface SequenceClip {
  id: number;
  assetId: number;
  startUs: number;
  endUs: number;
  atUs: number;
  durationUs: number;
  /** Output time of its entry in the edited timeline of its video. */
  outputStartUs: number;
  /** The transition from the clip before (ADR 0030, item 1). */
  entry: { kind: TransitionKindView; durationUs: number } | null;
  /** Its window as the export makes it; null when it does not fit. */
  window: { beforeUs: number; afterUs: number } | null;
}

export interface Sequence {
  clips: SequenceClip[];
  durationUs: number;
  videos: Map<number, VideoCuts>;
}

export function videoCuts(
  assetId: number,
  durationUs: number,
  cuts: readonly { startUs: number | null; endUs: number | null }[],
): VideoCuts {
  const count = cuts.length;
  const starts = new Float64Array(count);
  const ends = new Float64Array(count);
  const removedThrough = new Float64Array(count);
  let removed = 0;
  cuts.forEach((cut, index) => {
    const start = cut.startUs ?? 0;
    const end = cut.endUs ?? 0;
    starts[index] = start;
    ends[index] = end;
    removed += end - start;
    removedThrough[index] = removed;
  });
  return { assetId, durationUs, starts, ends, removedThrough };
}

/** Index of the first cut that ends after `sourceUs`. */
function cutAfter(video: VideoCuts, sourceUs: number): number {
  let low = 0;
  let high = video.ends.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((video.ends[middle] ?? 0) <= sourceUs) low = middle + 1;
    else high = middle;
  }
  return low;
}

/**
 * Output time of a source instant of the video; an instant inside a cut
 * maps to the join that replaced it (`TimeMap::to_output_clamped`).
 */
export function outputAt(video: VideoCuts, sourceUs: number): number {
  const index = cutAfter(video, sourceUs);
  const before = index > 0 ? (video.removedThrough[index - 1] ?? 0) : 0;
  const total = video.removedThrough[video.removedThrough.length - 1] ?? 0;
  if (sourceUs >= video.durationUs) return video.durationUs - total;
  const start = video.starts[index];
  // Inside cut `index`: the join, where the kept piece after it starts.
  const at = start !== undefined && sourceUs > start ? start : sourceUs;
  return Math.max(0, at - before);
}

/** Source instant shown at an output time of the video (`TimeMap::to_source`). */
export function sourceAt(video: VideoCuts, outputUs: number): number | null {
  if (outputUs < 0) return null;
  const total = video.removedThrough[video.removedThrough.length - 1] ?? 0;
  if (outputUs >= video.durationUs - total) return null;
  // The kept piece after cut k starts at output ends[k] - removedThrough[k];
  // find the last cut whose following piece starts at or before `outputUs`.
  let low = 0;
  let high = video.ends.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    const pieceStart = (video.ends[middle] ?? 0) - (video.removedThrough[middle] ?? 0);
    if (pieceStart <= outputUs) low = middle + 1;
    else high = middle;
  }
  const removed = low > 0 ? (video.removedThrough[low - 1] ?? 0) : 0;
  return outputUs + removed;
}

export function sequenceOf(view: SequenceView): Sequence {
  const videos = new Map<number, VideoCuts>();
  for (const video of view.videos) {
    videos.set(video.assetId, videoCuts(video.assetId, video.durationUs ?? 0, video.cuts));
  }
  const clips = view.clips.map((clip) => {
    const startUs = clip.startUs ?? 0;
    const video = videos.get(clip.assetId);
    return {
      id: clip.id,
      assetId: clip.assetId,
      startUs,
      endUs: clip.endUs ?? 0,
      atUs: clip.atUs ?? 0,
      durationUs: clip.durationUs ?? 0,
      outputStartUs: video === undefined ? 0 : outputAt(video, startUs),
      entry:
        clip.entry === undefined || clip.entry === null
          ? null
          : { kind: clip.entry.kind, durationUs: clip.entry.durationUs ?? 0 },
      window:
        clip.window === undefined || clip.window === null
          ? null
          : { beforeUs: clip.window.beforeUs ?? 0, afterUs: clip.window.afterUs ?? 0 },
    };
  });
  return { clips, durationUs: view.durationUs ?? 0, videos };
}

/** The clip shown at a sequence instant, `[at, at + duration)`; -1 outside. */
export function clipIndexAt(sequence: Sequence, atUs: number): number {
  if (atUs < 0 || atUs >= sequence.durationUs) return -1;
  let low = 0;
  let high = sequence.clips.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    const clip = sequence.clips[middle];
    if (clip !== undefined && clip.atUs + clip.durationUs <= atUs) low = middle + 1;
    else high = middle;
  }
  return low < sequence.clips.length ? low : -1;
}

export interface SequencePoint {
  index: number;
  assetId: number;
  sourceUs: number;
}

/** The video instant shown at a sequence instant (`SequenceMap::to_source`). */
export function toSource(sequence: Sequence, atUs: number): SequencePoint | null {
  const index = clipIndexAt(sequence, atUs);
  const clip = sequence.clips[index];
  if (clip === undefined) return null;
  const video = sequence.videos.get(clip.assetId);
  if (video === undefined) return null;
  const sourceUs = sourceAt(video, clip.outputStartUs + (atUs - clip.atUs));
  return sourceUs === null ? null : { index, assetId: clip.assetId, sourceUs };
}

/**
 * The sequence instant where clip `index` shows the video instant
 * `sourceUs`; null when that instant is cut or outside the clip.
 */
export function toSequence(sequence: Sequence, index: number, sourceUs: number): number | null {
  const clip = sequence.clips[index];
  if (clip === undefined || sourceUs < clip.startUs || sourceUs >= clip.endUs) return null;
  const video = sequence.videos.get(clip.assetId);
  if (video === undefined) return null;
  const cut = cutAfter(video, sourceUs);
  const start = video.starts[cut];
  if (start !== undefined && sourceUs >= start) return null;
  const inside = outputAt(video, sourceUs) - clip.outputStartUs;
  return inside >= 0 && inside < clip.durationUs ? clip.atUs + inside : null;
}

/** The length the mirror finds for clip `index`; Rust's `durationUs` is what counts. */
export function mirrorDuration(sequence: Sequence, index: number): number {
  const clip = sequence.clips[index];
  if (clip === undefined) return 0;
  const video = sequence.videos.get(clip.assetId);
  if (video === undefined) return 0;
  return Math.max(0, outputAt(video, clip.endUs) - clip.outputStartUs);
}

/**
 * The seams inside the clips, in sequence time and sorted: where a cut of
 * the video was closed. The edges of the clips are not in it.
 */
export function seamsOf(sequence: Sequence): Float64Array {
  const seams: number[] = [];
  for (const clip of sequence.clips) {
    const video = sequence.videos.get(clip.assetId);
    if (video === undefined || clip.durationUs <= 0) continue;
    // The cuts that start inside the clip and end before its exit.
    for (let cut = cutAfter(video, clip.startUs); cut < video.starts.length; cut += 1) {
      const start = video.starts[cut] ?? 0;
      const end = video.ends[cut] ?? 0;
      if (start >= clip.endUs) break;
      if (start <= clip.startUs || end >= clip.endUs) continue;
      seams.push(clip.atUs + (outputAt(video, start) - clip.outputStartUs));
    }
  }
  return Float64Array.from(seams);
}

/**
 * Where the playhead goes when a panel asks for the instant `sourceUs` of
 * video `assetId` (ADR 0025, clarification of item 12): in clip `current`
 * when it is of that video and the instant is inside it, else in the first
 * clip of the video that has it inside. An instant that a cut removed lands
 * on the seam where the cut was closed. An instant outside every clip of the
 * video lands on the nearest edge of one; null when no clip is of it.
 */
export function landingOf(
  sequence: Sequence,
  assetId: number,
  sourceUs: number,
  current: number,
): number | null {
  const inside = (index: number): number | null => {
    const clip = sequence.clips[index];
    if (clip === undefined || clip.assetId !== assetId) return null;
    if (sourceUs < clip.startUs || sourceUs >= clip.endUs || clip.durationUs <= 0) return null;
    const video = sequence.videos.get(assetId);
    if (video === undefined) return null;
    const offset = outputAt(video, sourceUs) - clip.outputStartUs;
    return clip.atUs + Math.min(clip.durationUs - 1, Math.max(0, offset));
  };
  const here = inside(current);
  if (here !== null) return here;
  let nearest: number | null = null;
  let distance = Infinity;
  for (let index = 0; index < sequence.clips.length; index += 1) {
    const clip = sequence.clips[index];
    if (clip === undefined || clip.assetId !== assetId || clip.durationUs <= 0) continue;
    const found = inside(index);
    if (found !== null) return found;
    const before = clip.startUs - sourceUs;
    const after = sourceUs - (clip.endUs - 1);
    if (before > 0 && before < distance) {
      distance = before;
      nearest = clip.atUs;
    } else if (after > 0 && after < distance) {
      distance = after;
      nearest = clip.atUs + clip.durationUs - 1;
    }
  }
  return nearest;
}
