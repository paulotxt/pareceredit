import { Magnet, Maximize2, ZoomIn, ZoomOut } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { removedStretches, type Removed } from "@/features/tracks/timemap";
import type { DuckRegion, MusicClip, OverlayClip, Tracks } from "@/features/tracks/types";
import { fetchWaveform, reportError } from "@/lib/backend";
import { formatDuration } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type {
  AssetView,
  BlockEditView,
  CaptionBlockView,
  EffectView,
  OperationView,
  WaveformWindow,
  WordView,
} from "@/lib/types";
import { playhead } from "@/store/playhead";

import { setSplits, splitsOf, subscribeSplits, useSplits } from "./splits";

import {
  clipEdgeAt,
  clipIndexAt,
  clipsOf,
  cutBeside,
  editedAt,
  editedMap,
  nearestPoint,
  removedWith,
  sourceAt,
  sourceAtSteps,
  trimmedCut,
  trimmedMedia,
  type Clip,
  type CutBeside,
  type EditedMap,
} from "./editedTime";
import {
  ENVELOPE_HEIGHT,
  RULER_HEIGHT,
  dragSpan,
  snapPointer,
  laneAt,
  layoutLanes,
  moveBorder,
  pieceAt,
  reachIndex,
  visibleSpan,
  type Grip,
  type Lane,
  type Placed,
  type Span,
  type SpanLimits,
} from "./lanes";
import {
  EDGE_GRAB_PIXELS,
  MIN_REGION_MS,
  clampView,
  dragEdge,
  edgeAt,
  fitView,
  fitZoom,
  reveal,
  rulerStep,
  scrollBy,
  timeAt,
  visibleRegions,
  xAt,
  zoomAt,
  type Edge,
  type TimelineView,
} from "./timelineModel";
import { TimelineMenu, type MenuItem } from "./TimelineMenu";

const THUMBNAIL_HEIGHT = 40;
/** Zoom step of one wheel notch or one press of + or −. */
const ZOOM_STEP = 1.25;
/** Range of the depth of one ducking region, in dB (ADR 0019, item 8). */
const MIN_DEPTH_DB = 6;
const MAX_DEPTH_DB = 30;
/** Depth change per pixel of vertical drag on the envelope. */
const DB_PER_PIXEL = 0.5;
/** Pieces narrower than this get no name drawn. */
const LABEL_MIN_WIDTH = 48;
/** Beats closer than this are not drawn. */
const BEAT_MIN_PIXELS = 4;
const BEAT_TICK_HEIGHT = 4;
/** How near a point of the magnet pulls a dragged edge onto it (ADR 0024, item 13). */
const SNAP_PIXELS = 8;
/** Clips narrower than this get a tick at the top of the seam, not a line. */
const SEAM_MIN_PIXELS = 3;
/** How long the picture of a trim waits for the new cuts before letting go. */
const PREVIEW_HOLD_MS = 2000;

/** How the timeline lays time out (ADR 0024, item 1). */
export type TimeMode = "edited" | "source";

// What the timeline keeps for the session of the app, across assets and
// remounts (ADR 0024, items 1, 4 and 13).
let sessionMode: TimeMode = "edited";
let sessionMagnet = true;

/**
 * The time along the x axis. In the edited mode it is the output time: the
 * cuts are closed, the kept stretches are clips laid end to end, and the
 * music, overlays and subtitles, which live in output time, need no
 * conversion. In the source mode it is the time of the media, as before.
 */
interface Axis {
  mode: TimeMode;
  map: EditedMap;
  clips: Clip[];
  /** The length of the axis: the edited video, or the whole media. */
  lengthMs: number;
}

function makeAxis(
  mode: TimeMode,
  removed: readonly Removed[],
  durationMs: number,
  splits: readonly number[],
): Axis {
  const map = editedMap(removed, durationMs);
  return {
    mode,
    map,
    clips: clipsOf(map, splits),
    lengthMs: mode === "edited" ? map.editedMs : durationMs,
  };
}

/** Axis time of a source time. */
const fromSource = (axis: Axis, ms: number): number =>
  axis.mode === "edited" ? editedAt(axis.map, ms) : ms;
/** Source time at an axis time; for an `end`, the last kept instant before it. */
const toSourceMs = (axis: Axis, ms: number, end = false): number =>
  axis.mode === "edited" ? sourceAt(axis.map, ms, end) : ms;
/** Axis time of an output time. */
const fromOutput = (axis: Axis, ms: number, end = false): number =>
  axis.mode === "edited" ? ms : sourceAt(axis.map, ms, end);
/** Output time at an axis time. */
const toOutputMs = (axis: Axis, ms: number): number =>
  axis.mode === "edited" ? ms : editedAt(axis.map, ms);

/** A change made on the timeline: one command, sent at the end of the gesture. */
export type TimelineEdit =
  | { kind: "musicSpan"; id: number; span: Span }
  | { kind: "overlaySpan"; id: number; span: Span }
  | { kind: "effectTiming"; id: number; offsetMs: number; trimStartMs: number; lengthMs: number }
  | { kind: "captionBlocks"; blocks: BlockEditView[] }
  | { kind: "duckRegion"; sourceAtUs: number; choice: "depth" | "off"; depthDb: number | null }
  | { kind: "deleteMusic"; id: number }
  | { kind: "deleteOverlay"; id: number }
  | { kind: "deleteEffect"; id: number }
  /** A stretch of the source to cut, in source milliseconds. */
  | { kind: "cut"; startMs: number; endMs: number };

/** What is selected; Delete acts on it. */
type Selection =
  | { lane: "music" | "overlay" | "effect"; id: number }
  | { lane: "caption"; key: number }
  | { lane: "duck"; sourceAtUs: number }
  /** A clip of the edited mode, by its stretch of the source. */
  | { lane: "clip"; sourceStart: number; sourceEnd: number }
  /** A stretch marked for a cut, in source milliseconds. */
  | { lane: "range"; startMs: number; endMs: number };

interface Colors {
  surface: string;
  border: string;
  foreground: string;
  muted: string;
  accent: string;
  success: string;
  warning: string;
  danger: string;
}

function readColors(element: Element): Colors {
  const style = getComputedStyle(element);
  const color = (name: string, fallback: string): string =>
    style.getPropertyValue(`--color-${name}`).trim() || fallback;
  return {
    surface: color("surface", "#16181c"),
    border: color("border", "#2a2e35"),
    foreground: color("foreground", "#e7e9ee"),
    muted: color("muted", "#8b919c"),
    accent: color("accent", "#adadfb"),
    success: color("success", "#71dd8c"),
    warning: color("warning", "#ffb55b"),
    danger: color("danger", "#ff4747"),
  };
}

/** Pieces of one lane placed on the source timeline, sorted by start. */
interface Row<T> {
  placed: Placed[];
  reach: Float64Array;
  items: T[];
}

function row<T>(items: T[], place: (item: T) => Placed): Row<T> {
  const pairs = items
    .map((item) => ({ item, placed: place(item) }))
    .sort((a, b) => a.placed.startMs - b.placed.startMs);
  const placed = pairs.map((pair) => pair.placed);
  return { placed, reach: reachIndex(placed), items: pairs.map((pair) => pair.item) };
}

/** What the tracks show, placed once when the data changes, not on every frame. */
interface Layout {
  axis: Axis;
  music: Row<MusicClip>;
  /** By layer. */
  overlays: Map<number, Row<OverlayClip>>;
  regions: Row<DuckRegion>;
  effects: Row<EffectView>;
  captions: Row<CaptionBlockView>;
  layers: number;
  /** The beats of all the music, sorted, in output time. */
  beats: number[];
}

function placeAll(
  mode: TimeMode,
  durationMs: number,
  splits: readonly number[],
  operations: OperationView[],
  effects: EffectView[],
  tracks: Tracks | null,
  captions: CaptionBlockView[],
): Layout {
  const axis = makeAxis(mode, removedStretches(operations), durationMs, splits);
  // Output time on the axis: as it is in the edited mode; on the source, a
  // piece across a cut is drawn over the cut, which is shaded.
  const span = (startMs: number, endMs: number, id: number): Placed => ({
    id,
    startMs: fromOutput(axis, startMs),
    endMs: fromOutput(axis, endMs, true),
  });
  const byLayer = new Map<number, OverlayClip[]>();
  for (const clip of tracks?.overlays ?? []) {
    byLayer.set(clip.layer, [...(byLayer.get(clip.layer) ?? []), clip]);
  }
  const overlays = new Map<number, Row<OverlayClip>>();
  for (const [layer, clips] of byLayer) {
    overlays.set(
      layer,
      row(clips, (clip) => span(clip.startMs, clip.endMs, clip.id)),
    );
  }
  return {
    axis,
    music: row(tracks?.music ?? [], (clip) => span(clip.startMs, clip.endMs, clip.id)),
    overlays,
    regions: row(tracks?.regions ?? [], (region) =>
      span(region.attackStartMs, region.releaseEndMs, region.sourceAtUs),
    ),
    // A sound starts at its place in the source and plays for its length.
    effects: row(effects, (effect) => {
      const startMs = fromSource(axis, effect.sourceMs);
      return { id: effect.id, startMs, endMs: startMs + effect.lengthMs };
    }),
    captions: row(captions, (block) => span(block.startMs, block.endMs, block.key)),
    layers: Math.max(0, ...(tracks?.overlays ?? []).map((clip) => clip.layer + 1)),
    beats: (tracks?.music ?? []).flatMap((clip) => clip.beatsMs).sort((a, b) => a - b),
  };
}

