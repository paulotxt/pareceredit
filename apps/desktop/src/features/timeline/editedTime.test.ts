import { describe, expect, it } from "vitest";

import { removedStretches, toOutput, toSource, type Removed } from "@/features/tracks/timemap";
import type { OperationView } from "@/lib/types";

import {
  MIN_CLIP_MS,
  clipEdgeAt,
  clipIndexAt,
  clipsOf,
  editedAt,
  editedMap,
  nearestPoint,
  sourceAt,
  sourceAtSteps,
  trimmedCut,
  trimmedMedia,
  removedWith,
  cutBeside,
  type EditedMap,
} from "./editedTime";

/** mulberry32: the same seed gives the same cases (ADR 0024, item 18). */
function generator(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let value = state;
    value = Math.imul(value ^ (value >>> 15), value | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
  };
}

function cutOp(startMs: number, endMs: number): OperationView {
  return {
    id: startMs,
    kind: "cut",
    startMs,
    endMs,
    state: "accepted",
    manual: false,
    confidence: null,
    gainCdb: null,
  } as OperationView;
}

/** A random project: its length and its merged stretches, cuts overlapping or not. */
function randomCase(random: () => number): { sourceMs: number; removed: Removed[] } {
  const sourceMs = Math.round(1000 + random() * (3 * 3600 * 1000 - 1000));
  const count = Math.floor(random() * 201);
  const cuts: OperationView[] = [];
  for (let index = 0; index < count; index += 1) {
    const start = Math.round(random() * sourceMs);
    const length = Math.round(1 + random() * Math.min(60_000, sourceMs / 4));
    cuts.push(cutOp(start, Math.min(sourceMs, start + length)));
  }
  return { sourceMs, removed: removedStretches(cuts) };
}

/**
 * Every disagreement between the fast map and the reference functions on
 * one case: random points, and every edge of every stretch.
 */
function disagreements(
  map: EditedMap,
  removed: Removed[],
  random: () => number,
  fastSource: (map: EditedMap, editedMs: number, end?: boolean) => number = sourceAt,
): string[] {
  const found: string[] = [];
  const sources: number[] = [];
  for (let index = 0; index < 200; index += 1) sources.push(Math.round(random() * map.sourceMs));
  for (const stretch of removed)
    sources.push(stretch.start, stretch.end, stretch.start - 1, stretch.end + 1);
  for (const source of sources) {
    const fast = editedAt(map, source);
    const reference = toOutput(removed, source);
    if (fast !== reference) found.push(`editedAt(${source}) = ${fast}, reference ${reference}`);
  }
  const editedPoints: number[] = [];
  for (let index = 0; index < 200; index += 1)
    editedPoints.push(Math.round(random() * map.editedMs));
  for (let index = 0; index < map.at.length; index += 1) editedPoints.push(map.at[index] ?? 0);
  for (const edited of editedPoints) {
    for (const end of [false, true]) {
      const fast = fastSource(map, edited, end);
      const reference = toSource(removed, edited, end);
      if (fast !== reference)
        found.push(`sourceAt(${edited}, ${end}) = ${fast}, reference ${reference}`);
    }
  }
  return found;
}

describe("edited time (S12-A1)", () => {
  it("matches the reference functions on 500 random projects", () => {
    const random = generator(0x5eed0012);
    let checked = 0;
    for (let round = 0; round < 500; round += 1) {
      const { sourceMs, removed } = randomCase(random);
      const map = editedMap(removed, sourceMs);
      expect(disagreements(map, removed, random)).toEqual([]);
      checked += 1;
    }
    expect(checked).toBe(500);
  });

  it("goes back to the first kept instant at the start of every clip", () => {
    const random = generator(0x5eed0013);
    for (let round = 0; round < 500; round += 1) {
      const { sourceMs, removed } = randomCase(random);
      const map = editedMap(removed, sourceMs);
      const clips = clipsOf(map, []);
      let editedEnd = 0;
      for (const clip of clips) {
        expect(sourceAt(map, clip.editedStart)).toBe(clip.sourceStart);
        expect(sourceAt(map, clip.editedEnd, true)).toBe(clip.sourceEnd);
        expect(editedAt(map, clip.sourceStart)).toBe(clip.editedStart);
        // The clips are laid end to end, with nothing between them.
        expect(clip.editedStart).toBe(editedEnd);
        editedEnd = clip.editedEnd;
      }
      expect(editedEnd).toBe(map.editedMs);
    }
  });

  it("walks a row of columns as the single conversions do", () => {
    const random = generator(0x5eed0014);
    for (let round = 0; round < 100; round += 1) {
      const { sourceMs, removed } = randomCase(random);
      const map = editedMap(removed, sourceMs);
      const step = Math.max(1, map.editedMs / 2880);
      const row = sourceAtSteps(map, 0, step, 2880);
      for (let index = 0; index < row.length; index += 37) {
        expect(row[index]).toBe(sourceAt(map, index * step));
      }
    }
  });

  it("control: an error of 1 ms in one kept stretch is caught every time", () => {
    const random = generator(0x5eed0015);
    let eligible = 0;
    let caught = 0;
    for (let round = 0; round < 50; round += 1) {
      const { sourceMs, removed } = randomCase(random);
      if (removed.length < 3) continue;
      eligible += 1;
      const map = editedMap(removed, sourceMs);
      const wrong = Math.floor(removed.length / 2);
      const from = removed[wrong]?.end ?? Infinity;
      const to = removed[wrong + 1]?.start ?? Infinity;
      // The same conversion, 1 ms off in the one kept stretch that follows
      // the cut `wrong`, and right everywhere else.
      const broken = (m: EditedMap, edited: number, end = false): number => {
        const right = sourceAt(m, edited, end);
        return right >= from && right < to ? right + 1 : right;
      };
      if (disagreements(map, removed, random, broken).length > 0) caught += 1;
    }
    expect(eligible).toBeGreaterThanOrEqual(25);
    expect(caught).toBe(eligible);
  });
});

