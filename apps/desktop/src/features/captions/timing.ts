/** Frames `[start, end)` of the source that the output keeps. */
export interface FrameSpan {
  start: number;
  end: number;
}

/**
 * Index in the output of the source frame shown at `mediaTime` seconds, or
 * `null` when that frame is cut. Frames are counted at `fps`, as the export
 * counts them (`TimeMap::kept_frames`).
 */
export function outputFrame(
  spans: readonly FrameSpan[],
  mediaTime: number,
  fps: number,
): number | null {
  const frame = Math.round(mediaTime * fps);
  let before = 0;
  for (const span of spans) {
    if (frame < span.start) return null;
    if (frame < span.end) return before + frame - span.start;
    before += span.end - span.start;
  }
  return null;
}

/**
 * First microsecond at or after the start of output frame `frame` at
 * `num / den` frames per second: `FrameRate::frame_start` of the Rust side,
 * in exact integer arithmetic (the values stay far below 2^53).
 */
export function frameStartMicros(frame: number, [num, den]: readonly [number, number]): number {
  const numerator = frame * den * 1_000_000;
  let quotient = Math.floor(numerator / num);
  // The division of two exact integers may land one off: correct it.
  while (quotient * num > numerator) quotient -= 1;
  while ((quotient + 1) * num <= numerator) quotient += 1;
  return quotient * num === numerator ? quotient : quotient + 1;
}
