import { describe, expect, it } from "vitest";

import { skipTarget } from "./Player";

describe("skipTarget", () => {
  const skips = [
    { start: 3.1, end: 4.44 },
    { start: 9.1, end: 10 },
  ];
  const frame = 1 / 30;

  it("jumps to the end of a cut from half a frame before it starts", () => {
    expect(skipTarget(skips, 3.0, frame)).toBeNull();
    expect(skipTarget(skips, 3.09, frame)).toBe(4.44);
    expect(skipTarget(skips, 3.8, frame)).toBe(4.44);
    expect(skipTarget(skips, 9.5, frame)).toBe(10);
  });

  it("does not jump again right after landing at the end of a cut", () => {
    expect(skipTarget(skips, 4.44, frame)).toBeNull();
    expect(skipTarget(skips, 4.43, frame)).toBeNull();
    expect(skipTarget([], 3.5, frame)).toBeNull();
  });
});
