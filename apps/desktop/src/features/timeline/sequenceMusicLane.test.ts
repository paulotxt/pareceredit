import { describe, expect, it } from "vitest";

import type { MusicClip, SequenceRegion } from "@/features/tracks/types";

import { dragDepth, dragFades, musicHit, musicRowOf, sameRegion } from "./sequenceMusicLane";

const piece = (overrides: Partial<MusicClip> = {}): MusicClip => ({
  id: 1,
  startMs: 1000,
  endMs: 5000,
  trimMs: 0,
  fileMs: 60_000,
  volumeDb: 0,
  fadeInMs: 500,
  fadeOutMs: 1000,
  ducked: true,
  name: "trilha.wav",
  path: "C:/trilha.wav",
  missing: false,
  url: "x://1",
  beatsMs: [],
  bpm: null,
  ...overrides,
});

const region: SequenceRegion = {
  assetId: 2,
  sourceAtUs: 3_000_000,
  attackStartMs: 2000,
  speechStartMs: 2250,
  speechEndMs: 3000,
  releaseEndMs: 3500,
  depthDb: 15,
  adjusted: false,
};

// One pixel is 10 ms; the lane is 30 px tall from y = 100.
const view = { startMs: 0, msPerPixel: 10 };
const lane = { top: 100, height: 30 };

describe("the music lane of the sequence", () => {
  const row = musicRowOf([piece(), piece({ id: 2, startMs: 6000, endMs: 9000 })], [region]);

  it("finds the region at the top, the fade handles under it, the piece and its edges below", () => {
    expect(musicHit(row, view, lane, 250, 104, 5)).toEqual({ kind: "region", region });
    // Before the region, the envelope has nothing.
    expect(musicHit(row, view, lane, 150, 104, 5)).toBeNull();
    // The end of the fade in is at 1500 ms, x = 150; the start of the fade out at 4000 ms.
    expect(musicHit(row, view, lane, 152, 112, 5)).toEqual({ kind: "fade", index: 0, fade: "in" });
    expect(musicHit(row, view, lane, 398, 112, 5)).toEqual({ kind: "fade", index: 0, fade: "out" });
    expect(musicHit(row, view, lane, 300, 125, 5)).toEqual({
      kind: "piece",
      index: 0,
      grip: "move",
    });
    expect(musicHit(row, view, lane, 101, 125, 5)).toEqual({
      kind: "piece",
      index: 0,
      grip: "start",
    });
    expect(musicHit(row, view, lane, 899, 125, 5)).toEqual({
      kind: "piece",
      index: 1,
      grip: "end",
    });
    // Between the pieces, and off the lane, nothing.
    expect(musicHit(row, view, lane, 550, 125, 5)).toBeNull();
    expect(musicHit(row, view, lane, 300, 99, 5)).toBeNull();
    expect(musicHit(row, view, lane, 300, 130, 5)).toBeNull();
  });

  it("keeps each fade inside the piece, and the two together never past its length", () => {
    const clip = piece();
    expect(dragFades(clip, "in", 2200)).toEqual({ fadeInMs: 1200, fadeOutMs: 1000 });
    expect(dragFades(clip, "in", 500)).toEqual({ fadeInMs: 0, fadeOutMs: 1000 });
    // 4000 ms is the length; the fade out takes 1000 of it.
    expect(dragFades(clip, "in", 9000)).toEqual({ fadeInMs: 3000, fadeOutMs: 1000 });
    expect(dragFades(clip, "out", 3000)).toEqual({ fadeInMs: 500, fadeOutMs: 2000 });
    expect(dragFades(clip, "out", 0)).toEqual({ fadeInMs: 500, fadeOutMs: 3500 });
    expect(dragFades(clip, "out", 6000)).toEqual({ fadeInMs: 500, fadeOutMs: 0 });
  });

  it("keeps a depth between 6 and 30 dB, half a dB per pixel", () => {
    expect(dragDepth(15, 10)).toBe(20);
    expect(dragDepth(15, -100)).toBe(6);
    expect(dragDepth(15, 100)).toBe(30);
  });

  it("knows a region again by its video and the instant of its speech", () => {
    expect(sameRegion(region, { assetId: 2, sourceAtUs: 3_000_000 })).toBe(true);
    expect(sameRegion(region, { assetId: 3, sourceAtUs: 3_000_000 })).toBe(false);
  });
});
