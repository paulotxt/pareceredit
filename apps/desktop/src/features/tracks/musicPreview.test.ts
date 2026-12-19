import { describe, expect, it, vi } from "vitest";

import {
  filePosition,
  MusicPreview,
  followRate,
  musicRate,
  PLAYER_MUSIC,
  SEQUENCE_MUSIC,
  type MusicOut,
} from "./musicPreview";
import type { MusicClip } from "./types";

vi.mock("@/lib/backend", () => ({ reportFailure: vi.fn() }));

function clip(overrides: Partial<MusicClip> = {}): MusicClip {
  return {
    id: 1,
    startMs: 1000,
    endMs: 5000,
    trimMs: 2000,
    fileMs: 60_000,
    volumeDb: 0,
    fadeInMs: 0,
    fadeOutMs: 0,
    ducked: false,
    name: "trilha ação.mp3",
    path: "C:\\músicas\\trilha ação.mp3",
    missing: false,
    url: "http://music/1",
    beatsMs: [],
    bpm: null,
    ...overrides,
  };
}

class FakeElement extends EventTarget {
  paused = true;
  currentTime = 0;
  playbackRate = 1;
  volume = 1;
  src = "";
  crossOrigin: string | null = null;
  preload = "";
  preservesPitch = true;
  error: { message: string } | null = null;
  play = vi.fn(() => {
    this.paused = false;
    return Promise.resolve();
  });
  pause = vi.fn(() => {
    this.paused = true;
  });
  removeAttribute(): void {
    this.src = "";
  }
}

function fakeOut(): { out: MusicOut; values: number[] } {
  const values: number[] = [];
  const param = {
    value: 1,
    cancelScheduledValues: vi.fn(),
    setValueAtTime: vi.fn(),
    linearRampToValueAtTime: vi.fn((value: number) => values.push(value)),
  };
  const node = { connect: vi.fn() };
  const out = {
    currentTime: 0,
    destination: {} as AudioNode,
    createMediaElementSource: () => node as unknown as AudioNode,
    createGain: () => ({ gain: param, connect: vi.fn() }) as unknown as GainNode,
    resume: () => Promise.resolve(),
    close: () => Promise.resolve(),
  };
  return { out, values };
}