describe("clips", () => {
  // 60 s with cuts at 10–12 s and 30–35 s.
  const map = editedMap(
    [
      { start: 10_000, end: 12_000 },
      { start: 30_000, end: 35_000 },
    ],
    60_000,
  );

  it("are the kept stretches laid end to end", () => {
    const clips = clipsOf(map, []);
    expect(clips.map((clip) => [clip.editedStart, clip.editedEnd])).toEqual([
      [0, 10_000],
      [10_000, 28_000],
      [28_000, 53_000],
    ]);
    expect(clips.map((clip) => [clip.before, clip.after])).toEqual([
      ["media", "cut"],
      ["cut", "cut"],
      ["cut", "media"],
    ]);
    expect(map.editedMs).toBe(53_000);
  });

  it("are divided at the splits, but not next to an edge", () => {
    const clips = clipsOf(map, [20_000, 12_000 + MIN_CLIP_MS / 2, 5000]);
    expect(
      clips.map((clip) => [clip.sourceStart, clip.sourceEnd, clip.before, clip.after]),
    ).toEqual([
      [0, 5000, "media", "split"],
      [5000, 10_000, "split", "cut"],
      [12_000, 20_000, "cut", "split"],
      [20_000, 30_000, "split", "cut"],
      [35_000, 60_000, "cut", "media"],
    ]);
  });

  it("are found under a time, and their trimmable edges near it", () => {
    const clips = clipsOf(map, [20_000]);
    expect(clipIndexAt(clips, 0)).toBe(0);
    expect(clipIndexAt(clips, 10_000)).toBe(1);
    expect(clipIndexAt(clips, 53_000)).toBe(-1);
    expect(clipEdgeAt(clips, 9_990, 50)).toEqual({ index: 0, side: "end" });
    expect(clipEdgeAt(clips, 10_020, 50)).toEqual({ index: 1, side: "start" });
    // The split at 20 s of the source (18 s edited) is not an edge to trim.
    expect(clipEdgeAt(clips, 18_000, 50)).toBeNull();
    expect(clipEdgeAt(clips, 2, 50)).toEqual({ index: 0, side: "start" });
  });

  const operations = [cutOp(10_000, 12_000), cutOp(30_000, 35_000), cutOp(30_000, 31_000)];

  it("trim the cut beside them, never below the limits", () => {
    const [first, second] = clipsOf(map, []);
    if (first === undefined || second === undefined) throw new Error("two clips");
    const after = cutBeside(operations, first, "end");
    expect(after).toEqual({ id: 10_000, start: 10_000, end: 12_000 });
    if (after === null) return;
    // The end of the first clip, 1 s later: the cut now starts at 11 s.
    expect(trimmedCut(first, "end", after, 11_000)).toEqual({ start: 11_000, end: 12_000 });
    // Too far: the cut keeps 40 ms.
    expect(trimmedCut(first, "end", after, 50_000)).toEqual({ start: 11_960, end: 12_000 });
    // The start of the second clip, 1 s later: 1 s more removed.
    expect(trimmedCut(second, "start", after, 11_000)).toEqual({ start: 10_000, end: 13_000 });
    // Earlier: less removed, down to 40 ms.
    expect(trimmedCut(second, "start", after, 0)).toEqual({ start: 10_000, end: 10_040 });
    // No cut before the media, and of two cuts starting together, the longer.
    expect(cutBeside(operations, first, "start")).toBeNull();
    expect(cutBeside(operations, second, "end")).toEqual({
      id: 30_000,
      start: 30_000,
      end: 35_000,
    });
  });

  it("trim the media at its ends with a cut", () => {
    const clips = clipsOf(map, []);
    expect(trimmedMedia(map, clips, "start", 1500)).toEqual({ start: 0, end: 1500 });
    expect(trimmedMedia(map, clips, "start", -10)).toBeNull();
    expect(trimmedMedia(map, clips, "end", 50_000)).toEqual({ start: 57_000, end: 60_000 });
    expect(trimmedMedia(map, clips, "end", 60_000)).toBeNull();
  });

  it("are pictured live with a cut changed or added", () => {
    expect(removedWith(operations, 10_000, { start: 9000, end: 12_000 })).toEqual([
      { start: 9000, end: 12_000 },
      { start: 30_000, end: 35_000 },
    ]);
    // A new cut that reaches the next one joins it.
    expect(removedWith(operations, null, { start: 11_000, end: 31_000 })).toEqual([
      { start: 10_000, end: 35_000 },
    ]);
  });

  it("survive an edited video of nothing", () => {
    const empty = editedMap([{ start: 0, end: 5000 }], 5000);
    expect(empty.editedMs).toBe(0);
    expect(clipsOf(empty, [])).toEqual([]);
    expect(clipIndexAt([], 0)).toBe(-1);
    expect(clipEdgeAt([], 0, 50)).toBeNull();
    expect(Array.from(sourceAtSteps(empty, 0, 0, 3))).toEqual([5000, 5000, 5000]);
  });
});

describe("magnet", () => {
  it("pulls to the nearest point within the tolerance", () => {
    const points = [0, 1000, 2000, 5000];
    expect(nearestPoint(points, 1040, 50)).toBe(1000);
    expect(nearestPoint(points, 1960, 50)).toBe(2000);
    expect(nearestPoint(points, 1500, 50)).toBeNull();
    expect(nearestPoint([], 10, 50)).toBeNull();
  });
});
