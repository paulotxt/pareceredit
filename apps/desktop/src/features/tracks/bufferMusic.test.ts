import { describe, expect, it } from "vitest";

import { BufferMusic, contextAt, heardAt, sharedOutput, type BufferOut } from "./bufferMusic";
import type { MusicClip } from "./types";

/** A source of the fake context: what it was told to do. */
interface FakeSource {
  buffer: AudioBuffer | null;
  playbackRate: { value: number };
  started: [number, number] | null;
  stops: number[];
  connect: (node: unknown) => void;
  start: (when: number, offset: number) => void;
  stop: (when?: number) => void;
}

function param() {
  return {
    value: 1,
    setValueAtTime(value: number) {
      this.value = value;
    },
    linearRampToValueAtTime(value: number) {
      this.value = value;
    },
    cancelScheduledValues() {},
  };
}

/** A context whose clock and output the test moves; the output lags 20 ms. */
function fakeOut() {
  const sources: FakeSource[] = [];
  const clock = { now: 10, performance: 5000 };
  const out = {
    get currentTime() {
      return clock.now;
    },
    state: "running",
    destination: {} as AudioNode,
    getOutputTimestamp: () => ({
      contextTime: clock.now - 0.02,
      performanceTime: clock.performance,
    }),
    createBufferSource: () => {
      const source: FakeSource = {
        buffer: null,
        playbackRate: { value: 1 },
        started: null,
        stops: [],
        connect: () => undefined,
        start(when, offset) {
          this.started = [when, offset];
        },
        stop(when) {
          this.stops.push(when ?? clock.now);
        },
      };
      sources.push(source);
      return source as unknown as AudioBufferSourceNode;
    },
    createGain: () =>
      ({
        gain: param(),
        connect: () => undefined,
        disconnect: () => undefined,
      }) as unknown as GainNode,
    decodeAudioData: () => Promise.resolve({ duration: 120 } as AudioBuffer),
    resume: () => Promise.resolve(),
    close: () => Promise.resolve(),
  } satisfies BufferOut;
  return { out, sources, clock };
}

function piece(overrides: Partial<MusicClip> = {}): MusicClip {
  return {
    id: 5,
    startMs: 2000,
    endMs: 8000,
    trimMs: 1000,
    fileMs: 120_000,
    volumeDb: 0,
    fadeInMs: 0,
    fadeOutMs: 0,
    ducked: false,
    name: "trilha ação.mp3",
    path: "C:\\músicas\\trilha ação.mp3",
    missing: false,
    url: "http://stream.localhost/musica",
    beatsMs: [],
    bpm: null,
    ...overrides,
  };
}

async function ready(clip: MusicClip, fake = fakeOut(), report: string[] = []) {
  const music = new BufferMusic(
    () => fake.out,
    () => Promise.resolve(new ArrayBuffer(8)),
    (detail) => report.push(detail),
  );
  music.setMusic([clip], []);
  music.setPlaying(true);
  // The decoding resolves.
  await new Promise((resolve) => setTimeout(resolve, 0));
  return { music, ...fake, report };
}

describe("contextAt and heardAt", () => {
  it("map a moment on screen to the clock of the context through its output", () => {
    const { out, clock } = fakeOut();
    // On screen 30 ms after the output stamp: the sample leaving then.
    expect(contextAt(out, clock.performance + 30)).toBeCloseTo(10 - 0.02 + 0.03, 9);
    expect(heardAt({ id: 1, url: "", when: 4, offset: 1, rate: 1 }, 4.5)).toBeCloseTo(1.5, 9);
    expect(heardAt({ id: 1, url: "", when: 4, offset: 1, rate: 1 }, 3.9)).toBeNull();
  });
});

