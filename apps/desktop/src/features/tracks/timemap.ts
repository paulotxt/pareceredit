/**
 * Source time and output time of one asset. The timeline, the player and
 * the cuts work on the source; music and overlays are anchored on the
 * output (docs/adr/0019-decisoes-da-sprint-8.md, item 2). The accepted cuts
 * turn one into the other, as `TimeMap` does in Rust.
 */
import type { OperationView } from "@/lib/types";

/** A removed stretch of the source, in milliseconds. */
export interface Removed {
  start: number;
  end: number;
}

/** The accepted cuts, sorted and merged. */
export function removedStretches(operations: readonly OperationView[]): Removed[] {
  const cuts = operations
    .filter((operation) => operation.kind === "cut" && operation.state === "accepted")
    .map((operation) => ({ start: operation.startMs, end: operation.endMs }))
    .filter((cut) => cut.end > cut.start)
    .sort((a, b) => a.start - b.start);
  const merged: Removed[] = [];
  for (const cut of cuts) {
    const last = merged[merged.length - 1];
    if (last !== undefined && cut.start <= last.end) last.end = Math.max(last.end, cut.end);
    else merged.push({ ...cut });
  }
  return merged;
}

/**
 * The output time of `sourceMs`. A time inside a cut is the output time
 * where the cut is, as the player jumps there.
 */
export function toOutput(removed: readonly Removed[], sourceMs: number): number {
  let before = 0;
  for (const cut of removed) {
    if (cut.start >= sourceMs) break;
    before += Math.min(sourceMs, cut.end) - cut.start;
  }
  return sourceMs - before;
}

/**
 * The source time shown at `outputMs`: the first kept instant there. For
 * the `end` of a stretch, the last kept instant before it: a stretch that
 * ends where a cut begins is drawn up to the cut, not past it.
 */
export function toSource(removed: readonly Removed[], outputMs: number, end = false): number {
  let source = outputMs;
  for (const cut of removed) {
    if (end ? cut.start >= source : cut.start > source) break;
    source += cut.end - cut.start;
  }
  return source;
}
