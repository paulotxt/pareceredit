import { describe, expect, it } from "vitest";

import type { CaptionBlockView } from "@/lib/types";

import { merge, pin, restyle, splitAt, toggleBreakAt } from "./blocks";

function block(lines: number[][], style: string | null = null): CaptionBlockView {
  return {
    key: lines[0]?.[0] ?? 0,
    pinned: null,
    startMs: 0,
    endMs: 1000,
    lines: lines.map((line) => line.map((id) => ({ id, text: `w${id}` }))),
    style,
    hidden: false,
  };
}

describe("subtitle block edits", () => {
  it("pin the block as it is", () => {
    expect(pin(block([[1, 2], [3]], "{}"))).toEqual([{ lines: [[1, 2], [3]], style: "{}" }]);
  });

  it("split a block at a word", () => {
    expect(
      splitAt(
        block([
          [1, 2],
          [3, 4],
        ]),
        4,
      ),
    ).toEqual([
      { lines: [[1, 2], [3]], style: null },
      { lines: [[4]], style: null },
    ]);
    expect(
      splitAt(
        block([
          [1, 2],
          [3, 4],
        ]),
        3,
      ),
    ).toEqual([
      { lines: [[1, 2]], style: null },
      { lines: [[3, 4]], style: null },
    ]);
    expect(splitAt(block([[1, 2]]), 1)).toBeNull();
    expect(splitAt(block([[1, 2]]), 9)).toBeNull();
  });

  it("break a line at a word, or join it back", () => {
    expect(toggleBreakAt(block([[1, 2, 3]]), 2)).toEqual([{ lines: [[1], [2, 3]], style: null }]);
    expect(toggleBreakAt(block([[1], [2, 3]]), 2)).toEqual([{ lines: [[1, 2, 3]], style: null }]);
    expect(toggleBreakAt(block([[1, 2]]), 1)).toBeNull();
  });

  it("merge two blocks", () => {
    expect(merge(block([[1], [2]], "{}"), block([[3], [4]]))).toEqual([
      { lines: [[1], [2, 3], [4]], style: "{}" },
    ]);
  });

  it("give a block its own style and take it back", () => {
    expect(restyle(block([[1]]), "{}")).toEqual([{ lines: [[1]], style: "{}" }]);
    expect(restyle(block([[1]], "{}"), null)).toEqual([{ lines: [[1]], style: null }]);
  });
});
