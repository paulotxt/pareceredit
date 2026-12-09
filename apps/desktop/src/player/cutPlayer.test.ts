import { describe, expect, it } from "vitest";

import { isLastFrame, seekTarget } from "./cutPlayer";

describe("cut player timing", () => {
  it("seeks to the middle of the frame", () => {
    expect(seekTarget(2, 30)).toBeCloseTo(2 + 1 / 60, 10);
  });

  it("recognises the last frame of a piece", () => {
    // A piece ending at 1 s at 30 fps: its last frame starts at 29/30 s.
    expect(isLastFrame(28 / 30, 1, 30)).toBe(false);
    expect(isLastFrame(29 / 30, 1, 30)).toBe(true);
    // Tolerates the timestamp jitter of real files.
    expect(isLastFrame(29 / 30 - 0.004, 1, 30)).toBe(true);
    // A dropped frame must not make the piece run forever.
    expect(isLastFrame(31 / 30, 1, 30)).toBe(true);
  });
});
