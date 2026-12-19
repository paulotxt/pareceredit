import { describe, expect, it } from "vitest";

import type { SequenceClip } from "./sequence";
import {
  blocksOf,
  blockSpan,
  BLOCK_MIN_PIXELS,
  dragDuration,
  draggedWindow,
  MAX_TRANSITION_US,
  MIN_TRANSITION_US,
  transitionHit,
} from "./transitionLane";

/** Three clips of 4, 2 and 6 s; the 2nd enters by a dissolve of 1 s, the 3rd by a cut. */
function clips(): SequenceClip[] {
  const lengths = [4_000_000, 2_000_000, 6_000_000];
  let at = 0;
  return lengths.map((length, index) => {
    const clip: SequenceClip = {
      id: index + 1,
      assetId: 1,
      startUs: 0,
      endUs: length,
      atUs: at,
      durationUs: length,
      outputStartUs: 0,
      entry: index === 1 ? { kind: "dissolve", durationUs: 1_000_000 } : null,
      window: index === 1 ? { beforeUs: 500_000, afterUs: 500_000 } : null,
    };
    at += length;
    return clip;
  });
}

/** The value, failing the test when it is missing. */
function present<T>(value: T | undefined): T {
  if (value === undefined) throw new Error("missing");
  return value;
}

// 1 pixel a 10 ms.
const xOf = (us: number): number => us / 10_000;

describe("the transitions on the timeline of the sequence", () => {
  it("sit on the seam of the clip they enter, as wide as their window", () => {
    const block = present(blocksOf(clips())[0]);
    expect(block).toMatchObject({ clipId: 2, index: 1, seamUs: 4_000_000, fits: true });
    expect(blockSpan(block, xOf)).toEqual({ left: 350, right: 450 });
  });

  it("are drawn wide enough to click when they do not fit", () => {
    const row = clips();
    present(row[1]).window = null;
    const block = present(blocksOf(row)[0]);
    expect(block.fits).toBe(false);
    expect(blockSpan(block, xOf)).toEqual({
      left: 400 - BLOCK_MIN_PIXELS / 2,
      right: 400 + BLOCK_MIN_PIXELS / 2,
    });
  });

  it("never come before the first clip", () => {
    const row = clips();
    present(row[0]).entry = { kind: "black", durationUs: 500_000 };
    expect(blocksOf(row).map((block) => block.clipId)).toEqual([2]);
  });

  it("are reached by their edges, their body and the button of a seam without one", () => {
    const row = clips();
    const blocks = blocksOf(row);
    expect(transitionHit(row, blocks, xOf, 351)).toMatchObject({ kind: "edge", side: "start" });
    expect(transitionHit(row, blocks, xOf, 449)).toMatchObject({ kind: "edge", side: "end" });
    expect(transitionHit(row, blocks, xOf, 400)).toMatchObject({ kind: "body" });
    // The seam of 6 s, before the 3rd clip.
    expect(transitionHit(row, blocks, xOf, 603)).toEqual({ kind: "add", index: 2 });
    expect(transitionHit(row, blocks, xOf, 520)).toBeNull();
    // No button before the first clip.
    expect(transitionHit(row, blocks, xOf, 2)).toBeNull();
  });

  it("change length the same on both sides of the seam, within the limits", () => {
    expect(dragDuration(4_000_000, 4_750_000)).toBe(1_500_000);
    expect(dragDuration(4_000_000, 3_250_000)).toBe(1_500_000);
    expect(dragDuration(4_000_000, 4_000_100)).toBe(MIN_TRANSITION_US);
    expect(dragDuration(4_000_000, 9_000_000)).toBe(MAX_TRANSITION_US);
  });

  it("show the dragged length cut to half of each clip", () => {
    // The 2nd clip lasts 2 s: no more than 1 s on its side.
    expect(draggedWindow(clips(), 1, 3_000_000)).toEqual({
      beforeUs: 1_500_000,
      afterUs: 1_000_000,
    });
  });
});
