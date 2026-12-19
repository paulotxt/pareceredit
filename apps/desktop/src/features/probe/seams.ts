/**
 * The passages from one video to the other in the player of the sequence,
 * measured by the rule of S13-A1 (ADR 0025, item 19, and the note on its
 * proof) from the frames both `<video>` elements presented.
 */

/** A frame one element presented, with the clip that element held then. */
export interface PresentedFrame {
  element: number;
  clip: number;
  mediaTime: number;
  /** `expectedDisplayTime` of the frame, in milliseconds. */
  displayTime: number;
  /** The `now` of the frame callback, in milliseconds (S14-A4, ADR 0027 item 13). */
  callbackTime?: number | null;
  /** `presentationTime` and `presentedFrames` of the frame (S14-A4, item 13). */
  presentationTime?: number | null;
  presentedFrames?: number | null;
  /**
   * The element was the one on screen when it presented the frame. A hidden
   * element presents frames too (the first of a new source, before its seek
   * to the entry): no one sees them, and they are no part of a passage.
   * Absent means shown (S13 recorded no such field).
   */
  shown?: boolean;
  /** A cut frame presented under the still of a jump (ADR 0031, item 19): no one sees it. */
  covered?: boolean;
}

/** What the rule needs of a clip: its rate and its first and last frames. */
export interface SeamClip {
  fps: number;
  firstFrame: number;
  lastFrame: number;
}

export interface Seam {
  /** Both frames of the rule were found. */
  found: boolean;
  /** (after − before − 1/rate out − 1/rate in) × rate of the sequence. */
  delayFrames: number;
  /** Media time of the frame after the seam, and the one it must be, in µs. */
  afterUs: number;
  expectedUs: number;
  /** The frame after is less than half a frame from the one it must be. */
  rightFrame: boolean;
  /** Frames of the clip that ends, past its last, shown before the frame after. */
  wrongFrames: number;
}

const frameOf = (clip: SeamClip, frame: PresentedFrame): number =>
  Math.round(frame.mediaTime * clip.fps);

/**
 * One measurement per seam between clip `i` and clip `i + 1`:
 * - after: the first frame the clip that starts presents other than its
 *   entry (the entry was shown when its element was parked);
 * - before: the last frame of the clip that ends presented before it;
 * - wrong: a frame of the clip that ends, past its last, before the frame after.
 * The clips have no cut inside, so the frame after must be the entry's next.
 */
export function measureSeams(
  clips: readonly SeamClip[],
  frames: readonly PresentedFrame[],
  sequenceFps: number,
): Seam[] {
  const seams: Seam[] = [];
  frames = frames.filter((frame) => frame.shown !== false);
  for (let index = 0; index + 1 < clips.length; index += 1) {
    const out = clips[index];
    const coming = clips[index + 1];
    if (out === undefined || coming === undefined) continue;
    const expected = (coming.firstFrame + 1) / coming.fps;
    const after = frames.findIndex(
      (frame) => frame.clip === index + 1 && frameOf(coming, frame) !== coming.firstFrame,
    );
    let before = -1;
    let wrongFrames = 0;
    const limit = after < 0 ? frames.length : after;
    for (let at = 0; at < limit; at += 1) {
      const frame = frames[at];
      if (frame === undefined || frame.clip !== index) continue;
      const number = frameOf(out, frame);
      if (number > out.lastFrame) wrongFrames += 1;
      else if (number >= out.firstFrame) before = at;
    }
    const afterFrame = frames[after];
    const beforeFrame = frames[before];
    if (afterFrame === undefined || beforeFrame === undefined) {
      seams.push({
        found: false,
        delayFrames: Number.NaN,
        afterUs: afterFrame === undefined ? -1 : Math.round(afterFrame.mediaTime * 1e6),
        expectedUs: Math.round(expected * 1e6),
        rightFrame: false,
        wrongFrames,
      });
      continue;
    }
    const gap = (afterFrame.displayTime - beforeFrame.displayTime) / 1000;
    seams.push({
      found: true,
      delayFrames: (gap - 1 / out.fps - 1 / coming.fps) * sequenceFps,
      afterUs: Math.round(afterFrame.mediaTime * 1e6),
      expectedUs: Math.round(expected * 1e6),
      rightFrame: Math.abs(afterFrame.mediaTime - expected) < 0.5 / coming.fps,
      wrongFrames,
    });
  }
  return seams;
}
