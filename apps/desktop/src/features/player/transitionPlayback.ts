/**
 * The transitions between clips in the preview of the sequence (ADR 0030,
 * items 9, 11 and 12): which frame of the window a sequence instant is and
 * how much of each clip it shows. Pure functions, tested without a browser;
 * the export draws the same formula (ADR 0030, item 9a). The sound is not
 * mixed in the preview (item 12).
 */

export type TransitionKind = "dissolve" | "black";

/** A transition as the export makes it, in frames of the sequence. */
export interface EntryWindow {
  kind: TransitionKind;
  /** Frames of the clip leaving, before the cut. */
  before: number;
  /** Frames of the clip coming in, after the cut. */
  after: number;
  /** Length of a frame of the sequence, in microseconds. */
  frameUs: number;
}

/** How much of the clip leaving and of the clip coming in a frame shows (or lets be heard). */
export interface Weights {
  leaving: number;
  coming: number;
}

/** Frames of the whole window. */
export const windowFrames = (window: EntryWindow): number => window.before + window.after;

/**
 * The frame `k` of the window that the sequence instant `atUs` shows, for a
 * transition whose cut is at `cutUs`; null outside the window. The frame
 * that holds the instant, as the stage picks the frame it draws
 * (`frameStartSeconds`): an instant in the second half of a frame is still
 * that frame (S16-A4), and one a hair before a frame starts, as the
 * instants of the frames often are, is already that frame.
 */
export function windowFrame(window: EntryWindow, cutUs: number, atUs: number): number | null {
  const k = Math.floor((atUs - cutUs) / window.frameUs + 0.01) + window.before;
  return k >= 0 && k < windowFrames(window) ? k : null;
}

/** The picture of frame `k` (ADR 0030, item 9a). */
export function pictureWeights(window: EntryWindow, k: number): Weights {
  if (window.kind === "dissolve") {
    const p = (k + 0.5) / windowFrames(window);
    return { leaving: 1 - p, coming: p };
  }
  if (k < window.before) return { leaving: 1 - (k + 0.5) / window.before, coming: 0 };
  return { leaving: 0, coming: (k - window.before + 0.5) / window.after };
}
