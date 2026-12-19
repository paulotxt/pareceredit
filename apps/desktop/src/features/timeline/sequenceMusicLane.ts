/**
 * The music lane of the timeline of the sequence (ADR 0029, items 1 to 5):
 * the pieces of the music of the sequence, their fades and the ducking
 * envelope over them, all in milliseconds of the sequence. Pure functions
 * and drawing; the gestures live in `SequenceTimeline`.
 */

import type { MusicClip, SequenceRegion } from "@/features/tracks/types";

import type { Colors } from "./colors";
import {
  ENVELOPE_HEIGHT,
  MUSIC_HEIGHT,
  pieceAt,
  reachIndex,
  visibleSpan,
  type Grip,
  type Placed,
  type Span,
} from "./lanes";
import { timeAt, xAt, type TimelineView } from "./timelineModel";

/** The height the lane takes under the clips: the lane and a gap. */
export const MUSIC_LANE_SPACE = MUSIC_HEIGHT + 2;
/** Range of the depth of one region, in dB, as on the timeline of a video. */
export const MIN_DEPTH_DB = 6;
export const MAX_DEPTH_DB = 30;
/** Depth change per pixel of vertical drag on the envelope. */
export const DB_PER_PIXEL = 0.5;
/** Half the side of the square of a fade handle, and how near it is grabbed. */
const HANDLE_PIXELS = 3;
const HANDLE_GRAB_PIXELS = 6;
/** The band at the top of a piece where its fade handles are grabbed. */
const HANDLE_BAND = 8;
/** Pieces narrower than this get no name and no handles drawn. */
const LABEL_MIN_WIDTH = 48;
const HANDLES_MIN_WIDTH = 16;
/** Beats closer than this are not drawn. */
const BEAT_MIN_PIXELS = 4;
const BEAT_TICK_HEIGHT = 4;

export interface MusicLane {
  top: number;
  height: number;
}

/** The music and the regions as the lane finds them: sorted, with their reach. */
export interface MusicRow {
  music: MusicClip[];
  placed: Placed[];
  reach: Float64Array;
  regions: SequenceRegion[];
  regionsPlaced: Placed[];
  regionReach: Float64Array;
}

const placedOf = (clip: MusicClip): Placed => ({
  id: clip.id,
  startMs: clip.startMs,
  endMs: clip.endMs,
});

export function musicRowOf(
  music: readonly MusicClip[],
  regions: readonly SequenceRegion[],
): MusicRow {
  const sortedMusic = [...music].sort((a, b) => a.startMs - b.startMs);
  const sortedRegions = [...regions].sort((a, b) => a.attackStartMs - b.attackStartMs);
  const placed = sortedMusic.map(placedOf);
  const regionsPlaced = sortedRegions.map((region, index) => ({
    id: index,
    startMs: region.attackStartMs,
    endMs: region.releaseEndMs,
  }));
  return {
    music: sortedMusic,
    placed,
    reach: reachIndex(placed),
    regions: sortedRegions,
    regionsPlaced,
    regionReach: reachIndex(regionsPlaced),
  };
}

export type MusicHit =
  | { kind: "region"; region: SequenceRegion }
  | { kind: "fade"; index: number; fade: "in" | "out" }
  | { kind: "piece"; index: number; grip: Grip };

/** The same region of the ducking, after the regions are read again. */
export function sameRegion(
  a: { assetId: number; sourceAtUs: number },
  b: { assetId: number; sourceAtUs: number },
): boolean {
  return a.assetId === b.assetId && a.sourceAtUs === b.sourceAtUs;
}

/** Where on the lane the fade handles of a piece are: x of the end of its fade in, of the start of its fade out. */
function handlesOf(view: TimelineView, clip: MusicClip): { fadeIn: number; fadeOut: number } {
  return {
    fadeIn: xAt(view, clip.startMs + clip.fadeInMs),
    fadeOut: xAt(view, clip.endMs - clip.fadeOutMs),
  };
}

/**
 * What is under the point (`x`, `y`) of the lane: a region of the envelope
 * at its top; a fade handle in the band under it; a piece, or its edge,
 * below.
 */
