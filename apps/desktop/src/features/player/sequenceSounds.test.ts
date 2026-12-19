import { describe, expect, it } from "vitest";

import type { PreviewEffect } from "@/features/effects/preview";

import type { SequencePreviewView_Serialize } from "@/bindings";

import { clipMusicOf, SequenceSounds, type EffectsOut, type MusicOut } from "./sequenceSounds";
import type { PlayClip } from "./sequencePlayback";

const clip = (index: number): PlayClip => ({
  index,
  clipId: index + 1,
  assetId: index + 1,
  url: "x",
  fps: 30,
  startUs: 0,
  endUs: 3_000_000,
  skips: [],
  firstFrame: 0,
  lastFrame: 89,
  atUs: 0,
  entry: null,
});

const effect = (id: number, start: number): PreviewEffect => ({
  id,
  start,
  url: `x://${id}`,
  offset: 0,
  length: 0.5,
  gain: 1,
});

function fakes() {
  const calls: string[] = [];
  const effects: EffectsOut = {
    setEffects: (list) => calls.push(`effects ${list.map((one) => one.id).join(",")}`),
    setPlaying: (playing) => calls.push(`effects ${playing ? "play" : "stop"}`),
    frame: (mediaTime) => calls.push(`effects at ${mediaTime}`),
    dispose: () => calls.push("effects gone"),
  };
  const music: MusicOut = {
    setMusic: (clips) => calls.push(`music ${clips.length}`),
    setPlaying: (playing) => calls.push(`music ${playing ? "play" : "stop"}`),
    frame: (seconds) => calls.push(`music at ${seconds}`),
    dispose: () => calls.push("music gone"),
  };
  return { calls, effects, music };
}

describe("SequenceSounds", () => {
  it("gives the effects of the clip on screen and stops those of the clip before at the seam", () => {
    const { calls, effects, music } = fakes();
    const sounds = new SequenceSounds(effects, music);
    sounds.setEffects((shown) => [effect(10 + shown.index, 1)]);
    sounds.setPlaying(true);
    calls.length = 0;

    sounds.frame(clip(0), 1, 1_000_000);
    sounds.frame(clip(0), 1.04, 1_033_333);
    expect(calls).toEqual([
      "effects stop",
      "effects 10",
      "effects play",
      "effects at 1",
      "music at 1",
      "effects at 1.04",
      "music at 1.033333",
    ]);

    calls.length = 0;
    // The seam: the second clip plays its own video from its entry.
    sounds.frame(clip(1), 0, 3_000_000);
    expect(calls).toEqual([
      "effects stop",
      "effects 11",
      "effects play",
      "effects at 0",
      "music at 3",
    ]);
  });

  it("gives the effects again when they are read anew, and none to a clip without", () => {
    const { calls, effects, music } = fakes();
    const sounds = new SequenceSounds(effects, music);
    sounds.setEffects(() => [effect(1, 0)]);
    sounds.frame(clip(0), 0, 0);
    calls.length = 0;
    sounds.setEffects(() => null);
    sounds.frame(clip(0), 0.5, 500_000);
    // Paused: nothing is started again.
    expect(calls).toEqual(["effects stop", "effects ", "effects at 0.5", "music at 0.5"]);
  });

  it("plays the music at the export time of the frame on screen", () => {
    const { calls, effects, music } = fakes();
    const sounds = new SequenceSounds(effects, music);
    // The export starts the second clip 40 ms before the timeline does.
    sounds.setShift((shown) => (shown.index === 1 ? -40_000 : 0));
    sounds.frame(clip(0), 1, 2_960_000);
    sounds.frame(clip(1), 0, 3_000_000);
    sounds.frame(clip(1), 0.5, 3_500_000);
    expect(calls.filter((call) => call.startsWith("music at"))).toEqual([
      "music at 2.96",
      "music at 2.96",
      "music at 3.46",
    ]);
  });

  it("follows the music in sequence time, between the clips too", () => {
    const { calls, effects, music } = fakes();
    const sounds = new SequenceSounds(effects, music);
    sounds.frame(null, 0, 2_500_000);
    expect(calls).toEqual(["music at 2.5"]);
  });

  it("plays the music of each clip on the same clock as the music of the sequence", () => {
    const { calls, effects, music } = fakes();
    const own: string[] = [];
    const clipMusic: MusicOut = {
      setMusic: (clips, regions) => own.push(`clip music ${clips.length} ${regions.length}`),
      setPlaying: (playing) => own.push(`clip music ${playing ? "play" : "stop"}`),
      frame: (seconds) => own.push(`clip music at ${seconds}`),
      dispose: () => own.push("clip music gone"),
    };
    const sounds = new SequenceSounds(effects, music, clipMusic);
    sounds.setShift(() => -40_000);
    sounds.setClipMusic([], []);
    sounds.setPlaying(true);
    sounds.frame(clip(1), 0.5, 3_500_000);
    sounds.dispose();
    expect(own).toEqual([
      "clip music 0 0",
      "clip music play",
      "clip music at 3.46",
      "clip music gone",
    ]);
    expect(calls).toContain("music at 3.46");
  });
});

describe("clipMusicOf", () => {
  it("moves the music of each clip and its regions to the time of the export", () => {
    const piece = {
      id: 9,
      startMs: 500,
      endMs: 1500,
      trimMs: 0,
      fileMs: 60_000,
      volumeDb: 0,
      fadeInMs: 0,
      fadeOutMs: 0,
      ducked: true,
      name: "trilha.wav",
      path: "C:/trilha.wav",
      missing: false,
      url: "x://9",
      beatsMs: [600],
      bpm: null,
    };
    const region = {
      sourceAtUs: 2_000_000,
      attackStartMs: 700,
      speechStartMs: 950,
      speechEndMs: 1200,
      releaseEndMs: 1700,
      depthDb: 15,
      adjusted: false,
    };
    const clipOf = (exportAtUs: number) => ({ exportAtUs, music: [piece], regions: [region] });
    const preview = {
      clips: [clipOf(0), clipOf(3_000_000)],
    } as unknown as SequencePreviewView_Serialize;
    const { music, regions } = clipMusicOf(preview);
    expect(music.map((clip) => [clip.startMs, clip.endMs, clip.beatsMs[0]])).toEqual([
      [500, 1500, 600],
      [3500, 4500, 3600],
    ]);
    expect(regions.map((found) => [found.attackStartMs, found.releaseEndMs])).toEqual([
      [700, 1700],
      [3700, 4700],
    ]);
    expect(clipMusicOf(null)).toEqual({ music: [], regions: [] });
  });
});
