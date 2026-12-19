import { describe, expect, it } from "vitest";

import { videoCuts, type Sequence, type SequenceClip } from "@/features/timeline/sequence";

import {
  entrySeconds,
  frameStartSeconds,
  handoverDue,
  isLastFrame,
  keptFrom,
  playlist,
  seekSeconds,
} from "./sequencePlayback";

/** Video 1, 10 s at 30 fps, with a cut at 2–3 s; video 2, 10 s at 25 fps. */
function sample(
  clips: Omit<SequenceClip, "atUs" | "durationUs" | "outputStartUs" | "entry" | "window">[],
): Sequence {
  const videos = new Map([
    [1, videoCuts(1, 10_000_000, [{ startUs: 2_000_000, endUs: 3_000_000 }])],
    [2, videoCuts(2, 10_000_000, [])],
  ]);
  return {
    clips: clips.map((clip) => ({
      ...clip,
      atUs: 0,
      durationUs: 0,
      outputStartUs: 0,
      entry: null,
      window: null,
    })),
    durationUs: 0,
    videos,
  };
}

const proxies = (assetId: number) =>
  assetId === 1 ? { url: "stream://1", fps: 30 } : { url: null, fps: 25 };

describe("the clips as the player plays them", () => {
  it("counts the first and last frames at the rate of each proxy", () => {
    const [a, b] = playlist(
      sample([
        { id: 1, assetId: 1, startUs: 1_000_000, endUs: 1_500_000 },
        { id: 2, assetId: 2, startUs: 400_000, endUs: 1_000_000 },
      ]),
      proxies,
    );
    expect(a).toMatchObject({
      firstFrame: 30,
      lastFrame: 44,
      fps: 30,
      url: "stream://1",
      skips: [],
    });
    // 0.4 s at 25 fps is frame 10; the exit at 1 s leaves frame 24 last.
    expect(b).toMatchObject({ firstFrame: 10, lastFrame: 24, fps: 25, url: null });
  });

  it("takes the cuts of the video that reach into the clip, and leaves out their frames", () => {
    // From 1 s to 3 s: the cut 2–3 s takes the end, so the last frame is 59.
    const [ending] = playlist(
      sample([{ id: 1, assetId: 1, startUs: 1_000_000, endUs: 3_000_000 }]),
      proxies,
    );
    expect(ending?.skips).toEqual([{ start: 2, end: 3 }]);
    expect(ending?.lastFrame).toBe(59);
    // From 2.5 s: inside the cut, so the first frame is 90.
    const [starting] = playlist(
      sample([{ id: 1, assetId: 1, startUs: 2_500_000, endUs: 5_000_000 }]),
      proxies,
    );
    expect(starting?.firstFrame).toBe(90);
    // Control: a clip after the cut has none of it.
    const [after] = playlist(
      sample([{ id: 1, assetId: 1, startUs: 3_000_000, endUs: 5_000_000 }]),
      proxies,
    );
    expect(after?.skips).toEqual([]);
    expect(after?.firstFrame).toBe(90);
  });

  it("waits at the middle of the first frame and seeks inside the clip", () => {
    const [clip] = playlist(
      sample([{ id: 1, assetId: 1, startUs: 1_000_000, endUs: 4_000_000 }]),
      proxies,
    );
    if (clip === undefined) throw new Error("no clip");
    expect(entrySeconds(clip)).toBeCloseTo(30.5 / 30, 9);
    expect(seekSeconds(clip, 1_500_000)).toBeCloseTo(45.5 / 30, 9);
    // In the cut: the first frame after it.
    expect(seekSeconds(clip, 2_400_000)).toBeCloseTo(90.5 / 30, 9);
    // Outside the clip: its edges.
    expect(seekSeconds(clip, 0)).toBeCloseTo(30.5 / 30, 9);
    expect(seekSeconds(clip, 9_000_000)).toBeCloseTo(119.5 / 30, 9);
    expect(keptFrom(clip.skips, 30, 60)).toBe(90);
  });

  it("draws the layers for the frame on screen, after a seek as while playing", () => {
    // A seek lands in the middle of frame 45: the frame on screen is 45.
    expect(frameStartSeconds(45.5 / 30, 30)).toBeCloseTo(45 / 30, 9);
    // A presented frame, at its start or a hair under it.
    expect(frameStartSeconds(45 / 30, 30)).toBeCloseTo(45 / 30, 9);
    expect(frameStartSeconds(1.4999999, 30)).toBeCloseTo(45 / 30, 9);
    // At 25 fps, the frame of the middle of frame 50 is 50.
    expect(frameStartSeconds(50.5 / 25, 25)).toBeCloseTo(2, 9);
  });

  it("knows its last frame, and hands over one frame after it was displayed", () => {
    const [clip] = playlist(
      sample([{ id: 1, assetId: 1, startUs: 1_000_000, endUs: 1_500_000 }]),
      proxies,
    );
    if (clip === undefined) throw new Error("no clip");
    expect(isLastFrame(clip, 43 / 30)).toBe(false);
    expect(isLastFrame(clip, 44 / 30)).toBe(true);
    expect(isLastFrame(clip, 46 / 30)).toBe(true);
    expect(handoverDue(1000, 25)).toBe(1032);
  });
});
