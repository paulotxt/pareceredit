import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { useAppStore } from "@/store/app";

import {
  redoSplit,
  resetSplits,
  setSplits,
  splitRedo,
  splitUndo,
  splitsOf,
  undoSplit,
} from "./splits";

/** The project shows asset 7 at `revision`. */
function at(revision: number): void {
  useAppStore.setState({
    edits: {
      assetId: 7,
      revision,
      operations: [],
      sourceDurationMs: 60_000,
      outputDurationMs: 60_000,
      undo: null,
      redo: null,
    },
  });
}

describe("the split history", () => {
  beforeEach(() => {
    resetSplits();
    at(3);
  });
  afterEach(() => {
    useAppStore.setState({ edits: null });
  });

  it("undoes and redoes a split and a join while the project stays put", () => {
    setSplits(7, [10_000]);
    setSplits(7, [10_000, 20_000]);
    setSplits(7, [20_000]);
    expect(splitUndo(7)).toBe("timeline.join");
    expect(undoSplit(7)).toBe(true);
    expect(splitsOf(7)).toEqual([10_000, 20_000]);
    expect(splitUndo(7)).toBe("timeline.split");
    expect(undoSplit(7)).toBe(true);
    expect(splitsOf(7)).toEqual([10_000]);
    expect(splitRedo(7)).toBe("timeline.split");
    expect(redoSplit(7)).toBe(true);
    expect(splitsOf(7)).toEqual([10_000, 20_000]);
    // A new split drops what was undone.
    setSplits(7, [10_000, 20_000, 30_000]);
    expect(splitRedo(7)).toBeNull();
    expect(redoSplit(7)).toBe(false);
  });

  it("leaves undo to the project once the project changed", () => {
    setSplits(7, [10_000]);
    // A cut after the split: Ctrl+Z must undo the cut, not the split.
    at(4);
    expect(splitUndo(7)).toBeNull();
    expect(undoSplit(7)).toBe(false);
    expect(splitsOf(7)).toEqual([10_000]);
    // Another asset never takes the step.
    at(3);
    expect(undoSplit(8)).toBe(false);
    expect(undoSplit(7)).toBe(true);
    expect(splitsOf(7)).toEqual([]);
  });

  it("starts another project with no splits", () => {
    useAppStore.setState({ project: { id: "a", name: "A", path: "a.autoedit" } });
    setSplits(7, [10_000]);
    useAppStore.setState({ project: { id: "b", name: "B", path: "b.autoedit" } });
    expect(splitsOf(7)).toEqual([]);
    expect(undoSplit(7)).toBe(false);
    useAppStore.setState({ project: undefined });
  });
});
