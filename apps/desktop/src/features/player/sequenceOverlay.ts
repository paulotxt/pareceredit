/**
 * The frames and the opacity of an overlay of the sequence (ADR 0031,
 * item 10): the copy of `ae_core::sequence::overlay_frames` and
 * `overlay_alpha`, tested with the same numbers. Frame `n` of the program
 * has its middle at `(n + ½) / rate`; the overlay is shown when its start
 * is at or before that middle and its end after it.
 */

/** `ceil(a / b)` for integers held exactly by a number, `b > 0`. */
function ceilDiv(a: number, b: number): number {
  let q = Math.floor(a / b);
  while (q * b < a) q += 1;
  while ((q - 1) * b >= a) q -= 1;
  return q;
}

/** The smallest frame whose middle is at or after `atUs`. */
function firstMiddleAt(atUs: number, [num, den]: readonly [number, number]): number {
  return ceilDiv(2 * Math.round(atUs) * num - 1_000_000 * den, 2_000_000 * den);
}

/** The frames `[first, end)` of the program the overlay is shown on. */
export function overlayFrames(
  startUs: number,
  endUs: number,
  rate: readonly [number, number],
): [number, number] {
  const first = Math.max(0, firstMiddleAt(startUs, rate));
  return [first, Math.max(first, firstMiddleAt(endUs, rate))];
}

/** The opacity of the overlay on frame `n` of the program. */
export function overlayAlpha(
  n: number,
  rate: readonly [number, number],
  [startUs, endUs]: readonly [number, number],
  [fadeInUs, fadeOutUs]: readonly [number, number],
  opacity: number,
): number {
  const [first, end] = overlayFrames(startUs, endUs, rate);
  if (n < first || n >= end) return 0;
  const middle = ((n + 0.5) * rate[1]) / rate[0];
  const ramp = (from: number, fadeUs: number) =>
    fadeUs <= 0 ? 1 : Math.min(1, from / (fadeUs / 1e6));
  const alpha =
    opacity * ramp(middle - startUs / 1e6, fadeInUs) * ramp(endUs / 1e6 - middle, fadeOutUs);
  return Math.min(1, Math.max(0, alpha));
}

/** The frame of the program on screen at `seconds` of the export. */
export function frameAt(seconds: number, [num, den]: readonly [number, number]): number {
  // A frame shown at its start time, give or take the rounding of the
  // media clock.
  return Math.floor((seconds * num) / den + 1e-6);
}