describe("music preview", () => {
  it("finds the place in the file and catches up a drift by speed", () => {
    expect(filePosition(clip(), 500)).toBeNull();
    expect(filePosition(clip(), 1500)).toBe(2.5);
    expect(filePosition(clip(), 5000)).toBeNull();
    expect(musicRate(0.01)).toBe(1);
    expect(musicRate(0.1)).toBeCloseTo(0.95);
    expect(musicRate(-0.02 - 0.05)).toBeCloseTo(1.05);
    expect(musicRate(1)).toBeNull();
    // The player of the sequence leaves alone only 15 ms.
    expect(musicRate(0.02, SEQUENCE_MUSIC.driftSeconds)).toBeCloseTo(0.96);
    expect(musicRate(0.01, SEQUENCE_MUSIC.driftSeconds)).toBe(1);
  });

  it("follows frame by frame in the player, as before", () => {
    const state = { drifts: [], correcting: false };
    for (const drift of [0.01, 0.1, -0.07, 0.03, 0.039, 1, 0.02]) {
      expect(followRate(state, drift, PLAYER_MUSIC)).toBe(musicRate(drift));
    }
  });

  it("brings the piece of the sequence back to 3 ms, judging the average of 6 frames", () => {
    const state = { drifts: [], correcting: false };
    // One frame 25 ms off, among frames on time: the average stays quiet.
    for (const drift of [0, 0, 0, 0, 0]) expect(followRate(state, drift, SEQUENCE_MUSIC)).toBe(1);
    expect(followRate(state, 0.025, SEQUENCE_MUSIC)).toBe(1);
    // Ahead by 20 ms for good (a seam): it slows down once the average passes 15 ms...
    let rate: number | null = 1;
    for (let frame = 0; frame < 6; frame += 1) rate = followRate(state, 0.02, SEQUENCE_MUSIC);
    expect(rate).toBeCloseTo(0.96);
    // ...and keeps slowing down under 15 ms, where it stopped before, down to 3 ms.
    for (let frame = 0; frame < 6; frame += 1) rate = followRate(state, 0.008, SEQUENCE_MUSIC);
    expect(rate).toBeCloseTo(1 - 0.016);
    for (let frame = 0; frame < 6; frame += 1) rate = followRate(state, 0.002, SEQUENCE_MUSIC);
    expect(rate).toBe(1);
    expect(state.correcting).toBe(false);
    // A jump far off is put back by a seek, and the readings start again.
    expect(followRate(state, 0.5, SEQUENCE_MUSIC)).toBeNull();
    expect(state.drifts).toEqual([]);
  });

  it("plays a piece on the output clock, through the cuts, with the export's gain", () => {
    const elements: FakeElement[] = [];
    const { out, values } = fakeOut();
    const preview = new MusicPreview(
      () => out,
      () => {
        const element = new FakeElement();
        elements.push(element);
        return element as unknown as HTMLAudioElement;
      },
      vi.fn(),
    );
    // A cut of 1 s at the source's 0.5 s: source 2.5 s is output 1.5 s.
    preview.setMusic([clip({ volumeDb: -6 })], [], [{ start: 500, end: 1500 }]);
    preview.setPlaying(true);
    preview.frame(1.0);
    expect(elements).toHaveLength(0);
    preview.frame(2.5);
    const element = elements[0];
    expect(element?.crossOrigin).toBe("anonymous");
    expect(element?.currentTime).toBe(2.5);
    expect(element?.play).toHaveBeenCalledTimes(1);
    expect(values[0]).toBeCloseTo(10 ** (-6 / 20));
    // Past its end the piece stops.
    preview.frame(6.5);
    expect(element?.paused).toBe(true);
    preview.setPlaying(false);
  });

  it("starts a piece of the sequence ahead, resampled: the values of its player", () => {
    const elements: FakeElement[] = [];
    const make = (follow?: typeof SEQUENCE_MUSIC) =>
      new MusicPreview(
        () => fakeOut().out,
        () => {
          const element = new FakeElement();
          elements.push(element);
          return element as unknown as HTMLAudioElement;
        },
        vi.fn(),
        follow,
      );
    const sequence = make(SEQUENCE_MUSIC);
    sequence.setMusic([clip()], [], []);
    sequence.setPlaying(true);
    sequence.frame(2.5);
    // Output 2.5 s is 1.5 s into the piece, which starts 2 s into its file.
    expect(elements[0]?.currentTime).toBeCloseTo(3.5 + SEQUENCE_MUSIC.leadSeconds, 9);
    expect(elements[0]?.preservesPitch).toBe(false);
    // The player of one video keeps its values: no lead, the pitch kept.
    const single = make();
    single.setMusic([clip()], [], []);
    single.setPlaying(true);
    single.frame(2.5);
    expect(elements[1]?.currentTime).toBe(3.5);
    expect(elements[1]?.preservesPitch).toBe(true);
  });

  it("names a file that cannot be played once", () => {
    const report = vi.fn();
    const elements: FakeElement[] = [];
    const preview = new MusicPreview(
      () => fakeOut().out,
      () => {
        const element = new FakeElement();
        elements.push(element);
        return element as unknown as HTMLAudioElement;
      },
      report,
    );
    preview.setMusic([clip()], [], []);
    preview.setPlaying(true);
    preview.frame(2);
    elements[0]?.dispatchEvent(new Event("error"));
    elements[0]?.dispatchEvent(new Event("error"));
    expect(report).toHaveBeenCalledTimes(1);
    expect(report.mock.calls[0]?.[0]).toContain("trilha ação.mp3");
  });
});
