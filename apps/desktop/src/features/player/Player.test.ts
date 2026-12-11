import { describe, expect, it } from "vitest";

import { catchUpRate, nextShuttleRate, skipTarget, withMark } from "./Player";

describe("skipTarget", () => {
  const fps = 30;
  const at = (frame: number): number => frame / fps;
  // Frames 93 to 132 are cut: 3.1 s is frame 93, 4.44 s is nearest to frame 133.
  const skips = [
    { start: 3.1, end: 4.44 },
    { start: 9.1, end: 10 },
  ];
  /** Where a jump to `frame` lands: just inside it. */
  const landing = (frame: number): number => frame / fps + 0.001;

  it("jumps when the last frame before a cut is presented, not earlier", () => {
    expect(skipTarget(skips, at(91), fps)).toBeNull();
    expect(skipTarget(skips, at(92), fps)).toBeCloseTo(landing(133), 9);
  });

  it("jumps from anywhere inside a cut to the first frame after it", () => {
    expect(skipTarget(skips, at(93), fps)).toBeCloseTo(landing(133), 9);
    expect(skipTarget(skips, at(132), fps)).toBeCloseTo(landing(133), 9);
    expect(skipTarget(skips, 9.5, fps)).toBeCloseTo(landing(300), 9);
  });

  it("lands inside the first frame after the cut, near its start", () => {
    const target = skipTarget(skips, at(92), fps) ?? 0;
    expect(Math.round(target * fps)).toBe(133);
    expect(target).toBeGreaterThan(at(133));
    expect(target).toBeLessThan(at(133) + 0.1 / fps);
  });

  it("does not jump again once past the cut", () => {
    expect(skipTarget(skips, at(133), fps)).toBeNull();
    expect(skipTarget(skips, landing(133), fps)).toBeNull();
    expect(skipTarget([], 3.5, fps)).toBeNull();
  });

  it("handles a cut at the very start and one too short to remove a frame", () => {
    // The first frame is already cut: the jump is made from it.
    expect(skipTarget([{ start: 0, end: 0.94 }], 0, fps)).toBeCloseTo(landing(28), 9);
    expect(skipTarget([{ start: 1, end: 1.01 }], at(29), fps)).toBeNull();
    expect(skipTarget([{ start: 1, end: 1.01 }], at(30), fps)).toBeNull();
  });

  it("goes through cuts that follow each other", () => {
    // One kept frame (150) between two cuts.
    const chained = [
      { start: 4, end: 5 },
      { start: 151 / fps, end: 6 },
    ];
    expect(skipTarget(chained, at(119), fps)).toBeCloseTo(landing(150), 9);
    expect(skipTarget(chained, at(150), fps)).toBeCloseTo(landing(180), 9);
  });
});

describe("the treated voice catching up", () => {
  it("leaves a small drift alone and seeks only a large one", () => {
    expect(catchUpRate(0.01)).toBe(1);
    expect(catchUpRate(-0.01)).toBe(1);
    expect(catchUpRate(0.3)).toBeNull();
    expect(catchUpRate(-0.3)).toBeNull();
  });

  it("plays a late voice faster and an early one slower, by 5% at most", () => {
    expect(catchUpRate(-0.02)).toBeCloseTo(1.04);
    expect(catchUpRate(-0.046)).toBeCloseTo(1.05);
    expect(catchUpRate(0.02)).toBeCloseTo(0.96);
    expect(catchUpRate(0.2)).toBeCloseTo(0.95);
  });
});

describe("withMark", () => {
  const none = { in: null, out: null };

  it("keeps the stretch going forward from the in mark", () => {
    expect(withMark(none, "in", 2)).toEqual({ in: 2, out: null });
    expect(withMark({ in: 2, out: null }, "out", 5)).toEqual({ in: 2, out: 5 });
    // An in mark after the out mark, or an out mark before the in mark,
    // drops the other one.
    expect(withMark({ in: 2, out: 5 }, "in", 6)).toEqual({ in: 6, out: null });
    expect(withMark({ in: 2, out: 5 }, "out", 1)).toEqual({ in: null, out: 1 });
    expect(withMark({ in: 2, out: 5 }, "out", 2)).toEqual({ in: null, out: 2 });
  });
});

describe("nextShuttleRate", () => {
  it("doubles up to 4x", () => {
    expect([1, 2, 4].map(nextShuttleRate)).toEqual([2, 4, 4]);
  });
});
