import { describe, expect, it } from "vitest";

import { frameAt, overlayAlpha, overlayFrames } from "./sequenceOverlay";

// The numbers of the test of `ae_core::sequence` (ADR 0031, item 10).
describe("the frames and the opacity of an overlay of the sequence", () => {
  const rate = [30, 1] as const;

  it("shows an overlay by the middle of each frame", () => {
    expect(overlayFrames(1_000_000, 3_000_000, rate)).toEqual([30, 90]);
    expect(overlayFrames(1_016_667, 3_000_000, rate)[0]).toBe(31);
    expect(overlayFrames(1_016_666, 3_000_000, rate)[0]).toBe(30);
    expect(overlayFrames(1_000_000, 2_000_000, [30_000, 1001])).toEqual([30, 60]);
  });

  it("fades by the middle of each frame", () => {
    const alpha = (n: number) =>
      overlayAlpha(n, rate, [1_000_000, 3_000_000], [400_000, 250_000], 0.8);
    expect(alpha(29)).toBe(0);
    expect(alpha(30)).toBeCloseTo((0.8 * (0.5 / 30)) / 0.4, 12);
    expect(alpha(35)).toBeCloseTo((0.8 * (5.5 / 30)) / 0.4, 12);
    expect(alpha(60)).toBe(0.8);
    expect(alpha(89)).toBeCloseTo((0.8 * (0.5 / 30)) / 0.25, 12);
    expect(alpha(90)).toBe(0);
    expect(overlayAlpha(30, rate, [1_000_000, 3_000_000], [0, 0], 0.8)).toBe(0.8);
  });

  it("finds the frame on screen from the time of the export", () => {
    expect(frameAt(1, rate)).toBe(30);
    expect(frameAt(29 / 30, rate)).toBe(29);
    expect(frameAt(1001 / 30000, [30_000, 1001])).toBe(1);
  });
});
