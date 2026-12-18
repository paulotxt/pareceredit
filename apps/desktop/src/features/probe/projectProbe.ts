/**
 * What the probe of the sequence of a real project counts at each frame the
 * player presents (ADR 0027, items 11 and 13): the jumps over the cuts
 * inside each clip, the clip of every layer of the stage on screen, and the
 * position of the treated voice and of the music against the picture.
 */

import type { PlayClip } from "@/features/player/sequencePlayback";

import { measureJumps, type Piece, type ShownFrame } from "./jumps";

/**
 * Seconds of `clip` before the source instant `mediaTime`: the time inside
 * the clip, without what its cuts take away.
 */
export function outputSeconds(clip: PlayClip, mediaTime: number): number {
  const start = clip.startUs / 1_000_000;
  let removed = 0;
  for (const skip of clip.skips) {
    const from = Math.max(skip.start, start);
    const to = Math.min(skip.end, mediaTime);
    if (to > from) removed += to - from;
  }
  return Math.max(0, mediaTime - start - removed);
}

/** The kept pieces of `clip`, in seconds of its video. */
export function piecesOf(clip: PlayClip): Piece[] {
  const pieces: Piece[] = [];
  let from = clip.startUs / 1_000_000;
  const end = clip.endUs / 1_000_000;
  for (const skip of [...clip.skips].sort((a, b) => a.start - b.start)) {
    if (skip.start > from) pieces.push({ start: from, end: Math.min(skip.start, end) });
    from = Math.max(from, skip.end);
  }
  if (end > from) pieces.push({ start: from, end });
  return pieces;
}

/** One jump over a cut inside a clip, with the frame it must resume on. */
export interface ClipJump {
  clip: number;
  delayFrames: number;
  /** The second frame shown after the cut, and the one it must be, in seconds. */
  resumedTime: number;
  expectedTime: number;
  fps: number;
}

/**
 * The jumps over the cuts inside every clip, from the frames each presented
 * on screen. As in S2-previa-pulos, the frame expected is the second of the
 * piece after the cut.
 */
export function clipJumps(clips: readonly PlayClip[], shown: readonly ShownFrame[][]): ClipJump[] {
  const jumps: ClipJump[] = [];
  clips.forEach((clip, index) => {
    const pieces = piecesOf(clip);
    const frames = shown[index] ?? [];
    measureJumps(pieces, frames, clip.fps).forEach((jump, at) => {
      const next = pieces[at + 1];
      if (next === undefined) return;
      jumps.push({
        clip: index,
        delayFrames: jump.delayFrames,
        resumedTime: jump.resumedTime,
        expectedTime: (Math.round(next.start * clip.fps) + 1) / clip.fps,
        fps: clip.fps,
      });
    });
  });
  return jumps;
}
