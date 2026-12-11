import { describe, expect, it } from "vitest";

import { duckGain, ease, fades, musicGain } from "./gain";
import type { DuckRegion, MusicClip } from "./types";

function clip(overrides: Partial<MusicClip> = {}): MusicClip {
  return {
    id: 1,
    startMs: 1000,
    endMs: 11_000,
    trimMs: 0,
    fileMs: 60_000,
    volumeDb: 0,
    fadeInMs: 0,
    fadeOutMs: 0,
    ducked: true,
    name: "trilha",
    path: "C:\\músicas\\trilha.mp3",
    missing: false,
    url: "http://music/1",
    beatsMs: [],
    bpm: null,
    ...overrides,
  };
}

const REGION: DuckRegion = {
  sourceAtUs: 3_000_000,
  attackStartMs: 2750,
  speechStartMs: 3000,
  speechEndMs: 5000,
  releaseEndMs: 5500,
  depthDb: 20,
  adjusted: false,
};

describe("music gain", () => {
  it("eases with a raised cosine", () => {
    expect(ease(0)).toBe(0);
    expect(ease(1)).toBe(1);
    expect(ease(0.5)).toBeCloseTo(0.5);
    expect(ease(-3)).toBe(0);
  });

  it("gives every edge at least 10 ms of fade, shared when the piece is short", () => {
    expect(fades(clip())).toEqual([10, 10]);
    expect(fades(clip({ fadeInMs: 2000, fadeOutMs: 500 }))).toEqual([2000, 500]);
    expect(fades(clip({ startMs: 0, endMs: 1000, fadeInMs: 1500, fadeOutMs: 500 }))).toEqual([
      750, 250,
    ]);
  });

  it("goes down before the speech, stays down through it and comes back after", () => {
    const low = 10 ** (-20 / 20);
    expect(duckGain([REGION], 2000)).toBe(1);
    expect(duckGain([REGION], 2750)).toBe(1);
    expect(duckGain([REGION], 2875)).toBeCloseTo((1 + low) / 2);
    expect(duckGain([REGION], 3000)).toBeCloseTo(low);
    expect(duckGain([REGION], 4000)).toBeCloseTo(low);
    expect(duckGain([REGION], 5250)).toBeCloseTo((1 + low) / 2);
    expect(duckGain([REGION], 5500)).toBe(1);
    expect(duckGain([{ ...REGION, depthDb: 0 }], 4000)).toBe(1);
  });

  it("multiplies volume, fades and ducking, and is silent outside the piece", () => {
    const quiet = clip({ volumeDb: -6, fadeInMs: 1000 });
    expect(musicGain(quiet, [REGION], 500)).toBe(0);
    expect(musicGain(quiet, [REGION], 11_000)).toBe(0);
    expect(musicGain(quiet, [REGION], 1500)).toBeCloseTo(10 ** (-6 / 20) * 0.5);
    expect(musicGain(quiet, [REGION], 4000)).toBeCloseTo(10 ** (-26 / 20));
    expect(musicGain(clip({ ducked: false }), [REGION], 4000)).toBe(1);
  });
});
