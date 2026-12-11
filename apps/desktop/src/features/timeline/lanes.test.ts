import { describe, expect, it } from "vitest";

import {
  CAPTIONS_HEIGHT,
  dragSpan,
  laneAt,
  layoutLanes,
  moveBorder,
  pieceAt,
  reachIndex,
  RULER_HEIGHT,
  snapPointer,
  visibleSpan,
  type Placed,
} from "./lanes";

describe("lanes", () => {
  it("stacks the six tracks and gives the video what is left", () => {
    const lanes = layoutLanes(208, 0);
    expect(lanes.map((lane) => `${lane.kind}${lane.kind === "overlay" ? lane.layer : ""}`)).toEqual(
      ["video", "overlay1", "overlay0", "music", "effects", "captions"],
    );
    const last = lanes[lanes.length - 1];
    expect((last?.top ?? 0) + CAPTIONS_HEIGHT).toBe(208);
    expect(lanes[0]?.top).toBe(RULER_HEIGHT);
    expect(laneAt(lanes, RULER_HEIGHT + 1)?.kind).toBe("video");
    expect(laneAt(lanes, 207)?.kind).toBe("captions");
    // A third layer adds a lane.
    expect(layoutLanes(208, 3).filter((lane) => lane.kind === "overlay")).toHaveLength(3);
  });

  it("finds only the pieces that reach into the view, even overlapping ones", () => {
    const items: Placed[] = [
      { id: 1, startMs: 0, endMs: 50_000 },
      { id: 2, startMs: 1000, endMs: 2000 },
      { id: 3, startMs: 30_000, endMs: 31_000 },
      { id: 4, startMs: 90_000, endMs: 91_000 },
    ];
    const reach = reachIndex(items);
    const [first, last] = visibleSpan(items, reach, 40_000, 60_000);
    expect(items.slice(first, last).map((item) => item.id)).toEqual([1, 2, 3]);
    expect(visibleSpan(items, reach, 92_000, 95_000)).toEqual([4, 4]);
    expect(pieceAt(items, reach, 30_500, 100)).toEqual({ index: 2, grip: "move" });
    expect(pieceAt(items, reach, 31_050, 100)).toEqual({ index: 2, grip: "end" });
    expect(pieceAt(items, reach, 45_000, 100)).toEqual({ index: 0, grip: "move" });
    expect(pieceAt(items, reach, 70_000, 100)).toBeNull();
  });

  it("moves and trims a piece inside its file and its neighbours", () => {
    const original = { startMs: 10_000, endMs: 14_000, trimMs: 1000 };
    const video = { fileMs: 6000, minStartMs: 0, maxEndMs: Number.POSITIVE_INFINITY };
    expect(dragSpan(original, "move", 20_500, 500, video)).toEqual({
      startMs: 20_000,
      endMs: 24_000,
      trimMs: 1000,
    });
    // The music before ends at 8 s and the next starts at 16 s.
    const music = { fileMs: 60_000, minStartMs: 8000, maxEndMs: 16_000 };
    expect(dragSpan(original, "move", 1000, 0, music).startMs).toBe(8000);
    expect(dragSpan(original, "move", 15_000, 0, music).endMs).toBe(16_000);
    // The start never goes before the file's beginning.
    expect(dragSpan(original, "start", 5000, 0, video)).toEqual({
      startMs: 9000,
      endMs: 14_000,
      trimMs: 0,
    });
    expect(dragSpan(original, "start", 11_000, 0, video).trimMs).toBe(2000);
    // The end never runs past the file; a picture lasts as long as wanted.
    expect(dragSpan(original, "end", 30_000, 0, video).endMs).toBe(15_000);
    const picture = { ...video, fileMs: null };
    expect(dragSpan(original, "end", 30_000, 0, picture).endMs).toBe(30_000);
    expect(dragSpan(original, "end", 0, 0, picture).endMs).toBe(10_100);
  });

  it("moves the border of two subtitle blocks to a word boundary", () => {
    const starts = new Map([
      [1, 0],
      [2, 400],
      [3, 800],
      [4, 1200],
      [5, 1600],
    ]);
    const startOf = (id: number) => starts.get(id);
    // "1 2 3 | 4 5": the border dragged before word 3.
    expect(moveBorder([[1, 2], [3]], [[4, 5]], startOf, 700)).toEqual({
      left: [[1, 2]],
      right: [[3, 4, 5]],
    });
    // Dragged after word 4.
    expect(moveBorder([[1, 2], [3]], [[4, 5]], startOf, 1300)).toEqual({
      left: [
        [1, 2],
        [3, 4],
      ],
      right: [[5]],
    });
    // Each block keeps a word; nothing moved is null.
    expect(moveBorder([[1, 2, 3]], [[4, 5]], startOf, 5000)).toEqual({
      left: [[1, 2, 3, 4]],
      right: [[5]],
    });
    expect(moveBorder([[1, 2, 3]], [[4, 5]], startOf, 1000)).toBeNull();
  });
});

describe("snapPointer", () => {
  const beats = [1000, 1500, 2000, 2500];

  it("pulls the start of a moved piece onto a beat, else its end", () => {
    // Grabbed 300 ms in: the start would be at 1460, 40 ms from a beat.
    expect(snapPointer(1760, "move", 300, 800, beats, 50)).toBe(1800);
    // The start is 230 ms off; the end (1230 + 800 = 2030) is 30 ms off.
    expect(snapPointer(1530, "move", 300, 800, beats, 50)).toBe(1500);
    // Nothing near: the pointer stays.
    expect(snapPointer(1550, "move", 300, 1000, beats, 50)).toBe(1550);
  });

  it("pulls a trimmed edge onto the nearest beat", () => {
    expect(snapPointer(1980, "end", 0, 0, beats, 50)).toBe(2000);
    expect(snapPointer(1240, "start", 0, 0, beats, 50)).toBe(1240);
    expect(snapPointer(1240, "start", 0, 0, [], 50)).toBe(1240);
  });
});
