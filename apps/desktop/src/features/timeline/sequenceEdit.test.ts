import { describe, expect, it } from "vitest";

import { outputAt, videoCuts, type SequenceClip } from "./sequence";
import { landingIndex, MIN_CLIP_US, rippled, snapped, trimmedClip } from "./sequenceEdit";

/** Clips of the given lengths, laid end to end. */
function clips(lengths: number[]): SequenceClip[] {
  let at = 0;
  return lengths.map((length, index) => {
    const clip = {
      id: index + 1,
      assetId: 1,
      startUs: 0,
      endUs: length,
      atUs: at,
      durationUs: length,
      outputStartUs: 0,
      entry: null,
      window: null,
    };
    at += length;
    return clip;
  });
}

describe("where a moved clip lands", () => {
  const row = clips([10, 20, 30]);

  it("goes before the first clip whose middle is past the pointer", () => {
    expect(landingIndex(row, -1, 0)).toBe(0);
    expect(landingIndex(row, -1, 4)).toBe(0);
    expect(landingIndex(row, -1, 6)).toBe(1);
    expect(landingIndex(row, -1, 21)).toBe(2);
    expect(landingIndex(row, -1, 59)).toBe(3);
  });

  it("lays the others out without the clip moved", () => {
    // Without the first clip the row is 20 + 30: the middle of the second is 35.
    expect(landingIndex(row, 0, 9)).toBe(0);
    expect(landingIndex(row, 0, 11)).toBe(1);
    expect(landingIndex(row, 0, 36)).toBe(2);
    expect(landingIndex(row, 2, 1000)).toBe(2);
  });
});

describe("an edge dragged", () => {
  // 10 s with 2–3 s cut: 9 s of output.
  const video = videoCuts(1, 10_000_000, [{ startUs: 2_000_000, endUs: 3_000_000 }]);
  const clip: SequenceClip = {
    id: 1,
    assetId: 1,
    startUs: 1_000_000,
    endUs: 6_000_000,
    atUs: 4_000_000,
    durationUs: 4_000_000,
    outputStartUs: outputAt(video, 1_000_000),
    entry: null,
    window: null,
  };

  it("ends where it was dropped, in kept time", () => {
    // 2.5 s after the clip starts: 1 s before the cut, 1.5 s after it.
    const trimmed = trimmedClip(clip, video, "end", 6_500_000);
    expect(trimmed).toEqual({ startUs: 1_000_000, endUs: 4_500_000, durationUs: 2_500_000 });
  });

  it("starts later and keeps its place", () => {
    const trimmed = trimmedClip(clip, video, "start", 5_500_000);
    expect(trimmed).toEqual({ startUs: 3_500_000, endUs: 6_000_000, durationUs: 2_500_000 });
  });

  it("never goes past the video nor gets shorter than the least", () => {
    expect(trimmedClip(clip, video, "end", 99_000_000)).toEqual({
      startUs: 1_000_000,
      endUs: 10_000_000,
      durationUs: 8_000_000,
    });
    expect(trimmedClip(clip, video, "start", -99_000_000).startUs).toBe(0);
    expect(trimmedClip(clip, video, "end", 0).durationUs).toBe(MIN_CLIP_US);
    expect(trimmedClip(clip, video, "start", 99_000_000).durationUs).toBe(MIN_CLIP_US);
  });

  it("control: a drag of 1 ms gives a clip 1 ms longer", () => {
    const a = trimmedClip(clip, video, "end", 6_500_000);
    const b = trimmedClip(clip, video, "end", 6_501_000);
    expect(b.endUs - a.endUs).toBe(1000);
    expect(b.durationUs - a.durationUs).toBe(1000);
  });
});

describe("the magnet", () => {
  const points = [0, 1000, 5000];

  it("pulls to the nearest point in reach and leaves the rest", () => {
    expect(snapped(points, 1200, 300)).toBe(1000);
    expect(snapped(points, 4800, 300)).toBe(5000);
    expect(snapped(points, 3000, 300)).toBe(3000);
    expect(snapped([], 3000, 300)).toBe(3000);
  });
});

describe("the ripple of a trim", () => {
  it("moves every clip after the one trimmed", () => {
    expect(rippled(clips([10, 20, 30]), 1, 5)).toEqual([
      { atUs: 0, durationUs: 10 },
      { atUs: 10, durationUs: 5 },
      { atUs: 15, durationUs: 30 },
    ]);
  });
});