describe("BufferMusic", () => {
  it("schedules a piece on the moment its first frame is on screen", async () => {
    const { music, sources, clock } = await ready(piece());
    // The frame 100 ms before the piece, on screen 50 ms from the stamp.
    music.frame(1.9, 1, clock.performance + 50);
    expect(sources).toHaveLength(1);
    const [when, offset] = sources[0]?.started ?? [0, 0];
    // 8 ms before it, so that a frame a little early is not before the music.
    expect(when).toBeCloseTo(10 - 0.02 + 0.05 + 0.1 - 0.008, 9);
    expect(offset).toBeCloseTo(1, 9);
    // It stops where the piece ends in the export: 6 s later.
    expect(sources[0]?.stops[0]).toBeCloseTo(when + 6, 9);
  });

  it("leaves a piece on time alone, and puts back one the picture left behind", async () => {
    const { music, sources, clock } = await ready(piece());
    music.frame(3, 1, clock.performance);
    expect(sources).toHaveLength(1);
    const [when, offset] = sources[0]?.started ?? [0, 0];
    // 40 ms later on the clock, 40 ms later in the picture: on time.
    clock.now += 0.04;
    clock.performance += 40;
    music.frame(3.04, 1, clock.performance);
    expect(sources).toHaveLength(1);
    // The picture held a frame: 20 ms behind the piece on two frames.
    clock.now += 0.04;
    clock.performance += 40;
    music.frame(3.06, 1, clock.performance);
    expect(sources).toHaveLength(1);
    clock.now += 0.04;
    clock.performance += 40;
    music.frame(3.1, 1, clock.performance);
    expect(sources).toHaveLength(2);
    // Started again where the picture is; the first fades out.
    const at = clock.now - 0.02;
    const [again, from] = sources[1]?.started ?? [0, 0];
    expect(from + (at - again)).toBeCloseTo(1 + 1.1, 6);
    expect(sources[0]?.stops.at(-1)).toBeGreaterThan(again);
    expect(when).toBeLessThan(again);
    expect(offset).toBeGreaterThan(1);
  });

  it("stops the pieces when the picture stops, and says when a file cannot be read", async () => {
    const { music, sources, clock } = await ready(piece());
    music.frame(3, 1, clock.performance);
    music.setPlaying(false);
    expect(sources[0]?.stops.length).toBeGreaterThan(1);
    const failing = fakeOut();
    failing.out.decodeAudioData = () => Promise.reject(new Error("não é áudio"));
    const report: string[] = [];
    const broken = await ready(piece(), failing, report);
    broken.music.frame(3, 1, failing.clock.performance);
    expect(failing.sources).toHaveLength(0);
    expect(report[0]).toContain("trilha ação.mp3");
    expect(report[0]).toContain("não é áudio");
  });

  it("says once when there is no audio output, and does not try again on every frame", async () => {
    const report: string[] = [];
    let made = 0;
    const music = new BufferMusic(
      () => {
        made += 1;
        throw new Error("NotSupportedError");
      },
      () => Promise.resolve(new ArrayBuffer(8)),
      (detail) => report.push(detail),
    );
    music.setMusic([piece()], []);
    music.setPlaying(true);
    music.frame(3);
    music.frame(3.04);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(made).toBe(1);
    expect(report).toHaveLength(1);
    expect(report[0]).toContain("no audio output");
    expect(report[0]).toContain("NotSupportedError");
  });

  it("says when the output does not resume", async () => {
    const fake = fakeOut();
    fake.out.resume = () => Promise.reject(new Error("blocked"));
    const report: string[] = [];
    const music = new BufferMusic(
      () => fake.out,
      () => Promise.resolve(new ArrayBuffer(8)),
      (detail) => report.push(detail),
    );
    music.setPlaying(true);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(report[0]).toContain("blocked");
  });
});

describe("sharedOutput", () => {
  it("gives one context to every user and closes it after the last", async () => {
    let made = 0;
    let closed = 0;
    const output = sharedOutput(() => {
      made += 1;
      return { ...fakeOut().out, close: () => Promise.resolve(void (closed += 1)) };
    });
    const first = output();
    const second = output();
    expect(made).toBe(1);
    expect(first.currentTime).toBe(second.currentTime);
    await first.close();
    await first.close();
    expect(closed).toBe(0);
    await second.close();
    expect(closed).toBe(1);
    // After the last, a new user gets a new context.
    output();
    expect(made).toBe(2);
  });
});
