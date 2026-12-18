import { describe, expect, it } from "vitest";

import { measureSeams, type PresentedFrame } from "./seams";

// Clip 0: frames 30–39 at 30 fps on element 0; clip 1: frames 100–109 at 25 fps on element 1.
const clips = [
  { fps: 30, firstFrame: 30, lastFrame: 39 },
  { fps: 25, firstFrame: 100, lastFrame: 109 },
];

/** Frames of a passage: the last of clip 0 at 1000 ms, then clip 1 from `startMs`. */
function passage(startMs: number, firstOfClip1: number, extra: PresentedFrame[] = []) {
  const frames: PresentedFrame[] = [];
  for (let frame = 30; frame <= 39; frame += 1) {
    frames.push({
      element: 0,
      clip: 0,
      mediaTime: frame / 30,
      displayTime: 1000 - (39 - frame) * 33.3,
    });
  }
  frames.push(...extra);
  for (let frame = firstOfClip1; frame < 106; frame += 1) {
    frames.push({
      element: 1,
      clip: 1,
      mediaTime: frame / 25,
      displayTime: startMs + (frame - firstOfClip1) * 40,
    });
  }
  return frames;
}

describe("a passage from one video to the other", () => {
  it("is on time when the frame after comes one frame of each after the last", () => {
    // The entry (100) was shown at the seek and is not reported; 101 comes
    // 1/30 + 1/25 s after frame 39.
    const [seam] = measureSeams(clips, passage(1000 + 1000 / 30 + 40, 101), 30);
    expect(seam?.found).toBe(true);
    expect(seam?.rightFrame).toBe(true);
    expect(seam?.wrongFrames).toBe(0);
    expect(seam?.delayFrames).toBeCloseTo(0, 6);
  });

  it("skips the entry when it is reported, and counts the delay in frames of the sequence", () => {
    const [seam] = measureSeams(clips, passage(1000 + 1000 / 30 + 40 + 100 - 40, 100), 30);
    // Frame 101 comes at +100 ms from the on-time moment: 3 frames late.
    expect(seam?.rightFrame).toBe(true);
    expect(seam?.delayFrames).toBeCloseTo(3, 6);
  });

  it("leaves out the frames a hidden element presented", () => {
    // A new source on the hidden element shows its frame 0 before the seek
    // to the entry: no one sees it, and the passage is the same.
    const hidden = { element: 1, clip: 1, mediaTime: 0, displayTime: 900, shown: false };
    const onTime = 1000 + 1000 / 30 + 40;
    const [seam] = measureSeams(clips, passage(onTime, 101, [hidden]), 30);
    expect(seam?.rightFrame).toBe(true);
    expect(seam?.delayFrames).toBeCloseTo(0, 6);
    // Control: the same frame counted as shown makes the wrong frame after.
    const [counted] = measureSeams(clips, passage(onTime, 101, [{ ...hidden, shown: true }]), 30);
    expect(counted?.rightFrame).toBe(false);
  });

  it("finds a frame of the clip that ends past its last, and a frame after skipped", () => {
    const late = { element: 0, clip: 0, mediaTime: 40 / 30, displayTime: 1033 };
    const [shown] = measureSeams(clips, passage(1100, 101, [late]), 30);
    expect(shown?.wrongFrames).toBe(1);
    // Control: 102 first after the entry is the wrong frame.
    const [skipped] = measureSeams(clips, passage(1100, 102), 30);
    expect(skipped?.rightFrame).toBe(false);
  });

  it("is not found when the clip that starts never plays", () => {
    const [seam] = measureSeams(
      clips,
      passage(0, 200).filter((frame) => frame.clip === 0),
      30,
    );
    expect(seam?.found).toBe(false);
  });
});
