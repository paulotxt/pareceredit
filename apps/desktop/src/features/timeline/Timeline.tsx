import { Maximize2, ZoomIn, ZoomOut } from "lucide-react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { removedStretches, toOutput, toSource, type Removed } from "@/features/tracks/timemap";
import type { DuckRegion, MusicClip, OverlayClip, Tracks } from "@/features/tracks/types";
import { fetchWaveform, reportError } from "@/lib/backend";
import { formatDuration } from "@/lib/format";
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

import {
  ENVELOPE_HEIGHT,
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
  clampView,
  dragEdge,
  edgeAt,
  fitView,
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
/** How near a beat pulls a dragged piece onto it. */
const SNAP_PIXELS = 8;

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
  removed: Removed[];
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
  operations: OperationView[],
  effects: EffectView[],
  tracks: Tracks | null,
  captions: CaptionBlockView[],
): Layout {
  const removed = removedStretches(operations);
  // Output time on the source timeline: a piece across a cut is drawn over
  // the cut, which is shaded.
  const span = (startMs: number, endMs: number, id: number): Placed => ({
    id,
    startMs: toSource(removed, startMs),
    endMs: toSource(removed, endMs, true),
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
    removed,
    music: row(tracks?.music ?? [], (clip) => span(clip.startMs, clip.endMs, clip.id)),
    overlays,
    regions: row(tracks?.regions ?? [], (region) =>
      span(region.attackStartMs, region.releaseEndMs, region.sourceAtUs),
    ),
    effects: row(effects, (effect) => ({
      id: effect.id,
      startMs: effect.sourceMs,
      endMs: effect.sourceMs + effect.lengthMs,
    })),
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
    }
  | { kind: "border"; left: CaptionBlockView; right: CaptionBlockView; pointerMs: number }
  | { kind: "depth"; region: DuckRegion; startY: number; depthDb: number }
  | { kind: "range"; anchorMs: number; startMs: number; endMs: number }
  | { kind: "trimMedia"; edge: Edge; ms: number };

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
      const ms = timeAt(view, x + tileWidth / 2);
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
    context.save();
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.fillStyle = colors.accent;
    for (let column = 0; column < columns; column += 1) {
      const from = Math.floor((timeAt(view, column / ratio) - waveform.startMs) * pairsPerMs);
      const to = Math.max(
        from + 1,
        Math.ceil((timeAt(view, (column + 1) / ratio) - waveform.startMs) * pairsPerMs),
      );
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
  removed: Removed[],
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
    const at = toSource(removed, beat);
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
  const { view, layout } = scene;
  const x = (outputMs: number): number => xAt(view, toSource(layout.removed, outputMs));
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
  const { view, width, height, asset, layout, drag, selection } = scene;
  context.clearRect(0, 0, width, height);
  context.fillStyle = colors.surface;
  context.fillRect(0, 0, width, height);
  const endX = Math.min(width, xAt(view, asset.durationMs));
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
    mark <= Math.min(asset.durationMs, viewEnd);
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
      drawBeats(context, view, layout.removed, clip.beatsMs, clipsLane, scene.width, colors);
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
        startMs: toSource(layout.removed, dragged.span.startMs),
        endMs: toSource(layout.removed, dragged.span.endMs, true),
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
    for (const operation of visibleRegions(scene.operations, view, width)) {
      const shown = drag?.kind === "cutEdge" && drag.id === operation.id ? drag : operation;
      const x = xAt(view, shown.startMs);
      // The real width, even under a pixel: zoomed out, thousands of cuts
      // then shade the timeline by how much they remove instead of hiding it.
      const regionWidth = xAt(view, shown.endMs) - x;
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
    // A stretch selected for a cut, or the start or end being trimmed.
    const range =
      drag?.kind === "range"
        ? drag
        : drag?.kind === "trimMedia"
          ? drag.edge === "start"
            ? { startMs: 0, endMs: drag.ms }
            : { startMs: drag.ms, endMs: asset.durationMs }
          : selection?.lane === "range"
            ? selection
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

  // Playhead.
  const playheadX = Math.round(xAt(view, playhead.seconds * 1000));
  if (playheadX >= 0 && playheadX <= width) {
    context.fillStyle = colors.foreground;
    context.fillRect(playheadX, 0, 1.5, height);
  }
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
 * The timeline of one asset, on the source time the player shows: ruler,
 * the video (thumbnails, waveform, cuts), the overlay layers, the music
 * with its ducking envelope, the effects and the subtitles, on a canvas
 * redrawn in animation frames outside the React render cycle. Click to
 * seek or select; drag a piece to move it, its edge to trim it; Delete
 * removes what is selected; wheel to zoom.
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
  // The latest callbacks, without restarting the drawing loop when they change.
  const callbacks = useRef({ onSeek, onAdjust, onEdit });
  useEffect(() => {
    callbacks.current = { onSeek, onAdjust, onEdit };
  }, [onSeek, onAdjust, onEdit]);

  // New data is drawn in the next frame; the view is kept.
  useEffect(() => {
    const state = scene.current;
    if (state === null || state.asset.id !== asset.id) return;
    state.operations = operations;
    state.effects = effects;
    state.tracks = tracks;
    state.captions = captions;
    state.asset = asset;
    state.layout = placeAll(operations, effects, tracks, captions);
    state.lanes = layoutLanes(state.height, state.layout.layers);
    state.dirty = true;
  }, [asset, operations, effects, tracks, captions]);
  useEffect(() => {
    const state = scene.current;
    if (state !== null) state.words = new Map(words.map((word) => [word.id, word]));
  }, [words]);

  const change = (update: (view: TimelineView, state: Scene) => TimelineView): void => {
    const state = scene.current;
    if (state === null) return;
    state.view = clampView(update(state.view, state), state.asset.durationMs, state.width);
    state.dirty = true;
  };
  const zoom = (factor: number): void =>
    change((view, state) =>
      zoomAt(view, factor, state.width / 2, state.asset.durationMs, state.width),
    );

  useEffect(() => {
    const element = canvas.current;
    if (element === null) return;
    const context = element.getContext("2d");
    const colors = readColors(element);
    const layout = placeAll(operations, effects, tracks, captions);
    const state: Scene = {
      asset,
      operations,
      effects,
      tracks,
      captions,
      words: new Map(words.map((word) => [word.id, word])),
      layout,
      lanes: layoutLanes(Math.max(1, element.clientHeight), layout.layers),
      view: fitView(asset.durationMs, Math.max(1, element.clientWidth)),
      width: Math.max(1, element.clientWidth),
      height: Math.max(1, element.clientHeight),
      ratio: 1,
      waveform: null,
      sprite: null,
      drag: null,
      selection: null,
      dirty: true,
      lastPlayheadMs: -1,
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
      state.view = clampView(state.view, state.asset.durationMs, state.width);
      state.lanes = layoutLanes(state.height, state.layout.layers);
      state.dirty = true;
    };
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(resize);
    observer?.observe(element);
    resize();

    // Waveform of the visible stretch, asked again a moment after the view
    // settles. What is on screen keeps being drawn from the last answer.
    let wanted = "";
    let timer = 0;
    let disposed = false;
    // A waveform that cannot be read is reported once, not on every scroll.
    let failed = false;
    const requestWaveform = (): void => {
      if (!state.asset.analysed || failed) return;
      // One pair of peaks per device pixel is what gets drawn.
      const columns = Math.round(state.width * state.ratio);
      const key = `${Math.round(state.view.startMs)}:${state.view.msPerPixel}:${columns}`;
      if (key === wanted) return;
      wanted = key;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        const start = state.view.startMs;
        const end = Math.min(state.asset.durationMs, timeAt(state.view, state.width));
        fetchWaveform(state.asset.id, start, end, columns)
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
      const playheadMs = playhead.seconds * 1000;
      // The view follows the playhead when the playhead moves (playing, or
      // after a seek), never when it is the user who moved the view: with
      // the player paused the timeline can be scrolled anywhere.
      if (playheadMs !== state.lastPlayheadMs) {
        state.lastPlayheadMs = playheadMs;
        if (state.drag === null) {
          state.view = reveal(state.view, playheadMs, state.asset.durationMs, state.width);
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
    const cuts = (): OperationView[] =>
      visibleRegions(state.operations, state.view, state.width).filter(
        (operation) => operation.kind === "cut" && operation.state !== "rejected",
      );
    const slack = (): number => EDGE_GRAB_PIXELS * state.view.msPerPixel;
    /** The output time under `x`. */
    const outputAt = (x: number): number => toOutput(state.layout.removed, timeAt(state.view, x));

    /** What a press at `x`, `y` grabs, as a drag to start; `null` to seek. */
    const grab = (x: number, y: number, shift: boolean): Drag | null => {
      const lane = laneAt(state.lanes, y);
      const ms = timeAt(state.view, x);
      if (lane === null) return null;
      if (lane.kind === "video") {
        const edge = edgeAt(cuts(), state.view, x);
        if (edge !== null) {
          const operation = state.operations.find((candidate) => candidate.id === edge.id);
          if (operation === undefined) return null;
          return { kind: "cutEdge", ...edge, startMs: operation.startMs, endMs: operation.endMs };
        }
        // The start and the end of the media: trimming them cuts there.
        if (Math.abs(xAt(state.view, 0) - x) <= EDGE_GRAB_PIXELS) {
          return { kind: "trimMedia", edge: "start", ms: 0 };
        }
        if (Math.abs(xAt(state.view, state.asset.durationMs) - x) <= EDGE_GRAB_PIXELS) {
          return { kind: "trimMedia", edge: "end", ms: state.asset.durationMs };
        }
        if (shift) return { kind: "range", anchorMs: ms, startMs: ms, endMs: ms };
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

    const onWheel = (event: WheelEvent): void => {
      event.preventDefault();
      if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
        const pixels = event.deltaX !== 0 ? event.deltaX : event.deltaY;
        state.view = scrollBy(state.view, pixels, state.asset.durationMs, state.width);
      } else {
        state.view = zoomAt(
          state.view,
          event.deltaY > 0 ? ZOOM_STEP : 1 / ZOOM_STEP,
          position(event).x,
          state.asset.durationMs,
          state.width,
        );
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
        callbacks.current.onSeek(Math.max(0, timeAt(state.view, x)) / 1000);
        return;
      }
      if (drag.kind === "range") state.selection = null;
      state.drag = drag;
      element.setPointerCapture(event.pointerId);
    };
    const onPointerMove = (event: PointerEvent): void => {
      const { x, y } = position(event);
      const drag = state.drag;
      if (drag === null) {
        const lane = laneAt(state.lanes, y);
        let cursor = "default";
        if (lane?.kind === "video") {
          cursor = edgeAt(cuts(), state.view, x) === null ? "default" : "ew-resize";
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
          const moved = dragEdge(drag, drag.edge, ms, state.asset.durationMs);
          state.drag = { ...drag, startMs: moved.startMs, endMs: moved.endMs };
          break;
        }
        case "piece": {
          // Overlays and effects are pulled onto the beats of the music;
          // Alt drags freely.
          const pointer =
            drag.lane === "music" || event.altKey
              ? outputAt(x)
              : snapPointer(
                  outputAt(x),
                  drag.grip,
                  drag.grabMs,
                  drag.original.endMs - drag.original.startMs,
                  state.layout.beats,
                  SNAP_PIXELS * state.view.msPerPixel,
                );
          const span = dragSpan(drag.original, drag.grip, pointer, drag.grabMs, drag.limits);
          state.drag = { ...drag, span, moved: true };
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
          const at = Math.min(state.asset.durationMs, Math.max(0, ms));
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
      }
      state.dirty = true;
    };
    const onPointerUp = (event: PointerEvent): void => {
      const drag = state.drag;
      if (drag === null) return;
      state.drag = null;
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
        case "range":
          if (drag.endMs - drag.startMs >= 40) {
            state.selection = { lane: "range", startMs: drag.startMs, endMs: drag.endMs };
          }
          break;
        case "trimMedia":
          if (drag.edge === "start" && drag.ms > 0)
            edit({ kind: "cut", startMs: 0, endMs: drag.ms });
          if (drag.edge === "end" && drag.ms < state.asset.durationMs) {
            edit({ kind: "cut", startMs: drag.ms, endMs: state.asset.durationMs });
          }
          break;
      }
    };
    /** Delete removes what is selected; Escape lets it go. */
    const onKeyDown = (event: KeyboardEvent): void => {
      const selection = state.selection;
      if (event.key === "Escape") {
        state.selection = null;
        state.dirty = true;
        return;
      }
      if ((event.key !== "Delete" && event.key !== "Backspace") || selection === null) return;
      event.preventDefault();
      event.stopPropagation();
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
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    element.addEventListener("pointerdown", onPointerDown);
    element.addEventListener("pointermove", onPointerMove);
    element.addEventListener("pointerup", onPointerUp);
    element.addEventListener("pointercancel", onPointerUp);
    element.addEventListener("keydown", onKeyDown);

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
      scene.current = null;
    };
    // The scene is rebuilt only for another asset or when its derived files
    // arrive; the data and callbacks are picked up through refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [asset.id, asset.sprite?.url, asset.analysed]);

  // + and − zoom, like the buttons.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      const target = event.target;
      if (target instanceof HTMLInputElement || target instanceof HTMLSelectElement) return;
      const state = scene.current;
      const factor =
        event.key === "+" || event.key === "=" ? 1 / ZOOM_STEP : event.key === "-" ? ZOOM_STEP : 0;
      if (state === null || factor === 0) return;
      state.view = zoomAt(state.view, factor, state.width / 2, state.asset.durationMs, state.width);
      state.dirty = true;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const accepted = operations.filter(
    (operation) => operation.kind === "cut" && operation.state === "accepted",
  ).length;
  const suggested = operations.filter((operation) => operation.state === "suggested").length;

  return (
    <div className="flex size-full items-stretch gap-2">
      <canvas
        ref={canvas}
        role="img"
        tabIndex={0}
        aria-label={t("timeline.canvas", { file: asset.fileName, cuts: accepted, suggested })}
        aria-description={t("timeline.tracks", {
          music: tracks?.music.length ?? 0,
          overlays: tracks?.overlays.length ?? 0,
          effects: effects.length,
          blocks: captions.length,
        })}
        title={t("timeline.help")}
        className="min-w-0 flex-1 rounded-sm focus-visible:outline focus-visible:outline-1 focus-visible:outline-accent"
      />
      <div className="flex shrink-0 flex-col justify-center gap-1">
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
          onClick={() => change((_, state) => fitView(state.asset.durationMs, state.width))}
        >
          <Maximize2 aria-hidden />
        </Button>
      </div>
    </div>
  );
}
