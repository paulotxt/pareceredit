import { describe, expect, it } from "vitest";

import { cutsBetween, measureJumps, type Piece, type ShownFrame } from "./jumps";

const fps = 30;
const frameMs = 1000 / fps;
/** A piece from one frame up to, not including, another. */
const piece = (first: number, end: number): Piece => ({ start: first / fps, end: end / fps });

/** The frames given, shown one after the other with no delay between them. */
function play(frames: number[], lateAt: Record<number, number> = {}): ShownFrame[] {
  let clock = 1000;
  return frames.map((frame) => {
    clock += frameMs * (1 + (lateAt[frame] ?? 0));
    return { mediaTime: frame / fps, displayTime: clock };
  });
}

const range = (first: number, end: number): number[] =>
  Array.from({ length: end - first }, (_, offset) => first + offset);

describe("measureJumps", () => {
  const pieces = [piece(0, 10), piece(15, 25), piece(30, 40)];
  const kept = [...range(0, 10), ...range(15, 25), ...range(30, 40)];

  it("reports no delay when the kept frames follow each other", () => {
    const jumps = measureJumps(pieces, play(kept), fps);
    expect(jumps).toHaveLength(2);
    expect(jumps[0]?.delayFrames).toBeCloseTo(0, 6);
    expect(jumps[0]?.resumedTime).toBeCloseTo(16 / fps, 9);
    expect(jumps[1]?.delayFrames).toBeCloseTo(0, 6);
    expect(jumps[1]?.resumedTime).toBeCloseTo(31 / fps, 9);
  });

  it("measures how long the last frame before a cut stayed up", () => {
    // The first frame after the second cut comes two frames late.
    const jumps = measureJumps(pieces, play(kept, { 30: 2 }), fps);
    expect(jumps[0]?.delayFrames).toBeCloseTo(0, 6);
    expect(jumps[1]?.delayFrames).toBeCloseTo(2, 6);
  });

  it("gives away a frame of the cut that got to the screen", () => {
    const leaked = [...range(0, 11), ...range(15, 25), ...range(30, 40)];
    const [first] = measureJumps(pieces, play(leaked), fps);
    // The second frame after the piece is the first of the next one, not its second.
    expect(first?.resumedTime).toBeCloseTo(15 / fps, 9);
  });

  it("gives away a kept frame that was skipped", () => {
    const skipped = [...range(0, 10), 15, ...range(17, 25), ...range(30, 40)];
    const [first] = measureJumps(pieces, play(skipped), fps);
    expect(first?.resumedTime).toBeCloseTo(17 / fps, 9);
  });

  it("follows pieces of a single frame", () => {
    const short = [piece(0, 10), piece(15, 16), piece(20, 30)];
    const jumps = measureJumps(short, play([...range(0, 10), 15, ...range(20, 30)]), fps);
    expect(jumps).toHaveLength(2);
    // After the first piece: its second next frame is the first of the third piece.
    expect(jumps[0]?.resumedTime).toBeCloseTo(20 / fps, 9);
    expect(jumps[1]?.resumedTime).toBeCloseTo(21 / fps, 9);
    expect(jumps[1]?.delayFrames).toBeCloseTo(0, 6);
  });

  it("leaves out the jumps playback never reached", () => {
    expect(measureJumps(pieces, play(range(0, 10)), fps)).toHaveLength(0);
    expect(measureJumps(pieces, play([...range(0, 10), ...range(15, 25)]), fps)).toHaveLength(1);
    expect(measureJumps(pieces, [], fps)).toHaveLength(0);
  });

  it("keeps measuring when a whole piece was never shown", () => {
    const short = [piece(0, 10), piece(15, 16), piece(20, 30)];
    const jumps = measureJumps(short, play([...range(0, 10), ...range(20, 30)]), fps);
    expect(jumps).toHaveLength(2);
    // Both are counted from the last frame of the first piece.
    expect(jumps[0]?.resumedTime).toBeCloseTo(21 / fps, 9);
    expect(jumps[1]?.resumedTime).toBeCloseTo(21 / fps, 9);
  });
});

describe("cutsBetween", () => {
  it("lists the stretch between each pair of pieces", () => {
    expect(cutsBetween([piece(0, 10), piece(15, 25), piece(30, 40)])).toEqual([
      { start: 10 / fps, end: 15 / fps },
      { start: 25 / fps, end: 30 / fps },
    ]);
    expect(cutsBetween([piece(0, 10)])).toEqual([]);
  });
});
