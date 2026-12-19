import type { TransitionKindView } from "../../bindings";

import type { SequenceClip } from "./sequence";

/**
 * The transitions on the timeline of the sequence (ADR 0030, item 13): a
 * block over each seam with one, as wide as its window, in a band at the
 * foot of the row of clips; a button on each seam without one. The band
 * leaves the rest of the row to choosing, moving and trimming the clips.
 */

/** The height of the band, at the foot of the row of clips. */
export const TRANSITION_BAND = 14;
/** Half the width of the button that adds a transition on a seam. */
export const ADD_HALF_PIXELS = 7;
/** How close to the edge of a block a press drags its length. */
export const BLOCK_EDGE_PIXELS = 4;
/** The narrowest a block is drawn, so a short one can still be clicked. */
export const BLOCK_MIN_PIXELS = 8;
/** The length of a new transition: `ae_core::sequence::DEFAULT_TRANSITION`. */
export const DEFAULT_TRANSITION_US = 500_000;
/** The longest a transition may be: `ae_core::sequence::MAX_TRANSITION`. */
export const MAX_TRANSITION_US = 3_000_000;
/** The shortest a drag makes it: 2 frames down to 20 frames a second. */
export const MIN_TRANSITION_US = 100_000;

/** One transition, where it sits in the sequence, in microseconds. */
export interface TransitionBlock {
  /** The clip it enters, and its place in the sequence. */
  clipId: number;
  index: number;
  kind: TransitionKindView;
  /** The length asked for. */
  durationUs: number;
  /** The cut it is centred on. */
  seamUs: number;
  /** Its window as the export makes it; both 0 when it does not fit. */
  beforeUs: number;
  afterUs: number;
  fits: boolean;
}

export function blocksOf(clips: readonly SequenceClip[]): TransitionBlock[] {
  const blocks: TransitionBlock[] = [];
  clips.forEach((clip, index) => {
    if (index === 0 || clip.entry === null) return;
    blocks.push({
      clipId: clip.id,
      index,
      kind: clip.entry.kind,
      durationUs: clip.entry.durationUs,
      seamUs: clip.atUs,
      beforeUs: clip.window?.beforeUs ?? 0,
      afterUs: clip.window?.afterUs ?? 0,
      fits: clip.window !== null,
    });
  });
  return blocks;
}

/** The length a drag of the edge of a block to `pointerUs` asks for: the same on both sides. */
export function dragDuration(seamUs: number, pointerUs: number): number {
  const asked = Math.round((2 * Math.abs(pointerUs - seamUs)) / 1000) * 1000;
  return Math.min(MAX_TRANSITION_US, Math.max(MIN_TRANSITION_US, asked));
}

/**
 * The window a length would get while it is dragged, before the Rust side
 * answers: half on each side, at most half of each clip (ADR 0030, item 3,
 * without the rounding to frames).
 */
export function draggedWindow(
  clips: readonly SequenceClip[],
  index: number,
  durationUs: number,
): { beforeUs: number; afterUs: number } {
  const before = clips[index - 1];
  const after = clips[index];
  return {
    beforeUs: Math.min(durationUs / 2, (before?.durationUs ?? 0) / 2),
    afterUs: Math.min(durationUs / 2, (after?.durationUs ?? 0) / 2),
  };
}

/** The pixels a block covers: its window, at least `BLOCK_MIN_PIXELS` wide around the seam. */
export function blockSpan(
  block: Pick<TransitionBlock, "seamUs" | "beforeUs" | "afterUs">,
  xOf: (us: number) => number,
): { left: number; right: number } {
  const seam = xOf(block.seamUs);
  return {
    left: Math.min(xOf(block.seamUs - block.beforeUs), seam - BLOCK_MIN_PIXELS / 2),
    right: Math.max(xOf(block.seamUs + block.afterUs), seam + BLOCK_MIN_PIXELS / 2),
  };
}

export type TransitionHit =
  | { kind: "edge"; block: TransitionBlock; side: "start" | "end" }
  | { kind: "body"; block: TransitionBlock }
  | { kind: "add"; index: number };

/**
 * What a press at `x` in the band reaches: the edge of a block, its body,
 * or the button of a seam without a transition (the seam before `index`).
 */
export function transitionHit(
  clips: readonly SequenceClip[],
  blocks: readonly TransitionBlock[],
  xOf: (us: number) => number,
  x: number,
): TransitionHit | null {
  for (const block of blocks) {
    const { left, right } = blockSpan(block, xOf);
    if (x < left - BLOCK_EDGE_PIXELS || x > right + BLOCK_EDGE_PIXELS) continue;
    if (right - left > 3 * BLOCK_EDGE_PIXELS) {
      if (Math.abs(x - left) <= BLOCK_EDGE_PIXELS) return { kind: "edge", block, side: "start" };
      if (Math.abs(x - right) <= BLOCK_EDGE_PIXELS) return { kind: "edge", block, side: "end" };
    }
    if (x >= left && x <= right) return { kind: "body", block };
  }
  for (let index = 1; index < clips.length; index += 1) {
    const clip = clips[index];
    if (clip === undefined || clip.entry !== null) continue;
    if (Math.abs(x - xOf(clip.atUs)) <= ADD_HALF_PIXELS) return { kind: "add", index };
  }
  return null;
}
