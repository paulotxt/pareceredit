/**
 * The gain of the music at an instant of the output: volume, fades and the
 * ducking envelope. The same formulas as the export (`ae-tracks`, `mix.rs`
 * and `ducking.rs`), so the preview plays what the export writes
 * (docs/adr/0019-decisoes-da-sprint-8.md, item 14). The regions come from
 * Rust; nothing here derives them again.
 */
import type { DuckRegion, MusicClip } from "./types";

/** Every edge of a piece fades at least this long: a cut mid-wave clicks. */
export const EDGE_FADE_MS = 10;

/** Raised cosine from 0 to 1. */
export function ease(x: number): number {
  return 0.5 - 0.5 * Math.cos(Math.PI * Math.min(1, Math.max(0, x)));
}

/** The fades of `clip` in milliseconds, shortened together if they overlap. */
export function fades(clip: MusicClip): [number, number] {
  const length = Math.max(0, clip.endMs - clip.startMs);
  const fadeIn = Math.max(clip.fadeInMs, EDGE_FADE_MS);
  const fadeOut = Math.max(clip.fadeOutMs, EDGE_FADE_MS);
  if (fadeIn + fadeOut <= length) return [fadeIn, fadeOut];
  const share = length / (fadeIn + fadeOut);
  return [fadeIn * share, fadeOut * share];
}

/** The gain of the ducking at `ms`; 1 outside every region. */
export function duckGain(regions: readonly DuckRegion[], ms: number): number {
  // Regions are in time order and never overlap.
  let low = 0;
  let high = regions.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((regions[middle]?.releaseEndMs ?? 0) <= ms) low = middle + 1;
    else high = middle;
  }
  const region = regions[low];
  if (region === undefined || region.depthDb <= 0 || ms < region.attackStartMs) return 1;
  const depth = 10 ** (-region.depthDb / 20);
  if (ms < region.speechStartMs) {
    const span = Math.max(0.001, region.speechStartMs - region.attackStartMs);
    return 1 + (depth - 1) * ease((ms - region.attackStartMs) / span);
  }
  if (ms <= region.speechEndMs) return depth;
  const span = Math.max(0.001, region.releaseEndMs - region.speechEndMs);
  return depth + (1 - depth) * ease((ms - region.speechEndMs) / span);
}

/** The whole gain of `clip` at `ms` of the output; 0 outside the piece. */
export function musicGain(clip: MusicClip, regions: readonly DuckRegion[], ms: number): number {
  if (ms < clip.startMs || ms >= clip.endMs) return 0;
  const [fadeIn, fadeOut] = fades(clip);
  let gain = 10 ** (clip.volumeDb / 20);
  const fromStart = ms - clip.startMs;
  const toEnd = clip.endMs - ms;
  if (fadeIn > 0 && fromStart < fadeIn) gain *= ease(fromStart / fadeIn);
  if (fadeOut > 0 && toEnd < fadeOut) gain *= ease(toEnd / fadeOut);
  return clip.ducked ? gain * duckGain(regions, ms) : gain;
}