/** A gesture in progress. */
type Drag =
  | { kind: "cutEdge"; id: number; edge: Edge; startMs: number; endMs: number }
  | {
      kind: "piece";
      lane: "music" | "overlay" | "effect";
      id: number;
      grip: Grip;
      grabMs: number;
      original: Span;
      limits: SpanLimits;
      span: Span;
      moved: boolean;
      /** Where the magnet pulls, in output time. */
      points: number[];
    }
  | { kind: "border"; left: CaptionBlockView; right: CaptionBlockView; pointerMs: number }
  | { kind: "depth"; region: DuckRegion; startY: number; depthDb: number }
  /** A stretch being marked, in axis time. */
  | { kind: "range"; anchorMs: number; startMs: number; endMs: number; points: number[] }
  | { kind: "trimMedia"; edge: Edge; ms: number }
  /**
   * An edge of a clip of the edited mode being trimmed: the cut beside it
   * changes, or at an end of the media a cut is made (ADR 0024, item 8).
   */
  | {
      kind: "trimClip";
      clip: Clip;
      side: Edge;
      cut: CutBeside | null;
      range: Removed | null;
      points: number[];
    }
  /** The playhead following the pointer, from the ruler or the playhead. */
  | { kind: "scrub" };

/** Everything the drawing loop reads. Kept in a ref: changing it never re-renders. */
interface Scene {
  asset: AssetView;
  operations: OperationView[];
  effects: EffectView[];
  tracks: Tracks | null;
  captions: CaptionBlockView[];
  words: Map<number, WordView>;
  layout: Layout;
  lanes: Lane[];
  view: TimelineView;
  width: number;
  height: number;
  /** Device pixels per CSS pixel of the canvas. */
  ratio: number;
  waveform: WaveformWindow | null;
  sprite: HTMLImageElement | null;
  drag: Drag | null;
  selection: Selection | null;
  dirty: boolean;
  /** Where the playhead was when the view last followed it. */
  lastPlayheadMs: number;
  mode: TimeMode;
  magnet: boolean;
  /** The axis of a trim in progress or just sent, drawn in place of the layout's. */
  preview: Axis | null;
  /** When the preview of a trim already sent is let go even without new cuts. */
  previewUntil: number;
  /** The point the magnet holds a dragged edge on, in axis time. */
  snapMs: number | null;
  /** A seek asked for while scrubbing, sent at the next frame (source ms). */
  pendingSeekMs: number | null;
  /** Tells the track headers where the lanes are. */
  onLanes: (lanes: Lane[]) => void;
}

/** The axis drawn now: a trim in progress, or the layout's. */
const axisOf = (scene: Scene): Axis => scene.preview ?? scene.layout.axis;

/** Places everything again: new data, another mode, a split. */
function relayout(scene: Scene): void {
  // A view that showed the whole video still does when the length changes:
  // an edit, or its undo, never leaves the view zoomed in on a part of it
  // (ADR 0024, item 1), where following the playhead would then scroll it.
  const whole =
    scene.view.startMs <= 0 &&
    scene.view.msPerPixel >= fitZoom(scene.layout.axis.lengthMs, scene.width);
  scene.layout = placeAll(
    scene.mode,
    scene.asset.durationMs,
    splitsOf(scene.asset.id),
    scene.operations,
    scene.effects,
    scene.tracks,
    scene.captions,
  );
  scene.lanes = layoutLanes(scene.height, scene.layout.layers);
  scene.view = whole
    ? fitView(scene.layout.axis.lengthMs, scene.width)
    : clampView(scene.view, scene.layout.axis.lengthMs, scene.width);
  scene.onLanes(scene.lanes);
  scene.dirty = true;
}

/**
 * Where the magnet pulls (ADR 0024, item 13): the edges of the clips, the
 * playhead, the edges of the pieces of every lane but the one dragged
 * (`skip`: its row and id) and, unless a piece of music is being dragged,
 * the beats. Sorted, in axis or output time.
 */
function snapPoints(
  scene: Scene,
  unit: "axis" | "output",
  beats: boolean,
  skip: { placed: Placed[]; id: number } | null = null,
): number[] {
  const { axis } = scene.layout;
  const points: number[] = [];
  if (axis.mode === "edited") {
    for (const clip of axis.clips) points.push(clip.editedStart, clip.editedEnd);
  }
  points.push(fromSource(axis, playhead.seconds * 1000));
  const rows = [
    scene.layout.music,
    ...scene.layout.overlays.values(),
    scene.layout.effects,
    scene.layout.captions,
  ];
  for (const rowOf of rows) {
    for (const placed of rowOf.placed) {
      if (rowOf.placed === skip?.placed && placed.id === skip.id) continue;
      points.push(placed.startMs, placed.endMs);
    }
  }
  const inUnit =
    unit === "output" && axis.mode === "source" ? points.map((ms) => toOutputMs(axis, ms)) : points;
  if (beats) {
    for (const beat of scene.layout.beats) {
      inUnit.push(unit === "axis" ? fromOutput(axis, beat) : beat);
    }
  }
  return inUnit.sort((a, b) => a - b);
}

function laneOf(scene: Scene, kind: Lane["kind"], layer = 0): Lane | undefined {
  return scene.lanes.find((lane) => lane.kind === kind && lane.layer === layer);
}

function drawVideoLane(
  context: CanvasRenderingContext2D,
  scene: Scene,
  colors: Colors,
  lane: Lane,
  endX: number,
): void {
  const { view, asset } = scene;
  const axis = axisOf(scene);
  let top = lane.top;
  const bottom = lane.top + lane.height;
  // Thumbnails: one tile per slot, picked by the time at the middle of the slot.
  const sprite = asset.sprite;
  // An image that failed to load is "complete" too, and drawing it throws.
  const image = scene.sprite;
  const thumbnails = Math.min(THUMBNAIL_HEIGHT, lane.height / 2);
  if (sprite !== null && image !== null && image.complete && image.naturalWidth > 0) {
    const tileWidth = Math.max(1, Math.round((sprite.tileWidth * thumbnails) / sprite.tileHeight));
    for (let x = 0; x < endX; x += tileWidth) {
      const ms = toSourceMs(axis, timeAt(view, x + tileWidth / 2));
      const index = Math.min(sprite.count - 1, Math.max(0, Math.floor(ms / sprite.intervalMs)));
      context.drawImage(
        image,
        (index % sprite.columns) * sprite.tileWidth,
        Math.floor(index / sprite.columns) * sprite.tileHeight,
        sprite.tileWidth,
        sprite.tileHeight,
        x,
        top,
        Math.min(tileWidth, endX - x),
        thumbnails,
      );
    }
    top += thumbnails;
  }

  // Waveform: one bar per device pixel, from the lowest to the highest peak
  // that falls in it. The bars are placed in device pixels, on the pixel
  // grid: on a display scaled to 125% or 150%, lines placed in CSS pixels
  // fall between pixels and have to be smoothed one by one, which cost half
  // of the frame rate when it was measured.
  const waveHeight = bottom - top;
  const waveform = scene.waveform;
  if (waveform !== null && waveform.peaks.length > 0 && waveHeight > 4) {
    const { ratio } = scene;
    const pairsPerMs = waveform.peaksPerKilosecond / 1_000_000;
    const pairs = waveform.peaks.length / 2;
    const topPx = Math.round(top * ratio);
    const heightPx = Math.round(waveHeight * ratio);
    const middlePx = topPx + heightPx / 2;
    const scale = heightPx / 2 / 32768;
    const columns = Math.round(endX * ratio);
    // In the edited mode the source time of every column comes from one walk
    // along the cuts; a column covers its own width of source from there.
    const step = view.msPerPixel / ratio;
    const starts =
      axis.mode === "edited" ? sourceAtSteps(axis.map, view.startMs, step, columns) : null;
    context.save();
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.fillStyle = colors.accent;
    for (let column = 0; column < columns; column += 1) {
      const fromMs = starts === null ? timeAt(view, column / ratio) : (starts[column] ?? 0);
      const toMs = starts === null ? timeAt(view, (column + 1) / ratio) : fromMs + step;
      const from = Math.floor((fromMs - waveform.startMs) * pairsPerMs);
      const to = Math.max(from + 1, Math.ceil((toMs - waveform.startMs) * pairsPerMs));
      if (to <= 0 || from >= pairs) continue;
      let low = 0;
      let high = 0;
      for (let pair = Math.max(0, from); pair < Math.min(pairs, to); pair += 1) {
        low = Math.min(low, waveform.peaks[pair * 2] ?? 0);
        high = Math.max(high, waveform.peaks[pair * 2 + 1] ?? 0);
      }
      const barTop = Math.round(middlePx - high * scale);
      const barBottom = Math.round(middlePx - low * scale) + 1;
      context.fillRect(column, barTop, 1, barBottom - barTop);
    }
    context.restore();
  }
}

