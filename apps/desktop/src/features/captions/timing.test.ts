import { describe, expect, it } from "vitest";

import { frameStartMicros, outputFrame } from "./timing";

describe("output frames", () => {
  // 0-10 and 25-50 kept, at 25 fps: frame 25 of the source is frame 10 of the output.
  const spans = [
    { start: 0, end: 10 },
    { start: 25, end: 50 },
  ];

  it("skip the cut frames", () => {
    expect(outputFrame(spans, 0, 25)).toBe(0);
    expect(outputFrame(spans, 9 / 25, 25)).toBe(9);
    expect(outputFrame(spans, 10 / 25, 25)).toBeNull();
    expect(outputFrame(spans, 25 / 25, 25)).toBe(10);
    expect(outputFrame(spans, 49 / 25 + 0.001, 25)).toBe(34);
    expect(outputFrame(spans, 2, 25)).toBeNull();
  });

  it("start where the Rust side says", () => {
    // Values of FrameRate::frame_start in ae-core.
    expect(frameStartMicros(0, [30000, 1001])).toBe(0);
    expect(frameStartMicros(1, [30000, 1001])).toBe(33_367);
    expect(frameStartMicros(3, [30000, 1001])).toBe(100_100);
    expect(frameStartMicros(25, [25, 1])).toBe(1_000_000);
    expect(frameStartMicros(431_999, [60, 1])).toBe(7_199_983_334);
  });
});
