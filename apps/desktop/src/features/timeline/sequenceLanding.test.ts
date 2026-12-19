import { describe, expect, it } from "vitest";

import { landingOf, outputAt, videoCuts, type Sequence } from "./sequence";

/**
 * Video 1: 60 s with a cut at 10–12 s. Video 2: 30 s. The sequence is
 * A1 (video 1, 0–20 s: 18 s), B (video 2, 5–15 s: 10 s), A2 (video 1,
 * 30–40 s: 10 s).
 */
function sample(): Sequence {
  const one = videoCuts(1, 60_000_000, [{ startUs: 10_000_000, endUs: 12_000_000 }]);
  const two = videoCuts(2, 30_000_000, []);
  const clip = (id: number, assetId: number, startUs: number, endUs: number, atUs: number) => {
    const video = assetId === 1 ? one : two;
    const outputStartUs = outputAt(video, startUs);
    return {
      id,
      assetId,
      startUs,
      endUs,
      atUs,
      durationUs: outputAt(video, endUs) - outputStartUs,
      outputStartUs,
      entry: null,
      window: null,
    };
  };
  const clips = [
    clip(1, 1, 0, 20_000_000, 0),
    clip(2, 2, 5_000_000, 15_000_000, 18_000_000),
    clip(3, 1, 30_000_000, 40_000_000, 28_000_000),
  ];
  return {
    clips,
    durationUs: 38_000_000,
    videos: new Map([
      [1, one],
      [2, two],
    ]),
  };
}

describe("where a panel's go-to lands in the sequence", () => {
  const sequence = sample();

  it("lands in the clip on screen when it has the instant, else in the first that has it", () => {
    expect(landingOf(sequence, 1, 35_000_000, 0)).toBe(33_000_000);
    expect(landingOf(sequence, 1, 5_000_000, 2)).toBe(5_000_000);
    expect(landingOf(sequence, 2, 6_000_000, 0)).toBe(19_000_000);
  });

  it("lands on the seam of a cut it asks for", () => {
    // 10.5 s is cut: the seam is at 10 s of the sequence.
    expect(landingOf(sequence, 1, 10_500_000, 0)).toBe(10_000_000);
    expect(landingOf(sequence, 1, 10_000_000, 0)).toBe(10_000_000);
    // Control: right after the cut is the same place, and 1 s later is 1 s later.
    expect(landingOf(sequence, 1, 12_000_000, 0)).toBe(10_000_000);
    expect(landingOf(sequence, 1, 13_000_000, 0)).toBe(11_000_000);
  });

  it("lands on the nearest edge of a clip of the video when no clip has the instant", () => {
    // 25 s: 5 s past the end of A1, 5 s before A2; A1 is found first.
    expect(landingOf(sequence, 1, 24_000_000, 0)).toBe(17_999_999);
    expect(landingOf(sequence, 1, 27_000_000, 0)).toBe(28_000_000);
    expect(landingOf(sequence, 2, 1_000_000, 0)).toBe(18_000_000);
    expect(landingOf(sequence, 2, 29_000_000, 0)).toBe(27_999_999);
  });

  it("has no place for a video that is not in the sequence", () => {
    expect(landingOf(sequence, 3, 1_000_000, 0)).toBeNull();
  });
});
