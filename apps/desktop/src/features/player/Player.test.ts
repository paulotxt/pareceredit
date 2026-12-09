import { describe, expect, it } from "vitest";

import { skipTarget } from "./Player";

describe("skipTarget", () => {
  const fps = 30;
  const at = (frame: number): number => frame / fps;
  // Frames 93 to 132 are cut: 3.1 s is frame 93, 4.44 s is nearest to frame 133.
  const skips = [
    { start: 3.1, end: 4.44 },
    { start: 9.1, end: 10 },
  ];

  it("jumps when the last frame before a cut is presented, not earlier", () => {
    expect(skipTarget(skips, at(91), fps)).toBeNull();
    expect(skipTarget(skips, at(92), fps)).toBeCloseTo(133.5 / fps, 9);
  });

  it("jumps from anywhere inside a cut to the middle of the first frame after it", () => {
    expect(skipTarget(skips, at(93), fps)).toBeCloseTo(133.5 / fps, 9);
    expect(skipTarget(skips, at(132), fps)).toBeCloseTo(133.5 / fps, 9);
    expect(skipTarget(skips, 9.5, fps)).toBeCloseTo(300.5 / fps, 9);
  });

  it("does not jump again once past the cut", () => {
    expect(skipTarget(skips, at(133), fps)).toBeNull();
    expect(skipTarget(skips, 133.5 / fps, fps)).toBeNull();
    expect(skipTarget([], 3.5, fps)).toBeNull();
  });

  it("handles a cut at the very start and one too short to remove a frame", () => {
    // The first frame is already cut: the jump is made from it.
    expect(skipTarget([{ start: 0, end: 0.94 }], 0, fps)).toBeCloseTo(28.5 / fps, 9);
    expect(skipTarget([{ start: 1, end: 1.01 }], at(29), fps)).toBeNull();
    expect(skipTarget([{ start: 1, end: 1.01 }], at(30), fps)).toBeNull();
  });

  it("goes through cuts that follow each other", () => {
    // One kept frame (150) between two cuts.
    const chained = [
      { start: 4, end: 5 },
      { start: 151 / fps, end: 6 },
    ];
    expect(skipTarget(chained, at(119), fps)).toBeCloseTo(150.5 / fps, 9);
    expect(skipTarget(chained, at(150), fps)).toBeCloseTo(180.5 / fps, 9);
  });
});
