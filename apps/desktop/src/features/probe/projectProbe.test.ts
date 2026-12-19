import { describe, expect, it } from "vitest";

import type { PlayClip } from "@/features/player/sequencePlayback";

import { clipJumps, outputSeconds, piecesOf } from "./projectProbe";

/** 1 s to 1.8 s of a 25 fps video, without 1.2 s to 1.36 s. */
const CLIP: PlayClip = {
  index: 0,
  clipId: 1,
  assetId: 1,
  url: "x",
  fps: 25,
  startUs: 1_000_000,
  endUs: 1_800_000,
  skips: [{ start: 1.2, end: 1.36 }],
  firstFrame: 25,
  lastFrame: 44,
  atUs: 0,
  entry: null,
};

describe("the probe of the sequence of a project", () => {
  it("counts the time inside a clip without its cut", () => {
    expect(outputSeconds(CLIP, 1)).toBe(0);
    expect(outputSeconds(CLIP, 1.1)).toBeCloseTo(0.1);
    expect(outputSeconds(CLIP, 1.4)).toBeCloseTo(0.24);
    expect(piecesOf(CLIP)).toEqual([
      { start: 1, end: 1.2 },
      { start: 1.36, end: 1.8 },
    ]);
  });

  it("measures the jump over the cut and the frame it must resume on", () => {
    // Frames 25 to 29, then 34 on, 40 ms apart, as a player on time shows them.
    const frames = [25, 26, 27, 28, 29, 34, 35, 36].map((frame, at) => ({
      mediaTime: frame / 25,
      displayTime: at * 40,
    }));
    const [jump] = clipJumps([CLIP], [frames]);
    expect(jump?.delayFrames).toBeCloseTo(0);
    expect(jump?.resumedTime).toBeCloseTo(35 / 25);
    expect(jump?.expectedTime).toBeCloseTo(35 / 25);
    // Control: a frame of the cut on screen resumes one frame early.
    const late = [25, 26, 27, 28, 29, 33, 34, 35].map((frame, at) => ({
      mediaTime: frame / 25,
      displayTime: at * 40,
    }));
    const [wrong] = clipJumps([CLIP], [late]);
    expect(Math.abs((wrong?.resumedTime ?? 0) - (wrong?.expectedTime ?? 0))).toBeGreaterThan(0.02);
  });
});
