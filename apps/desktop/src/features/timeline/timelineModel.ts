/**
 * Geometry of the timeline: which stretch of the media is visible, at what
 * zoom, and what is under the pointer. Pure functions, so the canvas only
 * draws and the rules are tested without a browser.
 */

/** The visible stretch: where it starts and how much time one pixel covers. */
export interface TimelineView {
  startMs: number;
  msPerPixel: number;
}

/** A cut or a gain as drawn: only what the geometry needs. */
export interface Region {
  id: number;
  startMs: number;
  endMs: number;
}

export type Edge = "start" | "end";

/** How close to an edge, in pixels, the pointer grabs it. */
export const EDGE_GRAB_PIXELS = 6;
/** The closest zoom: one pixel per 2 ms, half a frame at 30 fps or so. */
export const MIN_MS_PER_PIXEL = 2;
/** A region is never dragged shorter than this. */
export const MIN_REGION_MS = 40;

/** The zoom at which the whole media fits the width. */
export function fitZoom(durationMs: number, width: number): number {
  return Math.max(MIN_MS_PER_PIXEL, durationMs / Math.max(1, width));
}

/** A view that shows the whole media. */
export function fitView(durationMs: number, width: number): TimelineView {
  return { startMs: 0, msPerPixel: fitZoom(durationMs, width) };
}

/** Keeps the view inside the media and the zoom inside its limits. */
export function clampView(view: TimelineView, durationMs: number, width: number): TimelineView {
  const msPerPixel = Math.min(
    fitZoom(durationMs, width),
    Math.max(MIN_MS_PER_PIXEL, view.msPerPixel),
  );
  const lastStart = Math.max(0, durationMs - width * msPerPixel);
  return { msPerPixel, startMs: Math.min(lastStart, Math.max(0, view.startMs)) };
}

export function timeAt(view: TimelineView, x: number): number {
  return view.startMs + x * view.msPerPixel;
}

export function xAt(view: TimelineView, ms: number): number {
  return (ms - view.startMs) / view.msPerPixel;
}

/** Zooms by `factor` (above 1 zooms out) keeping the time under `x` in place. */
export function zoomAt(
  view: TimelineView,
  factor: number,
  x: number,
  durationMs: number,
  width: number,
): TimelineView {
  const anchor = timeAt(view, x);
  const msPerPixel = Math.min(
    fitZoom(durationMs, width),
    Math.max(MIN_MS_PER_PIXEL, view.msPerPixel * factor),
  );
  return clampView({ msPerPixel, startMs: anchor - x * msPerPixel }, durationMs, width);
}

/** Scrolls by `pixels` (positive moves later in time). */
export function scrollBy(
  view: TimelineView,
  pixels: number,
  durationMs: number,
  width: number,
): TimelineView {
  return clampView(
    { ...view, startMs: view.startMs + pixels * view.msPerPixel },
    durationMs,
    width,
  );
}

/** Scrolls just enough for `ms` to be visible, with a margin; used to follow the playhead. */
export function reveal(
  view: TimelineView,
  ms: number,
  durationMs: number,
  width: number,
): TimelineView {
  const x = xAt(view, ms);
  const margin = Math.min(80, width / 4);
  if (x >= margin && x <= width - margin) return view;
  return clampView({ ...view, startMs: ms - margin * view.msPerPixel }, durationMs, width);
}

/** The regions that touch the visible stretch. `regions` must be sorted by start. */
export function visibleRegions<T extends Region>(
  regions: readonly T[],
  view: TimelineView,
  width: number,
): T[] {
  const endMs = timeAt(view, width);
  // First region that ends after the view starts: binary search on the start
  // is not enough because regions may overlap, so step back while needed.
  let low = 0;
  let high = regions.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((regions[middle]?.startMs ?? 0) < view.startMs) low = middle + 1;
    else high = middle;
  }
  while (low > 0 && (regions[low - 1]?.endMs ?? 0) > view.startMs) low -= 1;
  const visible: T[] = [];
  for (let index = low; index < regions.length; index += 1) {
    const region = regions[index];
    if (region === undefined || region.startMs >= endMs) break;
    if (region.endMs > view.startMs) visible.push(region);
  }
  return visible;
}

/** The edge of a region under the pointer, if any; the nearest one wins. */
export function edgeAt(
  regions: readonly Region[],
  view: TimelineView,
  x: number,
): { id: number; edge: Edge } | null {
  let best: { id: number; edge: Edge; distance: number } | null = null;
  for (const region of regions) {
    for (const edge of ["start", "end"] as const) {
      const distance = Math.abs(xAt(view, edge === "start" ? region.startMs : region.endMs) - x);
      if (distance <= EDGE_GRAB_PIXELS && (best === null || distance < best.distance)) {
        best = { id: region.id, edge, distance };
      }
    }
  }
  return best === null ? null : { id: best.id, edge: best.edge };
}

/** The region under the pointer, if any. */
export function regionAt<T extends Region>(
  regions: readonly T[],
  view: TimelineView,
  x: number,
): T | null {
  const ms = timeAt(view, x);
  return regions.find((region) => region.startMs <= ms && ms < region.endMs) ?? null;
}

/**
 * The region with one edge dragged to `ms`: kept inside the media, at least
 * `MIN_REGION_MS` long and without crossing its own other edge.
 */
export function dragEdge(region: Region, edge: Edge, ms: number, durationMs: number): Region {
  const rounded = Math.round(ms);
  if (edge === "start") {
    const startMs = Math.min(Math.max(0, rounded), region.endMs - MIN_REGION_MS);
    return { ...region, startMs };
  }
  const endMs = Math.max(Math.min(durationMs, rounded), region.startMs + MIN_REGION_MS);
  return { ...region, endMs };
}

/** Spacing of the ruler marks, in ms: a round number that leaves them ~90 px apart. */
export function rulerStep(msPerPixel: number): number {
  const steps = [
    100, 200, 500, 1000, 2000, 5000, 10_000, 15_000, 30_000, 60_000, 120_000, 300_000, 600_000,
    900_000, 1_800_000, 3_600_000,
  ];
  const wanted = msPerPixel * 90;
  return steps.find((step) => step >= wanted) ?? 3_600_000;
}