/**
 * The seams of the edited mode: a line where a cut was closed, a fainter
 * one at a split; a tick at the top when the clips are too narrow for
 * lines. The selected clip is outlined.
 */
function drawSeams(
  context: CanvasRenderingContext2D,
  scene: Scene,
  colors: Colors,
  lane: Lane,
): void {
  const axis = axisOf(scene);
  if (axis.mode !== "edited") return;
  const { view, width, selection } = scene;
  const viewEnd = timeAt(view, width);
  const first = Math.max(0, clipIndexAt(axis.clips, view.startMs));
  for (let index = first; index < axis.clips.length; index += 1) {
    const clip = axis.clips[index];
    if (clip === undefined || clip.editedStart > viewEnd) break;
    if (clip.before === "media") continue;
    const x = Math.round(xAt(view, clip.editedStart));
    const wide = xAt(view, clip.editedEnd) - x >= SEAM_MIN_PIXELS;
    context.fillStyle = clip.before === "cut" ? colors.danger : colors.foreground;
    context.globalAlpha = clip.before === "cut" ? 0.9 : 0.6;
    context.fillRect(x - 1, lane.top, 2, wide ? lane.height : 4);
  }
  context.globalAlpha = 1;
  if (selection?.lane === "clip") {
    const clip = axis.clips[clipIndexAt(axis.clips, fromSource(axis, selection.sourceStart))];
    if (clip !== undefined && clip.sourceStart === selection.sourceStart) {
      const x = xAt(view, clip.editedStart);
      context.strokeStyle = colors.foreground;
      context.lineWidth = 2;
      context.strokeRect(x + 1, lane.top + 1, xAt(view, clip.editedEnd) - x - 2, lane.height - 2);
    }
  }
}

/** A piece of a lane: a filled box, its name when there is room. */
function drawPiece(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  placed: { startMs: number; endMs: number },
  top: number,
  height: number,
  fill: string,
  label: string | null,
  colors: Colors,
): void {
  const x = xAt(view, placed.startMs);
  const width = Math.max(2, xAt(view, placed.endMs) - x);
  context.fillStyle = fill;
  context.fillRect(x, top + 1, width, height - 2);
  if (label !== null && width >= LABEL_MIN_WIDTH) {
    context.fillStyle = colors.surface;
    context.fillText(label, Math.max(x, 0) + 3, top + 3, width - 6);
  }
}

/**
 * The beats of a piece of music, as ticks along the bottom of its box;
 * none when they would be closer than a few pixels.
 */
function drawBeats(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  axis: Axis,
  beatsMs: readonly number[],
  lane: { top: number; height: number },
  width: number,
  colors: Colors,
): void {
  const [first, second] = beatsMs;
  if (first === undefined || second === undefined) return;
  if ((second - first) / view.msPerPixel < BEAT_MIN_PIXELS) return;
  const endMs = timeAt(view, width);
  context.fillStyle = colors.surface;
  const bottom = lane.top + lane.height - 1;
  for (const beat of beatsMs) {
    const at = fromOutput(axis, beat);
    if (at < view.startMs) continue;
    if (at > endMs) break;
    context.fillRect(Math.round(xAt(view, at)), bottom - BEAT_TICK_HEIGHT, 1, BEAT_TICK_HEIGHT);
  }
}

function drawRow<T>(
  scene: Scene,
  rowOf: Row<T>,
  skipId: number | null,
  each: (item: T, placed: Placed) => void,
): void {
  const { view, width } = scene;
  const [first, last] = visibleSpan(rowOf.placed, rowOf.reach, view.startMs, timeAt(view, width));
  for (let index = first; index < last; index += 1) {
    const placed = rowOf.placed[index];
    const item = rowOf.items[index];
    if (placed === undefined || item === undefined || placed.endMs < view.startMs) continue;
    if (placed.id === skipId) continue;
    each(item, placed);
  }
}

function outlined(
  context: CanvasRenderingContext2D,
  view: TimelineView,
  placed: Placed,
  lane: Lane,
  colors: Colors,
): void {
  const x = xAt(view, placed.startMs);
  context.strokeStyle = colors.foreground;
  context.lineWidth = 1.5;
  context.strokeRect(
    x,
    lane.top + 0.75,
    Math.max(2, xAt(view, placed.endMs) - x),
    lane.height - 1.5,
  );
}

