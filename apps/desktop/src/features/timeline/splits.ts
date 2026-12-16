/**
 * The splits of the timeline and their own undo history (ADR 0024, item 4).
 *
 * A split lives in memory for the session of the app: it changes no
 * operation, so the undo stack of the project never sees it. Its history is
 * kept here, and Ctrl+Z takes it first while the project is still at the
 * revision the split was made on: the split, or the join, is then the last
 * thing the user did. Once the project changes (an edit, an undo or a redo),
 * the older splits stay where they are and Ctrl+Z goes to the project, so
 * one undo never jumps over a later edit.
 */

import { useSyncExternalStore } from "react";

import { useAppStore } from "@/store/app";

interface Step {
  assetId: number;
  /** The revision of the project when the step was made. */
  revision: number;
  before: number[];
  after: number[];
}

const EMPTY: number[] = [];
const splits = new Map<number, number[]>();
const undone: Step[] = [];
const done: Step[] = [];
const listeners = new Set<() => void>();

function changed(): void {
  for (const listener of listeners) listener();
}

/** The revision of the project shown for `assetId`, or null. */
function revisionOf(assetId: number): number | null {
  const edits = useAppStore.getState().edits;
  return edits !== null && edits.assetId === assetId ? edits.revision : null;
}

/** The split points of an asset, in source milliseconds. */
export function splitsOf(assetId: number): number[] {
  return splits.get(assetId) ?? EMPTY;
}

/** Replaces the splits of an asset as one step of its history. */
export function setSplits(assetId: number, next: number[]): void {
  const before = splitsOf(assetId);
  splits.set(assetId, next);
  done.push({ assetId, revision: revisionOf(assetId) ?? -1, before, after: next });
  undone.length = 0;
  changed();
}

/** Whether `step` is the last thing done on the asset, at its revision. */
function current(step: Step | undefined, assetId: number): step is Step {
  return step !== undefined && step.assetId === assetId && step.revision === revisionOf(assetId);
}

/** The action kind of a step, named like the project's (`edits.action.*`). */
function kindOf(step: Step): string {
  return step.after.length > step.before.length ? "timeline.split" : "timeline.join";
}

/** What Ctrl+Z would undo here, when it is a split or a join. */
export function splitUndo(assetId: number): string | null {
  const step = done.at(-1);
  return current(step, assetId) ? kindOf(step) : null;
}

/** What Ctrl+Shift+Z would redo here, when it is a split or a join. */
export function splitRedo(assetId: number): string | null {
  const step = undone.at(-1);
  return current(step, assetId) ? kindOf(step) : null;
}

/** Undoes the last split or join, if it is the last thing done. */
export function undoSplit(assetId: number): boolean {
  const step = done.at(-1);
  if (!current(step, assetId)) return false;
  done.pop();
  undone.push(step);
  splits.set(assetId, step.before);
  changed();
  return true;
}

/** Redoes the last undone split or join, if nothing changed since. */
export function redoSplit(assetId: number): boolean {
  const step = undone.at(-1);
  if (!current(step, assetId)) return false;
  undone.pop();
  done.push(step);
  splits.set(assetId, step.after);
  changed();
  return true;
}

// Asset ids are per project: another project starts with no splits.
useAppStore.subscribe((state, previous) => {
  if (state.project?.id !== previous.project?.id) resetSplits();
});

export function subscribeSplits(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** The split points of an asset, for a component that draws them. */
export function useSplits(assetId: number): number[] {
  return useSyncExternalStore(subscribeSplits, () => splitsOf(assetId));
}

/** Splits and revisions both decide what undo and redo would take. */
function subscribeHistory(listener: () => void): () => void {
  const forget = subscribeSplits(listener);
  const leave = useAppStore.subscribe(listener);
  return () => {
    forget();
    leave();
  };
}

/** What Ctrl+Z and Ctrl+Shift+Z would take from the splits of an asset. */
export function useSplitHistory(assetId: number | null): {
  undo: string | null;
  redo: string | null;
} {
  const undo = useSyncExternalStore(subscribeHistory, () =>
    assetId === null ? null : splitUndo(assetId),
  );
  const redo = useSyncExternalStore(subscribeHistory, () =>
    assetId === null ? null : splitRedo(assetId),
  );
  return { undo, redo };
}

/** For the tests: forgets every split and step. */
export function resetSplits(): void {
  splits.clear();
  done.length = 0;
  undone.length = 0;
  changed();
}