export function musicHit(
  row: MusicRow,
  view: TimelineView,
  lane: MusicLane,
  x: number,
  y: number,
  edgePixels: number,
): MusicHit | null {
  if (y < lane.top || y >= lane.top + lane.height) return null;
  const ms = timeAt(view, x);
  if (y < lane.top + ENVELOPE_HEIGHT) {
    const [first, last] = visibleSpan(row.regionsPlaced, row.regionReach, ms, ms);
    for (let index = last - 1; index >= first; index -= 1) {
      const region = row.regions[index];
      if (region !== undefined && ms >= region.attackStartMs && ms < region.releaseEndMs) {
        return { kind: "region", region };
      }
    }
    return null;
  }
  const { placed } = row;
  if (y < lane.top + ENVELOPE_HEIGHT + HANDLE_BAND) {
    const slackMs = HANDLE_GRAB_PIXELS * view.msPerPixel;
    const [first, last] = visibleSpan(placed, row.reach, ms - slackMs, ms + slackMs);
    for (let index = last - 1; index >= first; index -= 1) {
      const clip = row.music[index];
      if (clip === undefined) continue;
      if (xAt(view, clip.endMs) - xAt(view, clip.startMs) < HANDLES_MIN_WIDTH) continue;
      const handles = handlesOf(view, clip);
      if (Math.abs(x - handles.fadeIn) <= HANDLE_GRAB_PIXELS)
        return { kind: "fade", index, fade: "in" };
      if (Math.abs(x - handles.fadeOut) <= HANDLE_GRAB_PIXELS)
        return { kind: "fade", index, fade: "out" };
    }
  }
  const found = pieceAt(placed, row.reach, ms, edgePixels * view.msPerPixel);
  return found === null ? null : { kind: "piece", index: found.index, grip: found.grip };
}

/**
 * The fades of `clip` with one of them dragged to `pointerMs`: from 0 to
 * the length of the piece, and the two together never longer than it.
 */
export function dragFades(
  clip: MusicClip,
  fade: "in" | "out",
  pointerMs: number,
): { fadeInMs: number; fadeOutMs: number } {
  const length = clip.endMs - clip.startMs;
  if (fade === "in") {
    const fadeInMs = Math.round(
      Math.max(0, Math.min(length - clip.fadeOutMs, pointerMs - clip.startMs)),
    );
    return { fadeInMs, fadeOutMs: clip.fadeOutMs };
  }
  const fadeOutMs = Math.round(
    Math.max(0, Math.min(length - clip.fadeInMs, clip.endMs - pointerMs)),
  );
  return { fadeInMs: clip.fadeInMs, fadeOutMs };
}

/** The depth of a region dragged `pixels` down from where it was grabbed. */
export function dragDepth(depthDb: number, pixels: number): number {
  return Math.round(
    Math.min(MAX_DEPTH_DB, Math.max(MIN_DEPTH_DB, depthDb + pixels * DB_PER_PIXEL)),
  );
}

/** What the lane shows of a gesture in progress. */
export interface MusicDraw {
  /** The piece being moved or trimmed, where it is now. */
  span: { id: number; span: Span } | null;
  /** The piece whose fades are being dragged, and the fades now. */
  fades: { id: number; fadeInMs: number; fadeOutMs: number } | null;
  /** The region whose depth is being dragged, and the depth now. */
  depth: { region: SequenceRegion; depthDb: number } | null;
  selectedMusic: number | null;
  selectedRegion: { assetId: number; sourceAtUs: number } | null;
}

/**
 * Draws the lane; returns how many pieces it drew, so a measurement can
 * tell a lane that draws from one that does not (ADR 0029, item 12).
 */
export function drawMusicLane(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  width: number,
  lane: MusicLane,
  row: MusicRow,
  state: MusicDraw,
  colors: Colors,
): number {
  const endMs = timeAt(view, width);
  context.globalAlpha = 0.35;
  context.fillStyle = colors.border;
  context.fillRect(0, lane.top, width, lane.height);
  context.globalAlpha = 1;

  const body = { top: lane.top + ENVELOPE_HEIGHT, height: lane.height - ENVELOPE_HEIGHT };
  const [first, last] = visibleSpan(row.placed, row.reach, view.startMs, endMs);
  let drawn = 0;
  for (let index = first; index < last; index += 1) {
    const original = row.music[index];
    if (original === undefined || original.endMs < view.startMs) continue;
    const moving = state.span !== null && state.span.id === original.id;
    const fading = state.fades !== null && state.fades.id === original.id ? state.fades : null;
    const clip: MusicClip = {
      ...original,
      ...(moving && state.span !== null ? state.span.span : {}),
      ...(fading ?? {}),
    };
    drawPiece(context, view, endMs, clip, body, colors, moving);
    if (state.selectedMusic === clip.id) {
      const x = xAt(view, clip.startMs);
      context.strokeStyle = colors.foreground;
      context.lineWidth = 1.5;
      context.strokeRect(
        x,
        body.top + 0.75,
        Math.max(2, xAt(view, clip.endMs) - x),
        body.height - 1.5,
      );
    }
    drawn += 1;
  }

  // The envelope, over the top of the pieces.
  const [firstRegion, lastRegion] = visibleSpan(
    row.regionsPlaced,
    row.regionReach,
    view.startMs,
    endMs,
  );
  for (let index = firstRegion; index < lastRegion; index += 1) {
    const region = row.regions[index];
    if (region === undefined || region.releaseEndMs < view.startMs) continue;
    const dragged = state.depth !== null && sameRegion(state.depth.region, region);
    const depthDb = dragged && state.depth !== null ? state.depth.depthDb : region.depthDb;
    const selected = state.selectedRegion !== null && sameRegion(state.selectedRegion, region);
    drawRegion(context, view, region, depthDb, lane, colors, selected || dragged);
  }
  return drawn;
}

