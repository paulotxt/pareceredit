/**
 * What the player of the sequence needs to know of each clip (ADR 0025,
 * item 12 and the note on its proof): which proxy it plays, at what rate,
 * the cuts it jumps over inside the clip, and its first and last frames,
 * counted the way the export counts them. Pure functions, tested without a
 * browser.
 */

import type { Sequence } from "@/features/timeline/sequence";

import type { Skip } from "./Player";
import type { EntryWindow } from "./transitionPlayback";

export interface PlayClip {
  index: number;
  /** The operation of the clip. */
  clipId: number;
  assetId: number;
  /** The proxy of its video; null while there is none. */
  url: string | null;
  /** Frames per second of that proxy. */
  fps: number;
  /** Entry and exit in the video, in microseconds. */
  startUs: number;
  endUs: number;
  /** The cuts of the video that reach into the clip, in seconds. */
  skips: Skip[];
  /** The first and the last frame the clip shows, at `fps`. */
  firstFrame: number;
  lastFrame: number;
  /** Where the clip starts in the sequence, in microseconds. */
  atUs: number;
  /** The transition into the clip, as the export makes it (ADR 0030). */
  entry: EntryWindow | null;
}

/** The proxy of a video and its rate; null when it has none yet. */
export type ProxyOf = (assetId: number) => { url: string | null; fps: number };

/** Frames `[first, kept)` a cut removes at `fps`, as `skipTarget` counts them. */
function cutFrames(skip: Skip, fps: number): [number, number] {
  return [Math.round(skip.start * fps), Math.round(skip.end * fps)];
}

/** The frame itself when it is kept; else the first kept after the cut it is in. */
export function keptFrom(skips: readonly Skip[], fps: number, frame: number): number {
  let at = frame;
  for (const skip of skips) {
    const [first, kept] = cutFrames(skip, fps);
    if (kept > first && at >= first && at < kept) at = kept;
  }
  return at;
}

/** The frame itself when it is kept; else the last kept before the cut it is in. */
function keptUntil(skips: readonly Skip[], fps: number, frame: number): number {
  let at = frame;
  for (let index = skips.length - 1; index >= 0; index -= 1) {
    const skip = skips[index];
    if (skip === undefined) continue;
    const [first, kept] = cutFrames(skip, fps);
    if (kept > first && at >= first && at < kept) at = first - 1;
  }
  return at;
}

/** The transition into a clip, by its operation; null where there is none. */
export type EntryOf = (clipId: number) => EntryWindow | null;

/** The clips of `sequence` as the player plays them. */
export function playlist(
  sequence: Sequence,
  proxyOf: ProxyOf,
  entryOf: EntryOf = () => null,
): PlayClip[] {
  return sequence.clips.map((clip, index) => {
    const { url, fps } = proxyOf(clip.assetId);
    const video = sequence.videos.get(clip.assetId);
    const skips: Skip[] = [];
    if (video !== undefined) {
      for (let cut = 0; cut < video.starts.length; cut += 1) {
        const start = video.starts[cut] ?? 0;
        const end = video.ends[cut] ?? 0;
        const skip = { start: start / 1_000_000, end: end / 1_000_000 };
        if (start < clip.endUs && end > clip.startUs) skips.push(skip);
      }
    }
    const firstFrame = keptFrom(skips, fps, Math.round((clip.startUs * fps) / 1_000_000));
    const lastFrame = keptUntil(skips, fps, Math.round((clip.endUs * fps) / 1_000_000) - 1);
    const entry = index === 0 ? null : entryOf(clip.id);
    return {
      index,
      clipId: clip.id,
      assetId: clip.assetId,
      url,
      fps,
      startUs: clip.startUs,
      endUs: clip.endUs,
      skips,
      firstFrame,
      lastFrame: Math.max(firstFrame, lastFrame),
      atUs: clip.atUs,
      entry,
    };
  });
}

/** The middle of a frame, so the rounding of a timestamp cannot land on the one before. */
export const frameSeconds = (clip: PlayClip, frame: number): number => (frame + 0.5) / clip.fps;

/**
 * The start of the frame of a video at `fps` that is on screen at
 * `mediaTime`: the time of a presented frame (a hair under its start, at
 * times) or of a seek, which lands in the middle of its frame. The layers
 * are drawn for it, as the playback draws them for the frames it presents:
 * drawn for the middle, the subtitles of a 30 fps clip showed those of the
 * next frame after every seek and on the entry of every seam (S14-A1).
 */
export function frameStartSeconds(mediaTime: number, fps: number): number {
  return Math.floor(mediaTime * fps + 0.01) / fps;
}

/** Where the element of a clip waits: the middle of its first frame. */
export const entrySeconds = (clip: PlayClip): number => frameSeconds(clip, clip.firstFrame);

/** Where to show the video instant `sourceUs` of a clip: its frame, inside the clip. */
export function seekSeconds(clip: PlayClip, sourceUs: number): number {
  const frame = keptFrom(clip.skips, clip.fps, Math.floor((sourceUs * clip.fps) / 1_000_000));
  return frameSeconds(clip, Math.min(clip.lastFrame, Math.max(clip.firstFrame, frame)));
}

/** Whether the frame at `mediaTime` is the last of the clip, or past it. */
export const isLastFrame = (clip: PlayClip, mediaTime: number): boolean =>
  Math.round(mediaTime * clip.fps) >= clip.lastFrame;

/**
 * When the element that waits takes over, in the clock of the animation
 * frames: once the last frame of the clip that ends was on screen for its
 * own duration (the first adjustment of the proof). Eight milliseconds of
 * margin let the first animation frame at or after that moment do it.
 */
export const handoverDue = (expectedDisplayTime: number, fps: number): number =>
  expectedDisplayTime + 1000 / fps - 8;
