import { describe, expect, it } from "vitest";

import type { OperationView } from "@/lib/types";

import { removedStretches, toOutput, toSource } from "./timemap";

function cut(
  startMs: number,
  endMs: number,
  state: OperationView["state"] = "accepted",
): OperationView {
  return {
    id: startMs,
    kind: "cut",
    startMs,
    endMs,
    state,
    manual: false,
    confidence: null,
    gainCdb: null,
  } as OperationView;
}

describe("time map", () => {
  const removed = removedStretches([
    cut(4000, 5000),
    cut(1000, 2000),
    cut(1500, 2500),
    cut(8000, 9000, "suggested"),
  ]);

  it("merges the accepted cuts and leaves the others", () => {
    expect(removed).toEqual([
      { start: 1000, end: 2500 },
      { start: 4000, end: 5000 },
    ]);
  });

  it("turns source time into output time and back", () => {
    expect(toOutput(removed, 500)).toBe(500);
    expect(toOutput(removed, 3000)).toBe(1500);
    // Inside a cut: where the cut is on the output.
    expect(toOutput(removed, 2000)).toBe(1000);
    expect(toOutput(removed, 6000)).toBe(3500);
    expect(toSource(removed, 1500)).toBe(3000);
    expect(toSource(removed, 3500)).toBe(6000);
    for (const source of [0, 999, 2500, 3999, 5000, 7000]) {
      expect(toSource(removed, toOutput(removed, source))).toBe(source);
    }
  });

  it("puts the end of a stretch before the cut it touches", () => {
    // Output 1000 is where the first cut is: a start goes after it, an end before.
    expect(toSource(removed, 1000)).toBe(2500);
    expect(toSource(removed, 1000, true)).toBe(1000);
  });
});