function drawPiece(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  endMs: number,
  clip: MusicClip,
  body: MusicLane,
  colors: Colors,
  moving: boolean,
): void {
  const x = xAt(view, clip.startMs);
  const right = xAt(view, clip.endMs);
  const width = Math.max(2, right - x);
  const top = body.top + 1;
  const height = body.height - 2;
  context.globalAlpha = moving ? 0.7 : 1;
  context.fillStyle = clip.missing ? colors.muted : colors.success;
  context.fillRect(x, top, width, height);
  // The fades, as ramps cut out of the corners.
  const fadeInX = xAt(view, clip.startMs + clip.fadeInMs);
  const fadeOutX = xAt(view, clip.endMs - clip.fadeOutMs);
  context.fillStyle = colors.surface;
  context.globalAlpha = 0.55;
  context.beginPath();
  if (clip.fadeInMs > 0) {
    context.moveTo(x, top);
    context.lineTo(fadeInX, top);
    context.lineTo(x, top + height);
    context.closePath();
  }
  if (clip.fadeOutMs > 0) {
    context.moveTo(right, top);
    context.lineTo(fadeOutX, top);
    context.lineTo(right, top + height);
    context.closePath();
  }
  context.fill();
  context.globalAlpha = 1;
  if (width >= LABEL_MIN_WIDTH) {
    context.fillStyle = colors.surface;
    context.fillText(clip.name, Math.max(x, 0) + 3, top + 2, width - 6);
  }
  drawBeats(context, view, endMs, clip.beatsMs, body, colors);
  if (width >= HANDLES_MIN_WIDTH) {
    context.fillStyle = colors.foreground;
    for (const handle of [fadeInX, fadeOutX]) {
      context.fillRect(
        Math.round(handle) - HANDLE_PIXELS,
        top,
        HANDLE_PIXELS * 2,
        HANDLE_PIXELS * 2,
      );
    }
  }
}

function drawBeats(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  endMs: number,
  beatsMs: readonly number[],
  body: MusicLane,
  colors: Colors,
): void {
  const [first, second] = beatsMs;
  if (first === undefined || second === undefined) return;
  if ((second - first) / view.msPerPixel < BEAT_MIN_PIXELS) return;
  context.fillStyle = colors.surface;
  const bottom = body.top + body.height - 1;
  for (const beat of beatsMs) {
    if (beat < view.startMs) continue;
    if (beat > endMs) break;
    context.fillRect(Math.round(xAt(view, beat)), bottom - BEAT_TICK_HEIGHT, 1, BEAT_TICK_HEIGHT);
  }
}

/** The ducking envelope of one region, hanging from the top of the lane. */
function drawRegion(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  region: SequenceRegion,
  depthDb: number,
  lane: MusicLane,
  colors: Colors,
  selected: boolean,
): void {
  const x = (ms: number): number => xAt(view, ms);
  const top = lane.top + 1;
  const bottom = top + (Math.max(0, depthDb) / MAX_DEPTH_DB) * (ENVELOPE_HEIGHT - 2);
  context.beginPath();
  context.moveTo(x(region.attackStartMs), top);
  context.lineTo(x(region.speechStartMs), bottom);
  context.lineTo(x(region.speechEndMs), bottom);
  context.lineTo(x(region.releaseEndMs), top);
  context.closePath();
  context.globalAlpha = depthDb <= 0 ? 0.3 : 0.8;
  context.fillStyle = region.adjusted ? colors.warning : colors.success;
  context.fill();
  context.globalAlpha = 1;
  if (selected) {
    context.strokeStyle = colors.foreground;
    context.lineWidth = 1.5;
    context.stroke();
  }
}