/** The ducking envelope of one region, hanging from the top of the music lane. */
function drawRegion(
  context: CanvasRenderingContext2D,
  scene: Scene,
  region: DuckRegion,
  depthDb: number,
  lane: Lane,
  colors: Colors,
  selected: boolean,
): void {
  const { view } = scene;
  const axis = axisOf(scene);
  const x = (outputMs: number): number => xAt(view, fromOutput(axis, outputMs));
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

function draw(context: CanvasRenderingContext2D, scene: Scene, colors: Colors): void {
  const { view, width, height, layout, drag, selection } = scene;
  const axis = axisOf(scene);
  context.clearRect(0, 0, width, height);
  context.fillStyle = colors.surface;
  context.fillRect(0, 0, width, height);
  const endX = Math.min(width, xAt(view, axis.lengthMs));
  const viewEnd = timeAt(view, width);
  context.font = '10px "JetBrains Mono Variable", ui-monospace, monospace';
  context.textBaseline = "top";

  // Ruler.
  const step = rulerStep(view.msPerPixel);
  context.fillStyle = colors.muted;
  context.strokeStyle = colors.border;
  context.lineWidth = 1;
  context.beginPath();
  for (
    let mark = Math.ceil(view.startMs / step) * step;
    mark <= Math.min(axis.lengthMs, viewEnd);
    mark += step
  ) {
    const x = Math.round(xAt(view, mark)) + 0.5;
    context.moveTo(x, 0);
    context.lineTo(x, 18);
    context.fillText(formatDuration(mark * 1000), x + 3, 3);
  }
  context.stroke();

  const video = laneOf(scene, "video");
  if (video !== undefined) drawVideoLane(context, scene, colors, video, endX);

  // Lane backgrounds and separators.
  for (const lane of scene.lanes) {
    if (lane.kind === "video") continue;
    context.globalAlpha = 0.35;
    context.fillStyle = colors.border;
    context.fillRect(0, lane.top, endX, lane.height);
    context.globalAlpha = 1;
    context.fillStyle = colors.surface;
    context.fillRect(0, lane.top, width, 1);
  }

  // Overlays, one lane per layer.
  const dragged = drag?.kind === "piece" ? drag : null;
  for (const lane of scene.lanes) {
    if (lane.kind !== "overlay") continue;
    const overlays = layout.overlays.get(lane.layer);
    if (overlays === undefined) continue;
    const skip = dragged?.lane === "overlay" ? dragged.id : null;
    drawRow(scene, overlays, skip, (clip, placed) => {
      drawPiece(
        context,
        view,
        placed,
        lane.top,
        lane.height,
        clip.missing ? colors.muted : colors.accent,
        clip.name,
        colors,
      );
      if (selection?.lane === "overlay" && selection.id === clip.id) {
        outlined(context, view, placed, lane, colors);
      }
    });
  }

  // Music, with the ducking envelope along its top.
  const music = laneOf(scene, "music");
  if (music !== undefined) {
    const skip = dragged?.lane === "music" ? dragged.id : null;
    const clipsLane = {
      ...music,
      top: music.top + ENVELOPE_HEIGHT,
      height: music.height - ENVELOPE_HEIGHT,
    };
    drawRow(scene, layout.music, skip, (clip, placed) => {
      drawPiece(
        context,
        view,
        placed,
        clipsLane.top,
        clipsLane.height,
        clip.missing ? colors.muted : colors.success,
        clip.name,
        colors,
      );
      drawBeats(context, view, axis, clip.beatsMs, clipsLane, scene.width, colors);
      if (selection?.lane === "music" && selection.id === clip.id) {
        outlined(context, view, placed, clipsLane, colors);
      }
    });
    const depthDrag = drag?.kind === "depth" ? drag : null;
    drawRow(scene, layout.regions, null, (region) => {
      const depth =
        depthDrag?.region.sourceAtUs === region.sourceAtUs ? depthDrag.depthDb : region.depthDb;
      const selected = selection?.lane === "duck" && selection.sourceAtUs === region.sourceAtUs;
      drawRegion(context, scene, region, depth, music, colors, selected);
    });
  }

  // Sound effects, as long as their sound. Applied ones are green,
  // suggestions amber, the disabled and the missing grey.
  const effects = laneOf(scene, "effects");
  if (effects !== undefined) {
    const skip = dragged?.lane === "effect" ? dragged.id : null;
    drawRow(scene, layout.effects, skip, (effect, placed) => {
      const x = xAt(view, placed.startMs);
      const markWidth = Math.max(3, xAt(view, placed.endMs) - x);
      context.fillStyle =
        !effect.enabled || effect.missing
          ? colors.muted
          : effect.state === "accepted"
            ? colors.success
            : colors.warning;
      context.fillRect(x, effects.top + 2, markWidth, effects.height - 4);
      if (selection?.lane === "effect" && selection.id === effect.id) {
        outlined(context, view, placed, effects, colors);
      }
    });
  }

  // Subtitle blocks; a hidden one is only outlined.
  const captions = laneOf(scene, "captions");
  if (captions !== undefined) {
    drawRow(scene, layout.captions, null, (block, placed) => {
      const text = block.lines[0]?.map((word) => word.text).join(" ") ?? "";
      if (block.hidden) {
        const x = xAt(view, placed.startMs);
        context.strokeStyle = colors.muted;
        context.lineWidth = 1;
        context.strokeRect(
          x + 0.5,
          captions.top + 2.5,
          Math.max(2, xAt(view, placed.endMs) - x - 1),
          captions.height - 5,
        );
      } else {
        drawPiece(
          context,
          view,
          placed,
          captions.top + 1,
          captions.height - 2,
          colors.foreground,
          text,
          colors,
        );
      }
      if (selection?.lane === "caption" && selection.key === block.key) {
        outlined(context, view, placed, captions, colors);
      }
    });
  }

  // The piece being dragged, where it would go.
  if (dragged !== null) {
    const lane =
      dragged.lane === "music"
        ? music
        : dragged.lane === "effect"
          ? effects
          : scene.lanes.find(
              (candidate) =>
                candidate.kind === "overlay" &&
                candidate.layer ===
                  (scene.tracks?.overlays.find((clip) => clip.id === dragged.id)?.layer ?? -1),
            );
    if (lane !== undefined) {
      const placed: Placed = {
        id: dragged.id,
        startMs: fromOutput(axis, dragged.span.startMs),
        endMs: fromOutput(axis, dragged.span.endMs, true),
      };
      const top = dragged.lane === "music" ? lane.top + ENVELOPE_HEIGHT : lane.top;
      const laneHeight = dragged.lane === "music" ? lane.height - ENVELOPE_HEIGHT : lane.height;
      drawPiece(context, view, placed, top, laneHeight, colors.foreground, null, colors);
    }
  }

  // Cuts and gains over the video lane.
  if (video !== undefined) {
    const regionTop = video.top;
    const regionHeight = video.height;
    for (const operation of visibleOperations(scene, axis)) {
      // In the edited mode the accepted cuts are closed: the seams show them.
      if (axis.mode === "edited" && hidden(operation)) continue;
      const shown = drag?.kind === "cutEdge" && drag.id === operation.id ? drag : operation;
      const x = xAt(view, fromSource(axis, shown.startMs));
      // The real width, even under a pixel: zoomed out, thousands of cuts
      // then shade the timeline by how much they remove instead of hiding it.
      const regionWidth = xAt(view, fromSource(axis, shown.endMs)) - x;
      const color =
        operation.kind === "gain"
          ? colors.muted
          : operation.state === "accepted"
            ? colors.danger
            : operation.state === "suggested"
              ? colors.warning
              : colors.border;
      context.globalAlpha = operation.state === "rejected" ? 0.25 : 0.35;
      context.fillStyle = color;
      context.fillRect(x, regionTop, regionWidth, regionHeight);
      context.globalAlpha = 1;
      // Edges are drawn only when there is room to tell them apart.
      if (operation.kind === "cut" && operation.state !== "rejected" && regionWidth >= 8) {
        context.fillRect(x, regionTop, 1.5, regionHeight);
        context.fillRect(x + regionWidth - 1.5, regionTop, 1.5, regionHeight);
      }
    }
    drawSeams(context, scene, colors, video);
    // A stretch selected for a cut, or the start or end being trimmed.
    const range =
      drag?.kind === "range"
        ? drag
        : drag?.kind === "trimMedia"
          ? drag.edge === "start"
            ? { startMs: 0, endMs: drag.ms }
            : { startMs: drag.ms, endMs: scene.asset.durationMs }
          : selection?.lane === "range"
            ? {
                startMs: fromSource(axis, selection.startMs),
                endMs: fromSource(axis, selection.endMs),
              }
            : null;
    if (range !== null) {
      const x = xAt(view, range.startMs);
      context.globalAlpha = 0.3;
      context.fillStyle = colors.foreground;
      context.fillRect(x, video.top, xAt(view, range.endMs) - x, video.height);
      context.globalAlpha = 1;
    }
  }

  // The border of two subtitle blocks being moved.
  if (drag?.kind === "border" && captions !== undefined) {
    context.fillStyle = colors.warning;
    context.fillRect(xAt(view, drag.pointerMs) - 1, captions.top, 2, captions.height);
  }

  // Where the magnet holds the dragged edge.
  if (scene.snapMs !== null) {
    context.fillStyle = colors.accent;
    context.fillRect(Math.round(xAt(view, scene.snapMs)), 0, 1, height);
  }

  // Playhead, with a head on the ruler to grab.
  const playheadX = Math.round(xAt(view, fromSource(axis, playhead.seconds * 1000)));
  if (playheadX >= 0 && playheadX <= width) {
    context.fillStyle = colors.foreground;
    context.fillRect(playheadX, 0, 1.5, height);
    context.beginPath();
    context.moveTo(playheadX - 4, 0);
    context.lineTo(playheadX + 5.5, 0);
    context.lineTo(playheadX + 0.75, 6);
    context.closePath();
    context.fill();
  }
}

/** Accepted cuts, closed in the edited mode, and rejected ones, never drawn there. */
const hidden = (operation: OperationView): boolean =>
  operation.state === "rejected" || (operation.kind === "cut" && operation.state === "accepted");

/** The cuts and gains that touch the visible stretch, found in source time. */
function visibleOperations(scene: Scene, axis: Axis): OperationView[] {
  const { view, width } = scene;
  if (axis.mode === "source") return visibleRegions(scene.operations, view, width);
  const startMs = toSourceMs(axis, view.startMs);
  const endMs = toSourceMs(axis, Math.min(axis.lengthMs, timeAt(view, width)), true);
  return visibleRegions(scene.operations, { startMs, msPerPixel: 1 }, endMs - startMs);
}

/** The limits of a piece of music: it never overlaps its neighbours. */
function musicLimits(clips: MusicClip[], clip: MusicClip): SpanLimits {
  let minStartMs = 0;
  let maxEndMs = Number.POSITIVE_INFINITY;
  for (const other of clips) {
    if (other.id === clip.id) continue;
    if (other.endMs <= clip.startMs) minStartMs = Math.max(minStartMs, other.endMs);
    else if (other.startMs >= clip.endMs) maxEndMs = Math.min(maxEndMs, other.startMs);
  }
  return { fileMs: clip.fileMs, minStartMs, maxEndMs };
}

/** The edit of a subtitle block as it is, with its words line by line. */
function blockEdit(block: CaptionBlockView, lines: number[][], hidden: boolean): BlockEditView {
  return { lines, style: block.style, hidden };
}

function wordLines(block: CaptionBlockView): number[][] {
  return block.lines.map((line) => line.map((word) => word.id));
}

/**
 * The timeline of one asset: ruler, the video (thumbnails, waveform, cuts),
 * the overlay layers, the music with its ducking envelope, the effects and
 * the subtitles, on a canvas redrawn in animation frames outside the React
 * render cycle. In the edited mode (ADR 0024) the cuts are closed and the
 * video is a row of clips to split, trim and delete; the source mode shows
 * the whole media with the cuts over it. Click to seek or select; drag the
 * ruler to scrub, a piece to move it, its edge to trim it; Delete removes
 * what is selected; the wheel scrolls and Ctrl + wheel zooms.
 */
export function Timeline({
  asset,
  operations,
  effects = [],
  tracks = null,
  captions = [],
  words = [],
  onSeek,
  onAdjust,
  onEdit = () => undefined,
}: {
  asset: AssetView;
  operations: OperationView[];
  /** The sound effects of the asset, drawn on their own track. */
  effects?: EffectView[];
  tracks?: Tracks | null;
  captions?: CaptionBlockView[];
  /** The transcript: where each word of a subtitle block starts. */
  words?: WordView[];
  onSeek: (seconds: number) => void;
  onAdjust: (operationId: number, startMs: number, endMs: number) => void;
  onEdit?: (edit: TimelineEdit) => void;
}) {
  const { t } = useTranslation();
  const canvas = useRef<HTMLCanvasElement>(null);
  const scene = useRef<Scene | null>(null);
  const [mode, setMode] = useState<TimeMode>(sessionMode);
  const [magnet, setMagnet] = useState(sessionMagnet);
  const [lanes, setLanes] = useState<Lane[]>([]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  // The latest callbacks, without restarting the drawing loop when they change.
  const callbacks = useRef({ onSeek, onAdjust, onEdit });
  useEffect(() => {
    callbacks.current = { onSeek, onAdjust, onEdit };
  }, [onSeek, onAdjust, onEdit]);
  // What the menu and the keys do, set by the drawing loop that owns the scene.
  const actions = useRef<Record<string, () => void>>({});

  // The track headers follow the lanes; a new array of the same lanes is
  // not a change.
  const onLanes = useCallback((next: Lane[]) => {
    setLanes((previous) =>
      previous.length === next.length &&
      previous.every(
        (lane, index) => lane.kind === next[index]?.kind && lane.top === next[index]?.top,
      )
        ? previous
        : next,
    );
  }, []);

  // New data is drawn in the next frame; the view is kept.
  useEffect(() => {
    const state = scene.current;
    if (state === null || state.asset.id !== asset.id) return;
    state.operations = operations;
    state.effects = effects;
    state.tracks = tracks;
    state.captions = captions;
    state.asset = asset;
    // The new cuts take over from the picture of the trim that made them.
    state.preview = null;
    relayout(state);
  }, [asset, operations, effects, tracks, captions]);
  // A split, a join, or the undo of one, wherever it came from (Ctrl+Z is
  // the app's): the clips are laid out again, and a selected clip may be gone.
  useEffect(
    () =>
      subscribeSplits(() => {
        const state = scene.current;
        if (state === null) return;
        if (state.selection?.lane === "clip") state.selection = null;
        relayout(state);
      }),
    [],
  );
  useEffect(() => {
    const state = scene.current;
    if (state !== null) state.words = new Map(words.map((word) => [word.id, word]));
  }, [words]);

  // Another mode shows the whole video if the whole was on screen, and
  // otherwise keeps the zoom and the middle of the view where it was.
  useEffect(() => {
    sessionMode = mode;
    const state = scene.current;
    if (state === null || state.mode === mode) return;
    const before = state.layout.axis;
    const whole = state.view.msPerPixel >= fitZoom(before.lengthMs, state.width);
    const middle = toSourceMs(before, timeAt(state.view, state.width / 2));
    state.mode = mode;
    state.preview = null;
    state.drag = null;
    relayout(state);
    if (whole) {
      state.view = fitView(state.layout.axis.lengthMs, state.width);
      return;
    }
    const at = fromSource(state.layout.axis, middle);
    state.view = clampView(
      { ...state.view, startMs: at - (state.width / 2) * state.view.msPerPixel },
      state.layout.axis.lengthMs,
      state.width,
    );
  }, [mode]);
  useEffect(() => {
    sessionMagnet = magnet;
    if (scene.current !== null) scene.current.magnet = magnet;
  }, [magnet]);

  const change = (update: (view: TimelineView, state: Scene) => TimelineView): void => {
    const state = scene.current;
    if (state === null) return;
    state.view = clampView(update(state.view, state), state.layout.axis.lengthMs, state.width);
    state.dirty = true;
  };
  const zoom = (factor: number): void =>
    change((view, state) =>
      zoomAt(view, factor, state.width / 2, state.layout.axis.lengthMs, state.width),
    );

  useEffect(() => {
    const element = canvas.current;
    if (element === null) return;
    const context = element.getContext("2d");
    const colors = readColors(element);
    const startMode = sessionMode;
    const layout = placeAll(
      startMode,
      asset.durationMs,
      splitsOf(asset.id),
      operations,
      effects,
      tracks,
      captions,
    );
    const state: Scene = {
      asset,
      operations,
      effects,
      tracks,
      captions,
      words: new Map(words.map((word) => [word.id, word])),
      layout,
      lanes: layoutLanes(Math.max(1, element.clientHeight), layout.layers),
      view: fitView(layout.axis.lengthMs, Math.max(1, element.clientWidth)),
      width: Math.max(1, element.clientWidth),
      height: Math.max(1, element.clientHeight),
      ratio: 1,
      waveform: null,
      sprite: null,
      drag: null,
      selection: null,
      dirty: true,
      lastPlayheadMs: -1,
      mode: startMode,
      magnet: sessionMagnet,
      preview: null,
      previewUntil: 0,
      snapMs: null,
      pendingSeekMs: null,
      onLanes,
    };
    scene.current = state;
    if (asset.sprite !== null) {
      const image = new Image();
      image.onload = () => (state.dirty = true);
      image.src = asset.sprite.url;
      state.sprite = image;
    }

    // The backing store follows the size of the element and the pixel density.
    const resize = (): void => {
      const ratio = window.devicePixelRatio || 1;
      state.ratio = ratio;
      state.width = Math.max(1, element.clientWidth);
      state.height = Math.max(1, element.clientHeight);
      element.width = Math.round(state.width * ratio);
      element.height = Math.round(state.height * ratio);
      context?.setTransform(ratio, 0, 0, ratio, 0, 0);
      state.view = clampView(state.view, state.layout.axis.lengthMs, state.width);
      state.lanes = layoutLanes(state.height, state.layout.layers);
      state.onLanes(state.lanes);
      state.dirty = true;
    };
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(resize);
    observer?.observe(element);
    resize();

    // Waveform of the visible stretch of the source, asked again a moment
    // after the view settles. What is on screen keeps being drawn from the
    // last answer.
    let wanted = "";
    let timer = 0;
    let disposed = false;
    // A waveform that cannot be read is reported once, not on every scroll.
    let failed = false;
    const requestWaveform = (): void => {
      if (!state.asset.analysed || failed) return;
      const axis = state.layout.axis;
      const axisEnd = Math.min(axis.lengthMs, timeAt(state.view, state.width));
      const start = toSourceMs(axis, state.view.startMs);
      const end = Math.min(state.asset.durationMs, toSourceMs(axis, axisEnd, true));
      // One pair of peaks per device pixel is what gets drawn; in the edited
      // mode the source behind the pixels is longer by what the cuts remove.
      const columns = Math.round(state.width * state.ratio);
      const stretch = Math.max(1, (end - start) / Math.max(1, axisEnd - state.view.startMs));
      const pixels = Math.min(8192, Math.round(columns * stretch));
      const key = `${Math.round(start)}:${Math.round(end)}:${pixels}`;
      if (key === wanted) return;
      wanted = key;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        fetchWaveform(state.asset.id, start, end, pixels)
          .then((result) => {
            if (disposed) return;
            state.waveform = result;
            state.dirty = true;
          })
          .catch((error: unknown) => {
            if (disposed || failed) return;
            failed = true;
            reportError(error);
          });
      }, 80);
    };

    let frame = 0;
    const tick = (): void => {
      // At most one seek per frame while scrubbing.
      if (state.pendingSeekMs !== null) {
        callbacks.current.onSeek(state.pendingSeekMs / 1000);
        state.pendingSeekMs = null;
      }
      if (state.preview !== null && state.drag === null && performance.now() > state.previewUntil) {
        state.preview = null;
        state.dirty = true;
      }
      const playheadMs = playhead.seconds * 1000;
      // The view follows the playhead when the playhead moves (playing, or
      // after a seek), never when it is the user who moved the view: with
      // the player paused the timeline can be scrolled anywhere.
      if (playheadMs !== state.lastPlayheadMs) {
        state.lastPlayheadMs = playheadMs;
        if (state.drag === null) {
          const axis = state.layout.axis;
          state.view = reveal(state.view, fromSource(axis, playheadMs), axis.lengthMs, state.width);
        }
        state.dirty = true;
      }
      if (state.dirty && context !== null) {
        state.dirty = false;
        draw(context, state, colors);
        requestWaveform();
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);

    const position = (event: MouseEvent): { x: number; y: number } => {
      const box = element.getBoundingClientRect();
      return { x: event.clientX - box.left, y: event.clientY - box.top };
    };
    /**
     * The cuts whose edges can be dragged, on the axis: all but the rejected
     * on the source; the suggestions in the edited mode, where the accepted
     * ones are seams.
     */
    const cuts = (): OperationView[] => {
      const axis = state.layout.axis;
      return visibleOperations(state, axis)
        .filter(
          (operation) =>
            operation.kind === "cut" &&
            operation.state !== "rejected" &&
            !(axis.mode === "edited" && hidden(operation)),
        )
        .map((operation) =>
          axis.mode === "source"
            ? operation
            : {
                ...operation,
                startMs: fromSource(axis, operation.startMs),
                endMs: fromSource(axis, operation.endMs),
              },
        );
    };
    const slack = (): number => EDGE_GRAB_PIXELS * state.view.msPerPixel;
    const clampAxis = (ms: number): number => Math.min(state.layout.axis.lengthMs, Math.max(0, ms));
    /** The output time under `x`. */
    const outputAt = (x: number): number => toOutputMs(state.layout.axis, timeAt(state.view, x));
    const playheadX = (): number =>
      xAt(state.view, fromSource(state.layout.axis, playhead.seconds * 1000));
    /** The source time at an axis time, for a seek. */
    const seekAt = (ms: number): number => toSourceMs(state.layout.axis, clampAxis(ms));
    /** `ms` pulled onto the magnet, unless it is off or Alt is down. */
    const pulled = (ms: number, points: readonly number[], free: boolean): number => {
      const point =
        state.magnet && !free
          ? nearestPoint(points, ms, SNAP_PIXELS * state.view.msPerPixel)
          : null;
      state.snapMs = point;
      return point ?? ms;
    };

    /** What a press at `x`, `y` grabs, as a drag to start; `null` to seek. */
    const grab = (x: number, y: number, shift: boolean): Drag | null => {
      if (y < RULER_HEIGHT) return { kind: "scrub" };
      const lane = laneAt(state.lanes, y);
      const ms = timeAt(state.view, x);
      if (lane === null) return null;
      if (lane.kind === "video") {
        const axis = state.layout.axis;
        // The edited mode: the edge of a clip trims the cut beside it.
        if (axis.mode === "edited") {
          const edge = clipEdgeAt(axis.clips, ms, slack());
          const clip = edge === null ? undefined : axis.clips[edge.index];
          if (edge !== null && clip !== undefined) {
            const cut = cutBeside(state.operations, clip, edge.side);
            const media = (edge.side === "start" ? clip.before : clip.after) === "media";
            if (cut !== null || media) {
              return {
                kind: "trimClip",
                clip,
                side: edge.side,
                cut,
                range: null,
                points: snapPoints(state, "axis", true),
              };
            }
          }
        }
        const edge = edgeAt(cuts(), state.view, x);
        if (edge !== null) {
          const operation = state.operations.find((candidate) => candidate.id === edge.id);
          if (operation === undefined) return null;
          return { kind: "cutEdge", ...edge, startMs: operation.startMs, endMs: operation.endMs };
        }
        if (axis.mode === "source") {
          // The start and the end of the media: trimming them cuts there.
          if (Math.abs(xAt(state.view, 0) - x) <= EDGE_GRAB_PIXELS) {
            return { kind: "trimMedia", edge: "start", ms: 0 };
          }
          if (Math.abs(xAt(state.view, state.asset.durationMs) - x) <= EDGE_GRAB_PIXELS) {
            return { kind: "trimMedia", edge: "end", ms: state.asset.durationMs };
          }
        }
        if (shift) {
          const at = clampAxis(ms);
          return {
            kind: "range",
            anchorMs: at,
            startMs: at,
            endMs: at,
            points: snapPoints(state, "axis", true),
          };
        }
        if (Math.abs(playheadX() - x) <= EDGE_GRAB_PIXELS) return { kind: "scrub" };
        // A press on a clip selects it, and dragging from there scrubs.
        if (axis.mode === "edited") {
          const clip = axis.clips[clipIndexAt(axis.clips, ms)];
          if (clip === undefined) return null;
          state.selection = {
            lane: "clip",
            sourceStart: clip.sourceStart,
            sourceEnd: clip.sourceEnd,
          };
          return { kind: "scrub" };
        }
        return null;
      }
      const tracksNow = state.tracks;
      if (lane.kind === "music" && y < lane.top + ENVELOPE_HEIGHT) {
        const found = pieceAt(state.layout.regions.placed, state.layout.regions.reach, ms, 0);
        const region = found === null ? undefined : state.layout.regions.items[found.index];
        if (region === undefined) return null;
        state.selection = { lane: "duck", sourceAtUs: region.sourceAtUs };
        return { kind: "depth", region, startY: y, depthDb: region.depthDb };
      }
      if (lane.kind === "music" || lane.kind === "overlay") {
        const rowOf =
          lane.kind === "music" ? state.layout.music : state.layout.overlays.get(lane.layer);
        if (rowOf === undefined || tracksNow === null) return null;
        const found = pieceAt(rowOf.placed, rowOf.reach, ms, slack());
        const clip = found === null ? undefined : rowOf.items[found.index];
        if (found === null || clip === undefined) return null;
        const pointer = outputAt(x);
        const original = { startMs: clip.startMs, endMs: clip.endMs, trimMs: clip.trimMs };
        const limits: SpanLimits =
          lane.kind === "music"
            ? musicLimits(tracksNow.music, clip as MusicClip)
            : {
                fileMs: (clip as OverlayClip).image ? null : clip.fileMs,
                minStartMs: 0,
                maxEndMs: Number.POSITIVE_INFINITY,
              };
        const pieceLane = lane.kind === "music" ? "music" : "overlay";
        state.selection = { lane: pieceLane, id: clip.id };
        return {
          kind: "piece",
          lane: pieceLane,
          id: clip.id,
          grip: found.grip,
          grabMs: pointer - clip.startMs,
          original,
          limits,
          span: original,
          moved: false,
          // A piece is not pulled onto where it was, nor music onto its own beats.
          points: snapPoints(state, "output", pieceLane !== "music", {
            placed: rowOf.placed,
            id: clip.id,
          }),
        };
      }
      if (lane.kind === "effects") {
        const rowOf = state.layout.effects;
        const found = pieceAt(rowOf.placed, rowOf.reach, ms, slack());
        const effect = found === null ? undefined : rowOf.items[found.index];
        if (found === null || effect === undefined) return null;
        state.selection = { lane: "effect", id: effect.id };
        const original = {
          startMs: effect.startMs,
          endMs: effect.startMs + effect.lengthMs,
          trimMs: effect.trimStartMs,
        };
        return {
          kind: "piece",
          lane: "effect",
          id: effect.id,
          grip: found.grip,
          grabMs: outputAt(x) - effect.startMs,
          original,
          // A sound is shortened, never stretched past what it plays now.
          limits: {
            fileMs: effect.trimStartMs + effect.lengthMs,
            minStartMs: 0,
            maxEndMs: Number.POSITIVE_INFINITY,
          },
          span: original,
          moved: false,
          points: snapPoints(state, "output", true, { placed: rowOf.placed, id: effect.id }),
        };
      }
      // Subtitles: the border of two touching blocks moves words; a block selects.
      const rowOf = state.layout.captions;
      const found = pieceAt(rowOf.placed, rowOf.reach, ms, slack());
      if (found === null) return null;
      const block = rowOf.items[found.index];
      if (block === undefined) return null;
      const neighbour =
        found.grip === "start"
          ? rowOf.items[found.index - 1]
          : found.grip === "end"
            ? rowOf.items[found.index + 1]
            : undefined;
      const touching = (left: number | undefined, right: number | undefined): boolean =>
        left !== undefined && right !== undefined && Math.abs(left - right) <= slack();
      if (neighbour !== undefined && found.grip === "start") {
        if (touching(rowOf.placed[found.index - 1]?.endMs, rowOf.placed[found.index]?.startMs)) {
          return { kind: "border", left: neighbour, right: block, pointerMs: ms };
        }
      }
      if (neighbour !== undefined && found.grip === "end") {
        if (touching(rowOf.placed[found.index]?.endMs, rowOf.placed[found.index + 1]?.startMs)) {
          return { kind: "border", left: block, right: neighbour, pointerMs: ms };
        }
      }
      state.selection = { lane: "caption", key: block.key };
      state.dirty = true;
      return null;
    };

    // The wheel scrolls and Ctrl + wheel zooms, as the pinch of a touchpad
    // does (ADR 0024, item 11).
    const onWheel = (event: WheelEvent): void => {
      event.preventDefault();
      const length = state.layout.axis.lengthMs;
      if (event.ctrlKey || event.metaKey) {
        state.view = zoomAt(
          state.view,
          event.deltaY > 0 ? ZOOM_STEP : 1 / ZOOM_STEP,
          position(event).x,
          length,
          state.width,
        );
      } else {
        const pixels =
          Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
        state.view = scrollBy(state.view, pixels, length, state.width);
      }
      state.dirty = true;
    };
    const onPointerDown = (event: PointerEvent): void => {
      if (event.button !== 0) return;
      element.focus();
      const { x, y } = position(event);
      const before = state.selection;
      const drag = grab(x, y, event.shiftKey);
      state.dirty = true;
      if (drag === null) {
        // A press on a subtitle block selects it; anywhere else seeks.
        if (state.selection !== before && state.selection?.lane === "caption") return;
        state.selection = null;
        callbacks.current.onSeek(seekAt(timeAt(state.view, x)) / 1000);
        return;
      }
      if (drag.kind === "range") state.selection = null;
      if (drag.kind === "scrub") callbacks.current.onSeek(seekAt(timeAt(state.view, x)) / 1000);
      state.drag = drag;
      element.setPointerCapture(event.pointerId);
    };
    const onPointerMove = (event: PointerEvent): void => {
      const { x, y } = position(event);
      const drag = state.drag;
      if (drag === null) {
        const lane = laneAt(state.lanes, y);
        let cursor = "default";
        const axis = state.layout.axis;
        if (y < RULER_HEIGHT || Math.abs(playheadX() - x) <= EDGE_GRAB_PIXELS) {
          cursor = "col-resize";
        } else if (lane?.kind === "video") {
          const ms = timeAt(state.view, x);
          const onEdge =
            (axis.mode === "edited" && clipEdgeAt(axis.clips, ms, slack()) !== null) ||
            edgeAt(cuts(), state.view, x) !== null;
          cursor = onEdge ? "ew-resize" : axis.mode === "edited" ? "pointer" : "default";
        } else if (lane !== null && lane.kind !== "music") {
          cursor = "pointer";
        } else if (lane?.kind === "music") {
          cursor = y < lane.top + ENVELOPE_HEIGHT ? "ns-resize" : "pointer";
        }
        element.style.cursor = cursor;
        return;
      }
      const ms = timeAt(state.view, x);
      switch (drag.kind) {
        case "cutEdge": {
          const source = toSourceMs(state.layout.axis, clampAxis(ms));
          const moved = dragEdge(drag, drag.edge, source, state.asset.durationMs);
          state.drag = { ...drag, startMs: moved.startMs, endMs: moved.endMs };
          break;
        }
        case "piece": {
          // The edge being moved, or the start or end of a moved piece, is
          // pulled onto the magnet; Alt drags freely.
          const free = !state.magnet || event.altKey;
          const pointer = free
            ? outputAt(x)
            : snapPointer(
                outputAt(x),
                drag.grip,
                drag.grabMs,
                drag.original.endMs - drag.original.startMs,
                drag.points,
                SNAP_PIXELS * state.view.msPerPixel,
              );
          const span = dragSpan(drag.original, drag.grip, pointer, drag.grabMs, drag.limits);
          state.drag = { ...drag, span, moved: true };
          const held = free
            ? null
            : ([span.startMs, span.endMs].find(
                (edge) => nearestPoint(drag.points, edge, 0.5) !== null,
              ) ?? null);
          state.snapMs = held === null ? null : fromOutput(state.layout.axis, held);
          break;
        }
        case "border":
          state.drag = { ...drag, pointerMs: ms };
          break;
        case "depth": {
          const depthDb = Math.round(
            Math.min(
              MAX_DEPTH_DB,
              Math.max(MIN_DEPTH_DB, drag.region.depthDb + (y - drag.startY) * DB_PER_PIXEL),
            ),
          );
          state.drag = { ...drag, depthDb };
          break;
        }
        case "range": {
          const at = pulled(clampAxis(ms), drag.points, event.altKey);
          state.drag = {
            ...drag,
            startMs: Math.min(drag.anchorMs, at),
            endMs: Math.max(drag.anchorMs, at),
          };
          break;
        }
        case "trimMedia":
          state.drag = {
            ...drag,
            ms: Math.round(Math.min(state.asset.durationMs, Math.max(0, ms))),
          };
          break;
        case "trimClip": {
          // The trim is drawn as it would be: the clips after the edge move
          // with it (ADR 0024, item 8).
          const axis = state.layout.axis;
          const at = pulled(ms, drag.points, event.altKey);
          const range =
            drag.cut !== null
              ? trimmedCut(drag.clip, drag.side, drag.cut, at)
              : trimmedMedia(axis.map, axis.clips, drag.side, at);
          state.drag = { ...drag, range };
          state.preview = makeAxis(
            "edited",
            range === null
              ? axis.map.removed
              : removedWith(state.operations, drag.cut?.id ?? null, range),
            state.asset.durationMs,
            splitsOf(state.asset.id),
          );
          break;
        }
        case "scrub":
          state.pendingSeekMs = seekAt(ms);
          break;
      }
      state.dirty = true;
    };
    const onPointerUp = (event: PointerEvent): void => {
      const drag = state.drag;
      if (drag === null) return;
      state.drag = null;
      state.snapMs = null;
      state.dirty = true;
      element.releasePointerCapture(event.pointerId);
      const { onAdjust: adjust, onEdit: edit } = callbacks.current;
      switch (drag.kind) {
        case "cutEdge": {
          const before = state.operations.find((candidate) => candidate.id === drag.id);
          if (
            before !== undefined &&
            (before.startMs !== drag.startMs || before.endMs !== drag.endMs)
          ) {
            adjust(drag.id, drag.startMs, drag.endMs);
          }
          break;
        }
        case "piece": {
          const { span, original } = drag;
          const same =
            span.startMs === original.startMs &&
            span.endMs === original.endMs &&
            span.trimMs === original.trimMs;
          if (!drag.moved || same) break;
          if (drag.lane === "music") edit({ kind: "musicSpan", id: drag.id, span });
          else if (drag.lane === "overlay") edit({ kind: "overlaySpan", id: drag.id, span });
          else {
            const effect = state.effects.find((candidate) => candidate.id === drag.id);
            if (effect === undefined) break;
            edit({
              kind: "effectTiming",
              id: drag.id,
              offsetMs: effect.offsetMs + span.startMs - original.startMs,
              trimStartMs: span.trimMs,
              lengthMs: span.endMs - span.startMs,
            });
          }
          break;
        }
        case "border": {
          const moved = moveBorder(
            wordLines(drag.left),
            wordLines(drag.right),
            (id) => state.words.get(id)?.startMs,
            drag.pointerMs,
          );
          if (moved === null) break;
          edit({
            kind: "captionBlocks",
            blocks: [
              blockEdit(drag.left, moved.left, drag.left.hidden),
              blockEdit(drag.right, moved.right, drag.right.hidden),
            ],
          });
          break;
        }
        case "depth":
          if (drag.depthDb !== drag.region.depthDb) {
            edit({
              kind: "duckRegion",
              sourceAtUs: drag.region.sourceAtUs,
              choice: "depth",
              depthDb: drag.depthDb,
            });
          }
          break;
        case "range": {
          const axis = state.layout.axis;
          if (drag.endMs - drag.startMs >= MIN_REGION_MS) {
            state.selection = {
              lane: "range",
              startMs: Math.round(toSourceMs(axis, drag.startMs)),
              endMs: Math.round(toSourceMs(axis, drag.endMs, true)),
            };
          }
          break;
        }
        case "trimMedia":
          if (drag.edge === "start" && drag.ms > 0)
            edit({ kind: "cut", startMs: 0, endMs: drag.ms });
          if (drag.edge === "end" && drag.ms < state.asset.durationMs) {
            edit({ kind: "cut", startMs: drag.ms, endMs: state.asset.durationMs });
          }
          break;
        case "trimClip": {
          const { range, cut } = drag;
          if (
            range === null ||
            (cut !== null && range.start === cut.start && range.end === cut.end)
          ) {
            state.preview = null;
            break;
          }
          // The picture of the trim stays until the new cuts arrive.
          state.previewUntil = performance.now() + PREVIEW_HOLD_MS;
          if (cut !== null) adjust(cut.id, range.start, range.end);
          else edit({ kind: "cut", startMs: range.start, endMs: range.end });
          break;
        }
        case "scrub":
          state.pendingSeekMs = null;
          callbacks.current.onSeek(seekAt(timeAt(state.view, position(event).x)) / 1000);
          break;
      }
    };

    /** Removes what is selected; `true` when something was. */
    const deleteSelection = (): boolean => {
      const selection = state.selection;
      if (selection === null) return false;
      const edit = callbacks.current.onEdit;
      switch (selection.lane) {
        case "music":
          edit({ kind: "deleteMusic", id: selection.id });
          break;
        case "overlay":
          edit({ kind: "deleteOverlay", id: selection.id });
          break;
        case "effect":
          edit({ kind: "deleteEffect", id: selection.id });
          break;
        case "duck":
          edit({
            kind: "duckRegion",
            sourceAtUs: selection.sourceAtUs,
            choice: "off",
            depthDb: null,
          });
          break;
        case "caption": {
          const block = state.captions.find((candidate) => candidate.key === selection.key);
          if (block !== undefined) {
            edit({ kind: "captionBlocks", blocks: [blockEdit(block, wordLines(block), true)] });
          }
          break;
        }
        // Deleting a clip cuts its stretch of the source; the rest closes
        // up (ADR 0024, item 9).
        case "clip":
          edit({ kind: "cut", startMs: selection.sourceStart, endMs: selection.sourceEnd });
          break;
        case "range":
          edit({
            kind: "cut",
            startMs: Math.round(selection.startMs),
            endMs: Math.round(selection.endMs),
          });
          break;
      }
      state.selection = null;
      state.dirty = true;
      return true;
    };
    /**
     * Splits the clip under the playhead (ADR 0024, item 4). A split too
     * close to a seam or another split changes nothing.
     */
    const split = (): void => {
      if (state.mode !== "edited") return;
      const at = Math.round(playhead.seconds * 1000);
      const splits = [...splitsOf(state.asset.id), at];
      if (clipsOf(state.layout.axis.map, splits).length <= state.layout.axis.clips.length) return;
      state.selection = null;
      setSplits(state.asset.id, splits);
    };
    /** Joins the selected clip to the next one, where a split divides them. */
    const join = (): void => {
      const selection = state.selection;
      if (selection?.lane !== "clip") return;
      const kept = splitsOf(state.asset.id).filter((ms) => Math.abs(ms - selection.sourceEnd) >= 1);
      if (kept.length === splitsOf(state.asset.id).length) return;
      state.selection = null;
      setSplits(state.asset.id, kept);
    };
    actions.current = {
      split,
      join,
      delete: () => void deleteSelection(),
      toggleMode: () => setMode((current) => (current === "edited" ? "source" : "edited")),
    };

    /** Delete removes what is selected; Escape lets it go. */
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        state.selection = null;
        state.dirty = true;
        return;
      }
      if (event.key !== "Delete" && event.key !== "Backspace") return;
      if (state.selection === null) return;
      event.preventDefault();
      event.stopPropagation();
      deleteSelection();
    };

    /** The menu of the right button: what applies where it was opened. */
    const onContextMenu = (event: MouseEvent): void => {
      event.preventDefault();
      element.focus();
      const { x, y } = position(event);
      // What is under the pointer gets selected, as a press would.
      const before = state.selection;
      if (grab(x, y, false) === null && state.selection === before) state.selection = null;
      state.dirty = true;
      const selection = state.selection;
      const items: MenuItem[] = [];
      const deleteKeys = t("shortcuts.keys.deleteItem");
      if (state.mode === "edited") {
        items.push({
          id: "split",
          label: t("timeline.menu.split"),
          keys: t("shortcuts.keys.split"),
        });
      }
      if (selection?.lane === "clip") {
        items.push({ id: "delete", label: t("timeline.menu.deleteClip"), keys: deleteKeys });
        const clip = state.layout.axis.clips.find(
          (candidate) => candidate.sourceStart === selection.sourceStart,
        );
        if (clip?.after === "split") items.push({ id: "join", label: t("timeline.menu.join") });
      } else if (selection?.lane === "range") {
        items.push({ id: "delete", label: t("timeline.menu.cutRange"), keys: deleteKeys });
      } else if (selection !== null) {
        items.push({ id: "delete", label: t("timeline.menu.deleteItem"), keys: deleteKeys });
      }
      items.push({
        id: "toggleMode",
        label: t(state.mode === "edited" ? "timeline.menu.toSource" : "timeline.menu.toEdited"),
      });
      setMenu({ x: event.clientX, y: event.clientY, items });
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    element.addEventListener("pointerdown", onPointerDown);
    element.addEventListener("pointermove", onPointerMove);
    element.addEventListener("pointerup", onPointerUp);
    element.addEventListener("pointercancel", onPointerUp);
    element.addEventListener("keydown", onKeyDown);
    element.addEventListener("contextmenu", onContextMenu);

    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      window.clearTimeout(timer);
      observer?.disconnect();
      element.removeEventListener("wheel", onWheel);
      element.removeEventListener("pointerdown", onPointerDown);
      element.removeEventListener("pointermove", onPointerMove);
      element.removeEventListener("pointerup", onPointerUp);
      element.removeEventListener("pointercancel", onPointerUp);
      element.removeEventListener("keydown", onKeyDown);
      element.removeEventListener("contextmenu", onContextMenu);
      actions.current = {};
      scene.current = null;
    };
    // The scene is rebuilt only for another asset or when its derived files
    // arrive; the data and callbacks are picked up through refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asset.id, asset.sprite?.url, asset.analysed]);

  // + and − zoom, like the buttons; S and Ctrl+B split at the playhead; N
  // turns the magnet on and off. Never while typing.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.altKey || event.metaKey || isTyping(event.target)) return;
      const state = scene.current;
      if (state === null) return;
      const key = event.key.toLowerCase();
      if (event.ctrlKey) {
        if (key !== "b" || event.shiftKey) return;
        actions.current.split?.();
        event.preventDefault();
        return;
      }
      if (key === "s") {
        actions.current.split?.();
        event.preventDefault();
        return;
      }
      if (key === "n") {
        setMagnet((current) => !current);
        event.preventDefault();
        return;
      }
      const factor =
        event.key === "+" || event.key === "=" ? 1 / ZOOM_STEP : event.key === "-" ? ZOOM_STEP : 0;
      if (factor === 0) return;
      state.view = zoomAt(
        state.view,
        factor,
        state.width / 2,
        state.layout.axis.lengthMs,
        state.width,
      );
      state.dirty = true;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const closeMenu = useCallback(() => {
    setMenu(null);
    canvas.current?.focus();
  }, []);

  const accepted = operations.filter(
    (operation) => operation.kind === "cut" && operation.state === "accepted",
  ).length;
  const suggested = operations.filter((operation) => operation.state === "suggested").length;
  const splits = useSplits(asset.id);
  const clips = useMemo(
    () => clipsOf(editedMap(removedStretches(operations), asset.durationMs), splits).length,
    [operations, asset.durationMs, splits],
  );

  return (
    <div className="flex size-full items-stretch gap-2">
      {/* The names of the lanes, beside the lanes the canvas draws. */}
      <div aria-hidden className="relative w-20 shrink-0 select-none text-[10px] text-muted">
        {lanes.map((lane) => (
          <div
            key={`${lane.kind}-${lane.layer}`}
            className="absolute inset-x-0 flex items-center truncate border-t border-border px-1"
            style={{ top: lane.top, height: lane.height }}
          >
            {t(`timeline.lane.${lane.kind}`, { layer: lane.layer + 1 })}
          </div>
        ))}
      </div>
      <canvas
        ref={canvas}
        role="img"
        tabIndex={0}
        aria-label={
          mode === "edited"
            ? t("timeline.canvasEdited", { file: asset.fileName, cuts: accepted, suggested, clips })
            : t("timeline.canvas", { file: asset.fileName, cuts: accepted, suggested })
        }
        aria-description={t("timeline.tracks", {
          music: tracks?.music.length ?? 0,
          overlays: tracks?.overlays.length ?? 0,
          effects: effects.length,
          blocks: captions.length,
        })}
        title={t(mode === "edited" ? "timeline.helpEdited" : "timeline.help")}
        className="min-w-0 flex-1 rounded-sm focus-visible:outline focus-visible:outline-1 focus-visible:outline-accent"
      />
      {/* A fixed width: the label of the mode never changes the width of the canvas. */}
      <div className="flex w-12 shrink-0 flex-col items-center justify-center gap-1">
        <Button
          variant="ghost"
          size="sm"
          className="h-6 w-full px-0 text-[10px]"
          aria-label={t("timeline.sourceMode")}
          aria-pressed={mode === "source"}
          title={t("timeline.sourceModeHint")}
          onClick={() => setMode((current) => (current === "edited" ? "source" : "edited"))}
        >
          {t(mode === "edited" ? "timeline.modeEdited" : "timeline.modeSource")}
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className={`size-6 ${magnet ? "text-accent" : ""}`}
          aria-label={t("timeline.magnet")}
          aria-pressed={magnet}
          title={t("timeline.magnet")}
          onClick={() => setMagnet((current) => !current)}
        >
          <Magnet aria-hidden />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-6"
          aria-label={t("timeline.zoomIn")}
          title={t("timeline.zoomIn")}
          onClick={() => zoom(1 / ZOOM_STEP)}
        >
          <ZoomIn aria-hidden />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-6"
          aria-label={t("timeline.zoomOut")}
          title={t("timeline.zoomOut")}
          onClick={() => zoom(ZOOM_STEP)}
        >
          <ZoomOut aria-hidden />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          className="size-6"
          aria-label={t("timeline.fit")}
          title={t("timeline.fit")}
          onClick={() => change((_, state) => fitView(state.layout.axis.lengthMs, state.width))}
        >
          <Maximize2 aria-hidden />
        </Button>
      </div>
      {menu !== null && (
        <TimelineMenu
          x={menu.x}
          y={menu.y}
          label={t("timeline.menu.label")}
          items={menu.items}
          onPick={(id) => actions.current[id]?.()}
          onClose={closeMenu}
        />
      )}
    </div>
  );
}
