import { describe, expect, it, vi } from "vitest";

import {
  filePosition,
  MusicPreview,
  musicRate,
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

  it("makes the pieces of the sequence beforehand and starts one ahead of its first frame", () => {
    vi.useFakeTimers();
    try {
      const elements: FakeElement[] = [];
      const preview = new MusicPreview(
        () => fakeOut().out,
        () => {
          const element = new FakeElement();
          elements.push(element);
          return element as unknown as HTMLAudioElement;
        },
        vi.fn(),
        SEQUENCE_MUSIC,
      );
      // The piece starts at 1 s of output, 2 s into its file.
      preview.setMusic([clip()], [], []);
      expect(elements).toHaveLength(1);
      preview.setPlaying(true);
      // 80 ms before it: parked on its first sample, not yet playing.
      preview.frame(0.92);
      const element = elements[0];
      expect(element?.currentTime).toBe(2);
      expect(element?.play).not.toHaveBeenCalled();
      // A start-up (33 ms) before it begins, it plays.
      vi.advanceTimersByTime(80 - 33 - 1);
      expect(element?.play).not.toHaveBeenCalled();
      vi.advanceTimersByTime(1);
      expect(element?.play).toHaveBeenCalledTimes(1);
      // Its first frame finds it playing: no second start, no seek.
      preview.frame(1.0);
      expect(element?.play).toHaveBeenCalledTimes(1);
      expect(element?.currentTime).toBe(2);
      // A pause before the timer cancels it.
      preview.setPlaying(false);
      element?.pause();
      preview.setPlaying(true);
      preview.frame(0.95);
      preview.setPlaying(false);
      vi.advanceTimersByTime(100);
      expect(element?.play).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("leaves the player of one video as it was: a piece is made and started on its first frame", () => {
    const elements: FakeElement[] = [];
    const preview = new MusicPreview(
      () => fakeOut().out,
      () => {
        const element = new FakeElement();
        elements.push(element);
        return element as unknown as HTMLAudioElement;
      },
      vi.fn(),
    );
    preview.setMusic([clip()], [], []);
    expect(elements).toHaveLength(0);
    preview.setPlaying(true);
    preview.frame(0.92);
    expect(elements).toHaveLength(0);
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
