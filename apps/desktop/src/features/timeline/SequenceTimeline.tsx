import { Magnet, Maximize2, Ungroup, ZoomIn, ZoomOut } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import type { SequenceRegion } from "@/features/tracks/types";
import {
  addFileDropTarget,
  addSequenceMusicFiles,
  adjustSequenceDuckRegion,
  clearSequence,
  clearTransition,
  cutSequence,
  deleteClips,
  deleteSequenceMusic,
  deleteSequenceOverlay,
  insertClip,
  loadSequenceTracks,
  moveClip,
  setSequenceMusicFades,
  setSequenceMusicSpan,
  setSequenceOverlayFades,
  setSequenceOverlaySpan,
  setTransition,
  splitClip,
  trimClip,
} from "@/lib/backend";
import { formatDuration } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type { AssetView, SequenceView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { sequencePlayhead } from "@/store/playhead";

import { readColors, type Colors } from "./colors";
import { dragSpan, MUSIC_HEIGHT, musicLimits, OVERLAY_HEIGHT, type Grip, type Span } from "./lanes";
import { clipIndexAt, seamsOf, sequenceOf, sourceAt, toSource, type Sequence } from "./sequence";
import { landingIndex, rippled, snapped, trimmedClip } from "./sequenceEdit";
import {
  dragDepth,
  dragFades,
  drawMusicLane,
  MIN_DEPTH_DB,
  MUSIC_LANE_SPACE,
  musicHit,
  musicRowOf,
  sameRegion,
  type MusicDraw,
  type MusicLane,
  type MusicRow,
} from "./sequenceMusicLane";
import {
  dragOverlayFades,
  dragOverlaySpan,
  drawOverlayLane,
  overlayHit,
  overlayLaneSpace,
  overlayRowsOf,
  type OverlayDraw,
  type OverlayLane,
  type OverlayRows,
} from "./sequenceOverlayLane";
import {
  clampView,
  EDGE_GRAB_PIXELS,
  fitView,
  reveal,
  rulerStep,
  scrollBy,
  timeAt,
  xAt,
  zoomAt,
  type TimelineView,
} from "./timelineModel";
import { TimelineMenu, type MenuItem } from "./TimelineMenu";
import {
  blocksOf,
  blockSpan,
  DEFAULT_TRANSITION_US,
  dragDuration,
  draggedWindow,
  TRANSITION_BAND,
  transitionHit,
  type TransitionBlock,
} from "./transitionLane";
import { addDropTarget } from "./videoDrag";

const RULER_HEIGHT = 18;
const LANE_TOP = 20;
/** Zoom step of one wheel notch or one press of + or −. */
const ZOOM_STEP = 1.25;
/** Clips narrower than this get no name drawn. */
const LABEL_MIN_WIDTH = 48;
/** How close, in pixels, the magnet pulls. */
const SNAP_PIXELS = 8;
/** Seams closer than this are drawn as ticks at the top. */
const SEAM_MIN_PIXELS = 3;
/** The press on a clip becomes a move past this many pixels. */
const MOVE_PIXELS = 4;
/** The lengths the menu of a transition offers, besides its own. */
const TRANSITION_LENGTHS = [250_000, 500_000, 1_000_000, 2_000_000];

// The magnet is the same for the session, as on the timeline of one video.
let sessionMagnet = true;

/** A gesture in progress; times in microseconds of the sequence. */
type Drag =
  | { kind: "scrub" }
  | { kind: "trim"; index: number; edge: "start" | "end"; edgeUs: number }
  | { kind: "move"; index: number; startX: number; pointerUs: number; moved: boolean }
  | { kind: "range"; anchorUs: number; startUs: number; endUs: number }
  // On the music lane (ADR 0029, items 3 to 5): times in milliseconds.
  | {
      kind: "music";
      id: number;
      grip: Grip;
      grabMs: number;
      startX: number;
      moved: boolean;
      span: Span;
    }
  | { kind: "fade"; id: number; fade: "in" | "out"; fadeInMs: number; fadeOutMs: number }
  | { kind: "depth"; region: SequenceRegion; startY: number; depthDb: number }
  // On the lane of the overlays of the sequence (ADR 0031, item 16).
  | {
      kind: "overlay";
      id: number;
      grip: Grip;
      grabMs: number;
      startX: number;
      moved: boolean;
      span: Span;
    }
  | { kind: "overlayFade"; id: number; fade: "in" | "out"; fadeInMs: number; fadeOutMs: number }
  // A transition (ADR 0030, item 13): its edge drags its length, the same
  // on both sides; a click on its body opens its kind and length.
  | {
      kind: "transition";
      block: TransitionBlock;
      side: "start" | "end" | null;
      durationUs: number;
      startX: number;
      moved: boolean;
    };

interface Scene {
  sequence: Sequence;
  seams: Float64Array;
  assets: Map<number, AssetView>;
  /** One colour per video, in the order of the project. */
  hues: Map<number, number>;
  sprites: Map<number, HTMLImageElement>;
  selectedAssetId: number | null;
  /** The view, in milliseconds as the shared geometry has it. */
  view: TimelineView;
  width: number;
  height: number;
  drag: Drag | null;
  /** Clips chosen, by id. */
  selected: Set<number>;
  /** A stretch marked for a cut. */
  range: { startUs: number; endUs: number } | null;
  /** Where a video dragged from the list would land; null when none is over. */
  dropUs: number | null;
  magnet: boolean;
  dirty: boolean;
  lastPlayheadUs: number;
  /** The music of the sequence and where it goes down. */
  music: MusicRow;
  musicSelected: number | null;
  regionSelected: { assetId: number; sourceAtUs: number } | null;
  /** Pieces of music drawn in the last frame. */
  musicDrawn: number;
  /** The overlays of the sequence, a row per layer, and the one chosen. */
  overlays: OverlayRows;
  overlaySelected: number | null;
  /** Overlays drawn in the last frame. */
  overlaysDrawn: number;
  /** The transitions of the sequence, the one chosen (by the clip it enters) and the seam whose button is under the pointer. */
  blocks: TransitionBlock[];
  transitionSelected: number | null;
  hoverAdd: number | null;
}

/**
 * The height of the row of clips: what the lane of the overlays and the
 * music lane leave (ADR 0029, item 1; ADR 0031, item 16).
 */
const clipsHeight = (scene: Scene): number =>
  Math.max(14, scene.height - LANE_TOP - 2 - overlayLaneSpace(scene.overlays) - MUSIC_LANE_SPACE);

/** The band of the transitions, at the foot of the row of clips. */
const bandTop = (scene: Scene): number => LANE_TOP + clipsHeight(scene) - TRANSITION_BAND;
const inBand = (scene: Scene, y: number): boolean =>
  y >= bandTop(scene) && y < LANE_TOP + clipsHeight(scene);

/** The lane of the overlays of the sequence, under the clips. */
const overlayLaneOf = (scene: Scene): OverlayLane => ({
  top: LANE_TOP + clipsHeight(scene) + 2,
});

/** The music lane, under the overlays. */
const musicLaneOf = (scene: Scene): MusicLane => ({
  top: overlayLaneOf(scene).top + overlayLaneSpace(scene.overlays),
  height: MUSIC_HEIGHT,
});

/** Where the magnet pulls an overlay: the clips, the playhead and the other overlays. */
function snapOverlay(
  scene: Scene,
  drag: Extract<Drag, { kind: "overlay" }>,
  pointerMs: number,
  free: boolean,
): number {
  if (!scene.magnet || free) return pointerMs;
  const points = snapPoints(scene).map((us) => us / 1000);
  for (const overlay of scene.overlays.byId.values()) {
    if (overlay.id !== drag.id) points.push(overlay.startMs, overlay.endMs);
  }
  points.sort((a, b) => a - b);
  const reach = SNAP_PIXELS * scene.view.msPerPixel;
  if (drag.grip !== "move") return snapped(points, pointerMs, reach);
  const length = drag.span.endMs - drag.span.startMs;
  const start = pointerMs - drag.grabMs;
  const onStart = snapped(points, start, reach);
  if (onStart !== start) return onStart + drag.grabMs;
  const onEnd = snapped(points, start + length, reach);
  return onEnd - length + drag.grabMs;
}

/** What the lane of the overlays shows of the gesture in progress. */
function overlayDrawOf(scene: Scene): OverlayDraw {
  const { drag } = scene;
  return {
    span: drag?.kind === "overlay" && drag.moved ? { id: drag.id, span: drag.span } : null,
    fades:
      drag?.kind === "overlayFade"
        ? { id: drag.id, fadeInMs: drag.fadeInMs, fadeOutMs: drag.fadeOutMs }
        : null,
    selected: scene.overlaySelected,
  };
}

/** Where the magnet pulls a piece of music: the clips, the playhead and the other pieces. */
function musicSnapPoints(scene: Scene, skipId: number): number[] {
  const points = snapPoints(scene).map((us) => us / 1000);
  for (const clip of scene.music.music) {
    if (clip.id === skipId) continue;
    points.push(clip.startMs, clip.endMs);
  }
  return points.sort((a, b) => a - b);
}

/** A pointer at `pointerMs` dragging a piece, pulled by the magnet onto an edge. */
function snapMusic(
  scene: Scene,
  drag: Extract<Drag, { kind: "music" }>,
  pointerMs: number,
  free: boolean,
): number {
  if (!scene.magnet || free) return pointerMs;
  const points = musicSnapPoints(scene, drag.id);
  const reach = SNAP_PIXELS * scene.view.msPerPixel;
  if (drag.grip !== "move") return snapped(points, pointerMs, reach);
  const length = drag.span.endMs - drag.span.startMs;
  const start = pointerMs - drag.grabMs;
  const onStart = snapped(points, start, reach);
  if (onStart !== start) return onStart + drag.grabMs;
  const onEnd = snapped(points, start + length, reach);
  return onEnd - length + drag.grabMs;
}

/** What the music lane shows of the gesture in progress. */
function musicDrawOf(scene: Scene): MusicDraw {
  const { drag } = scene;
  return {
    span: drag?.kind === "music" && drag.moved ? { id: drag.id, span: drag.span } : null,
    fades:
      drag?.kind === "fade"
        ? { id: drag.id, fadeInMs: drag.fadeInMs, fadeOutMs: drag.fadeOutMs }
        : null,
    depth: drag?.kind === "depth" ? { region: drag.region, depthDb: drag.depthDb } : null,
    selectedMusic: scene.musicSelected,
    selectedRegion: scene.regionSelected,
  };
}

const lengthMs = (scene: Scene): number => scene.sequence.durationUs / 1000;
const usAt = (scene: Scene, x: number): number => timeAt(scene.view, x) * 1000;
const xOf = (scene: Scene, us: number): number => xAt(scene.view, us / 1000);

/** The edges of the clips and the playhead: where the magnet pulls. */
function snapPoints(scene: Scene): number[] {
  const points = [0, sequencePlayhead.us];
  for (const clip of scene.sequence.clips) points.push(clip.atUs + clip.durationUs);
  return points.sort((a, b) => a - b);
}

function snap(scene: Scene, us: number, free: boolean): number {
  if (!scene.magnet || free) return us;
  return snapped(snapPoints(scene), us, SNAP_PIXELS * scene.view.msPerPixel * 1000);
}

/** The clips as drawn now: with the ripple of a trim in progress. */
function placedClips(scene: Scene): { atUs: number; durationUs: number }[] {
  const { drag, sequence } = scene;
  if (drag?.kind === "trim") {
    const clip = sequence.clips[drag.index];
    const video = clip === undefined ? undefined : sequence.videos.get(clip.assetId);
    if (clip !== undefined && video !== undefined) {
      return rippled(
        sequence.clips,
        drag.index,
        trimmedClip(clip, video, drag.edge, drag.edgeUs).durationUs,
      );
    }
  }
  return sequence.clips;
}

function drawClips(context: CanvasRenderingContext2D, scene: Scene, colors: Colors): void {
  const { view, width, sequence, drag } = scene;
  const placed = placedClips(scene);
  const laneHeight = clipsHeight(scene);
  const thumbnails = Math.min(40, laneHeight - 14);
  const viewEndUs = usAt(scene, width);
  for (let index = 0; index < sequence.clips.length; index += 1) {
    const clip = sequence.clips[index];
    const place = placed[index];
    if (clip === undefined || place === undefined) continue;
    if (place.atUs > viewEndUs) break;
    if (place.atUs + place.durationUs < view.startMs * 1000) continue;
    const x = xOf(scene, place.atUs);
    const right = xOf(scene, place.atUs + place.durationUs);
    const clipWidth = Math.max(1, right - x);
    const moving = drag?.kind === "move" && drag.moved && drag.index === index;
    context.globalAlpha = moving ? 0.35 : 1;
    context.fillStyle = `hsl(${scene.hues.get(clip.assetId) ?? 220} 35% 32%)`;
    context.fillRect(x, LANE_TOP, clipWidth, laneHeight);

    // Thumbnails: one tile per slot, picked by the video instant at its middle.
    const asset = scene.assets.get(clip.assetId);
    const sprite = asset?.sprite ?? null;
    const image = scene.sprites.get(clip.assetId);
    const video = sequence.videos.get(clip.assetId);
    if (
      sprite !== null &&
      image?.complete === true &&
      image.naturalWidth > 0 &&
      video !== undefined
    ) {
      const tileWidth = Math.max(
        8,
        Math.round((sprite.tileWidth * thumbnails) / sprite.tileHeight),
      );
      const from = Math.max(x, 0);
      const to = Math.min(right, width);
      context.save();
      context.beginPath();
      context.rect(x, LANE_TOP, clipWidth, thumbnails);
      context.clip();
      for (let slot = from - ((from - x) % tileWidth); slot < to; slot += tileWidth) {
        const insideUs = usAt(scene, slot + tileWidth / 2) - place.atUs;
        const sourceUs =
          sourceAt(video, clip.outputStartUs + Math.max(0, insideUs)) ?? clip.startUs;
        const tile = Math.min(
          sprite.count - 1,
          Math.max(0, Math.floor(sourceUs / 1000 / sprite.intervalMs)),
        );
        context.drawImage(
          image,
          (tile % sprite.columns) * sprite.tileWidth,
          Math.floor(tile / sprite.columns) * sprite.tileHeight,
          sprite.tileWidth,
          sprite.tileHeight,
          slot,
          LANE_TOP,
          tileWidth,
          thumbnails,
        );
      }
      context.restore();
    }
    if (clipWidth >= LABEL_MIN_WIDTH && asset !== undefined) {
      context.fillStyle = colors.foreground;
      context.fillText(
        asset.fileName,
        Math.max(x, 0) + 4,
        LANE_TOP + thumbnails + 2,
        clipWidth - 8,
      );
    }
    // The clip of the video chosen in the panels has a bar on top.
    if (clip.assetId === scene.selectedAssetId) {
      context.fillStyle = colors.accent;
      context.fillRect(x, LANE_TOP, clipWidth, 2);
    }
    context.globalAlpha = 1;
    // The edge between two clips.
    context.fillStyle = colors.surface;
    context.fillRect(Math.round(x) - 1, LANE_TOP, 2, laneHeight);
    if (scene.selected.has(clip.id)) {
      context.strokeStyle = colors.foreground;
      context.lineWidth = 2;
      context.strokeRect(x + 1, LANE_TOP + 1, clipWidth - 2, laneHeight - 2);
    }
  }
}

/** The seams where a cut of a video was closed inside a clip. */
function drawSeams(context: CanvasRenderingContext2D, scene: Scene, colors: Colors): void {
  if (scene.drag?.kind === "trim") return;
  const { seams, width, view } = scene;
  const startUs = view.startMs * 1000;
  const endUs = usAt(scene, width);
  let low = 0;
  let high = seams.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((seams[middle] ?? 0) < startUs) low = middle + 1;
    else high = middle;
  }
  const laneHeight = clipsHeight(scene);
  context.fillStyle = colors.danger;
  context.globalAlpha = 0.85;
  let previousX = -Infinity;
  for (let index = low; index < seams.length; index += 1) {
    const seam = seams[index] ?? 0;
    if (seam > endUs) break;
    const x = Math.round(xOf(scene, seam));
    const next = seams[index + 1];
    const wide =
      x - previousX >= SEAM_MIN_PIXELS &&
      (next === undefined || xOf(scene, next) - x >= SEAM_MIN_PIXELS);
    context.fillRect(x - 1, LANE_TOP, 2, wide ? laneHeight : 4);
    previousX = x;
  }
  context.globalAlpha = 1;
}

/** The mark of the kind of a transition, centred on `x`, `y`. */
function drawKind(
  context: CanvasRenderingContext2D,
  kind: TransitionBlock["kind"],
  x: number,
  y: number,
  colors: Colors,
): void {
  if (kind === "black") {
    context.fillStyle = "#000";
    context.fillRect(x - 4, y - 4, 8, 8);
    context.strokeStyle = colors.surface;
    context.lineWidth = 1;
    context.strokeRect(x - 4.5, y - 4.5, 9, 9);
    return;
  }
  // The dissolve: the two pictures crossing.
  context.strokeStyle = colors.surface;
  context.lineWidth = 1.5;
  context.beginPath();
  context.moveTo(x - 5, y - 4);
  context.lineTo(x + 5, y + 4);
  context.moveTo(x - 5, y + 4);
  context.lineTo(x + 5, y - 4);
  context.stroke();
}

/** The transitions over their seams, and the button of the seam under the pointer. */
function drawTransitions(context: CanvasRenderingContext2D, scene: Scene, colors: Colors): void {
  const { drag } = scene;
  // While a clip is trimmed the seams move: the blocks come back with the answer.
  if (drag?.kind === "trim") return;
  const top = bandTop(scene);
  const toX = (us: number): number => xOf(scene, us);
  for (const block of scene.blocks) {
    const dragged =
      drag?.kind === "transition" && drag.side !== null && drag.block.clipId === block.clipId;
    const shown = dragged
      ? { ...block, ...draggedWindow(scene.sequence.clips, block.index, drag.durationUs) }
      : block;
    const { left, right } = blockSpan(shown, toX);
    if (right < 0 || left > scene.width) continue;
    const selected = scene.transitionSelected === block.clipId;
    context.globalAlpha = selected || dragged ? 0.95 : 0.7;
    context.fillStyle = block.fits ? colors.accent : colors.danger;
    context.fillRect(left, top, right - left, TRANSITION_BAND);
    context.globalAlpha = 1;
    if (selected) {
      context.strokeStyle = colors.foreground;
      context.lineWidth = 1.5;
      context.strokeRect(left + 0.75, top + 0.75, right - left - 1.5, TRANSITION_BAND - 1.5);
    }
    if (right - left >= 12) drawKind(context, block.kind, (left + right) / 2, top + 7, colors);
  }
  const clip = scene.hoverAdd === null ? undefined : scene.sequence.clips[scene.hoverAdd];
  if (clip !== undefined && drag === null) {
    const x = Math.round(toX(clip.atUs));
    context.fillStyle = colors.foreground;
    context.fillRect(x - 7, top, 14, TRANSITION_BAND);
    context.fillStyle = colors.surface;
    context.fillRect(x - 4, top + 6, 8, 2);
    context.fillRect(x - 1, top + 3, 2, 8);
  }
}

function draw(context: CanvasRenderingContext2D, scene: Scene, colors: Colors): void {
  const { view, width, height, drag, sequence } = scene;
  context.clearRect(0, 0, width, height);
  context.fillStyle = colors.surface;
  context.fillRect(0, 0, width, height);
  context.font = '10px "JetBrains Mono Variable", ui-monospace, monospace';
  context.textBaseline = "top";

  // Ruler.
  const step = rulerStep(view.msPerPixel);
  const endMs = Math.min(lengthMs(scene), timeAt(view, width));
  context.fillStyle = colors.muted;
  context.strokeStyle = colors.border;
  context.lineWidth = 1;
  context.beginPath();
  for (let mark = Math.ceil(view.startMs / step) * step; mark <= endMs; mark += step) {
    const x = Math.round(xAt(view, mark)) + 0.5;
    context.moveTo(x, 0);
    context.lineTo(x, RULER_HEIGHT);
    context.fillText(formatDuration(mark * 1000), x + 3, 3);
  }
  context.stroke();

  drawClips(context, scene, colors);
  drawSeams(context, scene, colors);
  drawTransitions(context, scene, colors);
  scene.overlaysDrawn = drawOverlayLane(
    context,
    view,
    width,
    overlayLaneOf(scene),
    scene.overlays,
    overlayDrawOf(scene),
    colors,
  );
  scene.musicDrawn = drawMusicLane(
    context,
    view,
    width,
    musicLaneOf(scene),
    scene.music,
    musicDrawOf(scene),
    colors,
  );

  const laneHeight = clipsHeight(scene);
  // The stretch marked for a cut.
  const range = drag?.kind === "range" ? drag : scene.range;
  if (range !== null && range.endUs > range.startUs) {
    const x = xOf(scene, range.startUs);
    context.globalAlpha = 0.3;
    context.fillStyle = colors.danger;
    context.fillRect(x, LANE_TOP, xOf(scene, range.endUs) - x, laneHeight);
    context.globalAlpha = 1;
  }
  // Where a moved clip or a dropped video lands.
  let landing: number | null = null;
  if (drag?.kind === "move" && drag.moved) {
    const index = landingIndex(sequence.clips, drag.index, drag.pointerUs);
    const others = sequence.clips.filter((_, position) => position !== drag.index);
    const after = others[index];
    const last = others[others.length - 1];
    landing =
      after !== undefined ? after.atUs : last === undefined ? 0 : last.atUs + last.durationUs;
    // The clip follows the pointer.
    const clip = sequence.clips[drag.index];
    if (clip !== undefined) {
      const x = xOf(scene, drag.pointerUs) - (xOf(scene, clip.durationUs) - xOf(scene, 0)) / 2;
      context.globalAlpha = 0.6;
      context.fillStyle = colors.accent;
      context.fillRect(
        x,
        LANE_TOP + 6,
        xOf(scene, clip.durationUs) - xOf(scene, 0),
        laneHeight - 12,
      );
      context.globalAlpha = 1;
    }
  } else if (scene.dropUs !== null) {
    const index = landingIndex(sequence.clips, -1, scene.dropUs);
    const after = sequence.clips[index];
    landing = after?.atUs ?? sequence.durationUs;
  }
  if (landing !== null) {
    context.fillStyle = colors.accent;
    context.fillRect(Math.round(xOf(scene, landing)) - 2, LANE_TOP - 2, 4, laneHeight + 4);
  }

  // Playhead.
  const x = Math.round(xOf(scene, sequencePlayhead.us));
  if (x >= 0 && x <= width) {
    context.fillStyle = colors.foreground;
    context.fillRect(x - 1, 0, 2, height);
  }
}

/**
 * The clip under `x`, and the edge of it in reach if any. Between two clips
 * the side of the pointer decides: left of the seam, the end of the clip
 * before; right of it, the start of the clip after.
 */
function hit(scene: Scene, x: number): { index: number; edge: "start" | "end" | null } | null {
  const { clips } = scene.sequence;
  const last = clips.length - 1;
  for (let index = 0; index <= last; index += 1) {
    const clip = clips[index];
    if (clip === undefined || clip.durationUs <= 0) continue;
    const start = xOf(scene, clip.atUs);
    const end = xOf(scene, clip.atUs + clip.durationUs);
    const nearStart = Math.abs(x - start) <= EDGE_GRAB_PIXELS;
    const nearEnd = Math.abs(x - end) <= EDGE_GRAB_PIXELS;
    if (nearStart && (x >= start || index === 0)) return { index, edge: "start" };
    if (nearEnd && (x < end || index === last)) return { index, edge: "end" };
  }
  const index = clipIndexAt(scene.sequence, usAt(scene, x));
  return index < 0 ? null : { index, edge: null };
}

/** The videos of the project in the scene: names, colours and thumbnails. */
function placeAssets(state: Scene, assets: readonly AssetView[]): void {
  state.assets = new Map(assets.map((asset) => [asset.id, asset]));
  state.hues = new Map(assets.map((asset, index) => [asset.id, (index * 67 + 200) % 360]));
  for (const asset of assets) {
    const url = asset.sprite?.url;
    if (url === undefined || state.sprites.get(asset.id)?.src === url) continue;
    const image = new Image();
    image.onload = () => {
      state.dirty = true;
    };
    image.src = url;
    state.sprites.set(asset.id, image);
  }
  state.dirty = true;
}

/**
 * The timeline of the sequence of several videos (ADR 0025, items 9 and
 * 10): one row of clips, each a stretch of a video, with the cuts of its
 * video closed inside it.
 */
export function SequenceTimeline({
  sequence: view,
  assets,
  selectedAssetId,
  onSeek,
  onSelectAsset,
}: {
  sequence: SequenceView;
  assets: AssetView[];
  selectedAssetId: number | null;
  /** The playhead moved to a sequence instant, in microseconds. */
  onSeek: (us: number) => void;
  onSelectAsset: (assetId: number) => void;
}) {
  const { t } = useTranslation();
  const canvas = useRef<HTMLCanvasElement>(null);
  const scene = useRef<Scene | null>(null);
  const [magnet, setMagnet] = useState(sessionMagnet);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const callbacks = useRef({ onSeek, onSelectAsset });
  useEffect(() => {
    callbacks.current = { onSeek, onSelectAsset };
  }, [onSeek, onSelectAsset]);
  const actions = useRef<Record<string, () => void>>({});

  const sequence = useMemo(() => sequenceOf(view), [view]);
  // The music of the sequence, the same the panel shows (ADR 0029, item 2).
  const tracks = useAppStore((state) => state.sequenceTracks);
  const music = useMemo(() => musicRowOf(tracks?.music ?? [], tracks?.regions ?? []), [tracks]);
  const overlays = useMemo(() => overlayRowsOf(tracks?.overlays ?? []), [tracks]);
  const overlayChosen = useAppStore((state) => state.sequenceOverlaySelected);
  useEffect(() => {
    if (useAppStore.getState().sequenceTracks === null) void loadSequenceTracks();
  }, []);
  const seams = useMemo(() => seamsOf(sequence), [sequence]);
  const videos = useMemo(
    () => new Set(sequence.clips.map((clip) => clip.assetId)).size,
    [sequence],
  );
  const transitions = useMemo(() => blocksOf(sequence.clips).length, [sequence]);

  // New data is drawn in the next frame; a view that showed the whole
  // sequence still does, and choices of clips that are gone go.
  useEffect(() => {
    const state = scene.current;
    if (state === null) return;
    const whole =
      state.view.startMs <= 0 &&
      state.view.msPerPixel >= lengthMs(state) / Math.max(1, state.width);
    state.sequence = sequence;
    state.seams = seams;
    state.view = whole
      ? fitView(lengthMs(state), state.width)
      : clampView(state.view, lengthMs(state), state.width);
    const ids = new Set(sequence.clips.map((clip) => clip.id));
    state.selected = new Set([...state.selected].filter((id) => ids.has(id)));
    state.blocks = blocksOf(sequence.clips);
    if (!state.blocks.some((block) => block.clipId === state.transitionSelected)) {
      state.transitionSelected = null;
    }
    state.hoverAdd = null;
    state.dirty = true;
  }, [sequence, seams]);
  const latestMusic = useRef(music);
  useEffect(() => {
    latestMusic.current = music;
    const state = scene.current;
    if (state === null) return;
    state.music = music;
    if (!music.music.some((clip) => clip.id === state.musicSelected)) state.musicSelected = null;
    const chosen = state.regionSelected;
    if (chosen !== null && !music.regions.some((region) => sameRegion(region, chosen))) {
      state.regionSelected = null;
    }
    state.dirty = true;
  }, [music]);
  const latestOverlays = useRef(overlays);
  useEffect(() => {
    latestOverlays.current = overlays;
    const state = scene.current;
    if (state === null) return;
    state.overlays = overlays;
    state.dirty = true;
  }, [overlays]);
  // The overlay chosen in the panel is the one chosen on the lane.
  useEffect(() => {
    const state = scene.current;
    if (state === null || state.overlaySelected === overlayChosen) return;
    state.overlaySelected = overlayChosen;
    state.dirty = true;
  }, [overlayChosen]);
  const latestAssets = useRef(assets);
  useEffect(() => {
    latestAssets.current = assets;
    if (scene.current !== null) placeAssets(scene.current, assets);
  }, [assets]);
  useEffect(() => {
    if (scene.current !== null) {
      scene.current.selectedAssetId = selectedAssetId;
      scene.current.dirty = true;
    }
  }, [selectedAssetId]);
  useEffect(() => {
    sessionMagnet = magnet;
    if (scene.current !== null) scene.current.magnet = magnet;
  }, [magnet]);

  useEffect(() => {
    const element = canvas.current;
    if (element === null) return;
    const context = element.getContext("2d");
    const colors = readColors(element);
    const state: Scene = {
      sequence,
      seams,
      assets: new Map(),
      hues: new Map(),
      sprites: new Map(),
      selectedAssetId,
      view: fitView(sequence.durationUs / 1000, Math.max(1, element.clientWidth)),
      width: Math.max(1, element.clientWidth),
      height: Math.max(1, element.clientHeight),
      drag: null,
      selected: new Set(),
      range: null,
      dropUs: null,
      magnet: sessionMagnet,
      dirty: true,
      lastPlayheadUs: -1,
      music: latestMusic.current,
      musicSelected: null,
      regionSelected: null,
      musicDrawn: 0,
      overlays: latestOverlays.current,
      overlaySelected: useAppStore.getState().sequenceOverlaySelected,
      overlaysDrawn: 0,
      blocks: blocksOf(sequence.clips),
      transitionSelected: null,
      hoverAdd: null,
    };
    scene.current = state;
    placeAssets(state, latestAssets.current);

    const resize = (): void => {
      const ratio = window.devicePixelRatio || 1;
      state.width = Math.max(1, element.clientWidth);
      state.height = Math.max(1, element.clientHeight);
      element.width = Math.round(state.width * ratio);
      element.height = Math.round(state.height * ratio);
      context?.setTransform(ratio, 0, 0, ratio, 0, 0);
      state.view = clampView(state.view, lengthMs(state), state.width);
      state.dirty = true;
    };
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(resize);
    observer?.observe(element);
    resize();

    let pendingSeek: number | null = null;
    const moveHead = (us: number): void => {
      const at = Math.min(Math.max(0, us), Math.max(0, state.sequence.durationUs - 1));
      sequencePlayhead.us = at;
      pendingSeek = at;
      state.dirty = true;
    };

    let frame = 0;
    const tick = (): void => {
      if (pendingSeek !== null) {
        callbacks.current.onSeek(pendingSeek);
        pendingSeek = null;
      }
      if (sequencePlayhead.us !== state.lastPlayheadUs) {
        state.lastPlayheadUs = sequencePlayhead.us;
        if (state.drag === null) {
          state.view = reveal(state.view, sequencePlayhead.us / 1000, lengthMs(state), state.width);
        }
        state.dirty = true;
      }
      if (state.dirty && context !== null) {
        state.dirty = false;
        draw(context, state, colors);
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);

    const position = (event: MouseEvent): { x: number; y: number } => {
      const box = element.getBoundingClientRect();
      return { x: event.clientX - box.left, y: event.clientY - box.top };
    };

    const splitAtPlayhead = (): void => {
      const point = toSource(state.sequence, sequencePlayhead.us);
      const clip = point === null ? undefined : state.sequence.clips[point.index];
      if (point === null || clip === undefined) return;
      void splitClip(clip.id, point.sourceUs);
    };
    const regionChoice = (choice: "off" | "default"): void => {
      const region = state.music.regions.find(
        (each) => state.regionSelected !== null && sameRegion(each, state.regionSelected),
      );
      if (region !== undefined)
        void adjustSequenceDuckRegion(region.assetId, region.sourceAtUs, choice);
    };
    const deleteMusic = (): void => {
      const id = state.musicSelected;
      if (id === null) return;
      state.musicSelected = null;
      state.dirty = true;
      void deleteSequenceMusic(id);
    };
    const choose = (id: number | null): void => {
      state.overlaySelected = id;
      useAppStore.getState().selectSequenceOverlay(id);
    };
    const deleteOverlay = (): void => {
      const id = state.overlaySelected;
      if (id === null) return;
      choose(null);
      state.dirty = true;
      void deleteSequenceOverlay(id);
    };
    const deleteChosen = (): void => {
      if (state.overlaySelected !== null) {
        deleteOverlay();
        return;
      }
      if (state.transitionSelected !== null) {
        const clipId = state.transitionSelected;
        state.transitionSelected = null;
        state.dirty = true;
        void clearTransition(clipId);
        return;
      }
      if (state.musicSelected !== null) {
        deleteMusic();
        return;
      }
      if (state.regionSelected !== null) {
        regionChoice("off");
        return;
      }
      if (state.range !== null) {
        const { startUs, endUs } = state.range;
        state.range = null;
        state.dirty = true;
        void cutSequence(startUs, endUs);
        return;
      }
      if (state.selected.size === 0) return;
      const ids = [...state.selected];
      state.selected = new Set();
      state.dirty = true;
      void deleteClips(ids);
    };
    const base: Record<string, () => void> = {
      split: splitAtPlayhead,
      delete: deleteChosen,
      clear: () => void clearSequence(),
      deleteMusic,
      deleteOverlay,
      regionOff: () => regionChoice("off"),
      regionDefault: () => regionChoice("default"),
    };
    actions.current = base;

    /**
     * The kind and the length of a transition, and its deletion (ADR 0030,
     * item 13): each entry is one command.
     */
    const openTransition = (block: TransitionBlock, x: number, y: number): void => {
      state.transitionSelected = block.clipId;
      state.dirty = true;
      const lengths = [...new Set([...TRANSITION_LENGTHS, block.durationUs])].sort((a, b) => a - b);
      const extra: Record<string, () => void> = {
        "transition:dissolve": () => void setTransition(block.clipId, "dissolve", block.durationUs),
        "transition:black": () => void setTransition(block.clipId, "black", block.durationUs),
        "transition:delete": () => deleteChosen(),
      };
      for (const length of lengths) {
        extra[`transition:${length}`] = () => void setTransition(block.clipId, block.kind, length);
      }
      actions.current = { ...base, ...extra };
      setMenu({
        x,
        y,
        items: [
          {
            id: "transition:dissolve",
            label: t("timeline.sequence.transition.dissolve"),
            checked: block.kind === "dissolve",
          },
          {
            id: "transition:black",
            label: t("timeline.sequence.transition.black"),
            checked: block.kind === "black",
          },
          ...lengths.map((length) => ({
            id: `transition:${length}`,
            label: t("timeline.sequence.transition.length", {
              seconds: (length / 1_000_000).toLocaleString("pt-BR", {
                maximumFractionDigits: 3,
              }),
            }),
            checked: length === block.durationUs,
          })),
          {
            id: "transition:delete",
            label: t("timeline.sequence.transition.delete"),
            keys: t("shortcuts.keys.deleteItem"),
          },
        ],
      });
    };
    /** A press on the band of the transitions; false when it reached none. */
    const pressTransition = (x: number): boolean => {
      const under = transitionHit(state.sequence.clips, state.blocks, (us) => xOf(state, us), x);
      if (under === null) return false;
      state.selected = new Set();
      state.range = null;
      state.dirty = true;
      if (under.kind === "add") {
        const clip = state.sequence.clips[under.index];
        if (clip === undefined) return true;
        state.transitionSelected = clip.id;
        state.hoverAdd = null;
        void setTransition(clip.id, "dissolve", DEFAULT_TRANSITION_US);
        return true;
      }
      state.transitionSelected = under.block.clipId;
      state.drag = {
        kind: "transition",
        block: under.block,
        side: under.kind === "edge" ? under.side : null,
        durationUs: under.block.durationUs,
        startX: x,
        moved: false,
      };
      return true;
    };

    /** A press on the music lane: a region, a fade handle, a piece or nothing. */
    const pressMusic = (x: number, y: number): void => {
      const under = musicHit(state.music, state.view, musicLaneOf(state), x, y, EDGE_GRAB_PIXELS);
      state.selected = new Set();
      state.range = null;
      state.musicSelected = null;
      state.regionSelected = null;
      state.dirty = true;
      if (under === null) return;
      if (under.kind === "region") {
        const { region } = under;
        state.regionSelected = { assetId: region.assetId, sourceAtUs: region.sourceAtUs };
        state.drag = {
          kind: "depth",
          region,
          startY: y,
          depthDb: region.depthDb > 0 ? region.depthDb : MIN_DEPTH_DB,
        };
        return;
      }
      const clip = state.music.music[under.index];
      if (clip === undefined) return;
      state.musicSelected = clip.id;
      if (under.kind === "fade") {
        state.drag = {
          kind: "fade",
          id: clip.id,
          fade: under.fade,
          fadeInMs: clip.fadeInMs,
          fadeOutMs: clip.fadeOutMs,
        };
        return;
      }
      state.drag = {
        kind: "music",
        id: clip.id,
        grip: under.grip,
        grabMs: timeAt(state.view, x) - clip.startMs,
        startX: x,
        moved: false,
        span: { startMs: clip.startMs, endMs: clip.endMs, trimMs: clip.trimMs },
      };
    };
    const musicClip = (id: number) => state.music.music.find((clip) => clip.id === id);
    const inOverlayLane = (y: number): boolean =>
      y >= overlayLaneOf(state).top && y < musicLaneOf(state).top;
    /** A press on the lane of the overlays: a fade handle, a block or nothing. */
    const pressOverlay = (x: number, y: number): void => {
      const under = overlayHit(
        state.overlays,
        state.view,
        overlayLaneOf(state),
        x,
        y,
        EDGE_GRAB_PIXELS,
      );
      state.selected = new Set();
      state.range = null;
      state.musicSelected = null;
      state.regionSelected = null;
      state.transitionSelected = null;
      state.dirty = true;
      const overlay = under === null ? undefined : state.overlays.byId.get(under.id);
      choose(overlay?.id ?? null);
      if (under === null || overlay === undefined) return;
      if (under.kind === "fade") {
        state.drag = {
          kind: "overlayFade",
          id: overlay.id,
          fade: under.fade,
          fadeInMs: overlay.fadeInMs,
          fadeOutMs: overlay.fadeOutMs,
        };
        return;
      }
      state.drag = {
        kind: "overlay",
        id: overlay.id,
        grip: under.grip,
        grabMs: timeAt(state.view, x) - overlay.startMs,
        startX: x,
        moved: false,
        span: { startMs: overlay.startMs, endMs: overlay.endMs, trimMs: 0 },
      };
    };

    const onWheel = (event: WheelEvent): void => {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) {
        state.view = zoomAt(
          state.view,
          event.deltaY > 0 ? ZOOM_STEP : 1 / ZOOM_STEP,
          position(event).x,
          lengthMs(state),
          state.width,
        );
      } else {
        const pixels =
          Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
        state.view = scrollBy(state.view, pixels, lengthMs(state), state.width);
      }
      state.dirty = true;
    };

    const onPointerDown = (event: PointerEvent): void => {
      if (event.button !== 0) return;
      element.focus();
      const { x, y } = position(event);
      element.setPointerCapture(event.pointerId);
      if (y < RULER_HEIGHT) {
        state.drag = { kind: "scrub" };
        moveHead(usAt(state, x));
        return;
      }
      if (inOverlayLane(y)) {
        pressOverlay(x, y);
        return;
      }
      if (y >= musicLaneOf(state).top) {
        choose(null);
        pressMusic(x, y);
        return;
      }
      choose(null);
      state.musicSelected = null;
      state.regionSelected = null;
      if (!event.shiftKey && inBand(state, y) && pressTransition(x)) return;
      state.transitionSelected = null;
      if (event.shiftKey) {
        const at = snap(state, usAt(state, x), event.altKey);
        state.selected = new Set();
        state.range = null;
        state.drag = { kind: "range", anchorUs: at, startUs: at, endUs: at };
        state.dirty = true;
        return;
      }
      const under = hit(state, x);
      state.range = null;
      if (under === null) {
        state.selected = new Set();
        state.dirty = true;
        return;
      }
      const clip = state.sequence.clips[under.index];
      if (clip === undefined) return;
      if (under.edge !== null) {
        const edgeUs = under.edge === "start" ? clip.atUs : clip.atUs + clip.durationUs;
        state.drag = { kind: "trim", index: under.index, edge: under.edge, edgeUs };
        state.selected = new Set([clip.id]);
        state.dirty = true;
        return;
      }
      if (event.ctrlKey) {
        const next = new Set(state.selected);
        if (next.has(clip.id)) next.delete(clip.id);
        else next.add(clip.id);
        state.selected = next;
      } else if (!state.selected.has(clip.id)) {
        state.selected = new Set([clip.id]);
      }
      callbacks.current.onSelectAsset(clip.assetId);
      state.drag = {
        kind: "move",
        index: under.index,
        startX: x,
        pointerUs: usAt(state, x),
        moved: false,
      };
      state.dirty = true;
    };

    const onPointerMove = (event: PointerEvent): void => {
      const drag = state.drag;
      const { x, y } = position(event);
      if (drag === null) {
        if (inOverlayLane(y)) {
          const under = overlayHit(
            state.overlays,
            state.view,
            overlayLaneOf(state),
            x,
            y,
            EDGE_GRAB_PIXELS,
          );
          element.style.cursor =
            under?.kind === "fade" || (under?.kind === "piece" && under.grip !== "move")
              ? "ew-resize"
              : "default";
          return;
        }
        if (y >= musicLaneOf(state).top) {
          const under = musicHit(
            state.music,
            state.view,
            musicLaneOf(state),
            x,
            y,
            EDGE_GRAB_PIXELS,
          );
          element.style.cursor =
            under?.kind === "region"
              ? "ns-resize"
              : under?.kind === "fade" || (under?.kind === "piece" && under.grip !== "move")
                ? "ew-resize"
                : "default";
          return;
        }
        const band = inBand(state, y)
          ? transitionHit(state.sequence.clips, state.blocks, (us) => xOf(state, us), x)
          : null;
        const hoverAdd = band?.kind === "add" ? band.index : null;
        if (hoverAdd !== state.hoverAdd) {
          state.hoverAdd = hoverAdd;
          state.dirty = true;
        }
        if (band !== null) {
          element.style.cursor = band.kind === "edge" ? "ew-resize" : "pointer";
          return;
        }
        const under = hit(state, x);
        element.style.cursor = under?.edge != null ? "ew-resize" : "default";
        return;
      }
      if (drag.kind === "overlay") {
        const overlay = state.overlays.byId.get(drag.id);
        if (overlay !== undefined && (drag.moved || Math.abs(x - drag.startX) >= MOVE_PIXELS)) {
          drag.moved = true;
          const pointer = snapOverlay(state, drag, timeAt(state.view, x), event.altKey);
          drag.span = dragOverlaySpan(overlay, drag.grip, pointer, drag.grabMs, lengthMs(state));
        }
      } else if (drag.kind === "overlayFade") {
        const overlay = state.overlays.byId.get(drag.id);
        if (overlay !== undefined) {
          const fades = dragOverlayFades(overlay, drag.fade, timeAt(state.view, x));
          drag.fadeInMs = fades.fadeInMs;
          drag.fadeOutMs = fades.fadeOutMs;
        }
      } else if (drag.kind === "music") {
        const clip = musicClip(drag.id);
        if (clip !== undefined && (drag.moved || Math.abs(x - drag.startX) >= MOVE_PIXELS)) {
          drag.moved = true;
          const pointer = snapMusic(state, drag, timeAt(state.view, x), event.altKey);
          drag.span = dragSpan(
            { startMs: clip.startMs, endMs: clip.endMs, trimMs: clip.trimMs },
            drag.grip,
            pointer,
            drag.grabMs,
            musicLimits(state.music.music, clip),
          );
        }
      } else if (drag.kind === "fade") {
        const clip = musicClip(drag.id);
        if (clip !== undefined) {
          const fades = dragFades(clip, drag.fade, timeAt(state.view, x));
          drag.fadeInMs = fades.fadeInMs;
          drag.fadeOutMs = fades.fadeOutMs;
        }
      } else if (drag.kind === "depth") {
        const from = drag.region.depthDb > 0 ? drag.region.depthDb : MIN_DEPTH_DB;
        drag.depthDb = dragDepth(from, y - drag.startY);
      } else if (drag.kind === "transition") {
        if (Math.abs(x - drag.startX) >= (drag.side === null ? MOVE_PIXELS : 1)) drag.moved = true;
        if (drag.side !== null && drag.moved) {
          drag.durationUs = dragDuration(drag.block.seamUs, usAt(state, x));
        }
      } else if (drag.kind === "scrub") moveHead(usAt(state, x));
      else if (drag.kind === "trim") drag.edgeUs = snap(state, usAt(state, x), event.altKey);
      else if (drag.kind === "range") {
        const at = snap(state, usAt(state, x), event.altKey);
        drag.startUs = Math.max(0, Math.min(drag.anchorUs, at));
        drag.endUs = Math.min(state.sequence.durationUs, Math.max(drag.anchorUs, at));
      } else {
        if (Math.abs(x - drag.startX) >= MOVE_PIXELS) drag.moved = true;
        drag.pointerUs = usAt(state, x);
      }
      state.dirty = true;
    };

    const onPointerUp = (event: PointerEvent): void => {
      const drag = state.drag;
      state.drag = null;
      state.dirty = true;
      if (element.hasPointerCapture(event.pointerId))
        element.releasePointerCapture(event.pointerId);
      if (drag === null || event.type === "pointercancel") return;
      if (drag.kind === "overlay") {
        const overlay = state.overlays.byId.get(drag.id);
        const { span } = drag;
        if (
          overlay !== undefined &&
          drag.moved &&
          (span.startMs !== overlay.startMs || span.endMs !== overlay.endMs)
        ) {
          void setSequenceOverlaySpan(overlay.id, span);
        }
        return;
      }
      if (drag.kind === "overlayFade") {
        const overlay = state.overlays.byId.get(drag.id);
        if (
          overlay !== undefined &&
          (drag.fadeInMs !== overlay.fadeInMs || drag.fadeOutMs !== overlay.fadeOutMs)
        ) {
          void setSequenceOverlayFades(overlay.id, drag.fadeInMs, drag.fadeOutMs);
        }
        return;
      }
      if (drag.kind === "music") {
        const clip = musicClip(drag.id);
        const { span } = drag;
        if (
          clip !== undefined &&
          drag.moved &&
          (span.startMs !== clip.startMs ||
            span.endMs !== clip.endMs ||
            span.trimMs !== clip.trimMs)
        ) {
          void setSequenceMusicSpan(clip.id, span);
        }
        return;
      }
      if (drag.kind === "fade") {
        const clip = musicClip(drag.id);
        if (
          clip !== undefined &&
          (drag.fadeInMs !== clip.fadeInMs || drag.fadeOutMs !== clip.fadeOutMs)
        ) {
          void setSequenceMusicFades(clip.id, drag.fadeInMs, drag.fadeOutMs);
        }
        return;
      }
      if (drag.kind === "transition") {
        const { block } = drag;
        if (drag.side === null) {
          if (!drag.moved) openTransition(block, event.clientX, event.clientY);
        } else if (drag.moved && drag.durationUs !== block.durationUs) {
          void setTransition(block.clipId, block.kind, drag.durationUs);
        }
        return;
      }
      if (drag.kind === "depth") {
        if (drag.depthDb !== drag.region.depthDb) {
          void adjustSequenceDuckRegion(
            drag.region.assetId,
            drag.region.sourceAtUs,
            "depth",
            drag.depthDb,
          );
        }
        return;
      }
      if (drag.kind === "trim") {
        const clip = state.sequence.clips[drag.index];
        const video = clip === undefined ? undefined : state.sequence.videos.get(clip.assetId);
        if (clip === undefined || video === undefined) return;
        const trimmed = trimmedClip(clip, video, drag.edge, drag.edgeUs);
        if (trimmed.startUs !== clip.startUs || trimmed.endUs !== clip.endUs) {
          void trimClip(clip.id, trimmed.startUs, trimmed.endUs);
        }
      } else if (drag.kind === "range") {
        state.range =
          drag.endUs - drag.startUs > 0 ? { startUs: drag.startUs, endUs: drag.endUs } : null;
      } else if (drag.kind === "move" && drag.moved) {
        const clip = state.sequence.clips[drag.index];
        const to = landingIndex(state.sequence.clips, drag.index, drag.pointerUs);
        if (clip !== undefined && to !== drag.index) void moveClip(clip.id, to);
      }
    };

    const onPointerLeave = (): void => {
      if (state.hoverAdd === null) return;
      state.hoverAdd = null;
      state.dirty = true;
    };

    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        state.transitionSelected = null;
        state.selected = new Set();
        state.range = null;
        state.musicSelected = null;
        state.regionSelected = null;
        choose(null);
        state.dirty = true;
        return;
      }
      if (event.key !== "Delete" && event.key !== "Backspace") return;
      event.preventDefault();
      event.stopPropagation();
      deleteChosen();
    };

    const onContextMenu = (event: MouseEvent): void => {
      event.preventDefault();
      element.focus();
      const point = position(event);
      if (inOverlayLane(point.y)) {
        const under = overlayHit(
          state.overlays,
          state.view,
          overlayLaneOf(state),
          point.x,
          point.y,
          EDGE_GRAB_PIXELS,
        );
        state.selected = new Set();
        state.range = null;
        state.musicSelected = null;
        state.regionSelected = null;
        state.dirty = true;
        choose(under?.id ?? null);
        if (under === null) return;
        setMenu({
          x: event.clientX,
          y: event.clientY,
          items: [
            {
              id: "deleteOverlay",
              label: t("timeline.sequence.menu.deleteOverlay"),
              keys: t("shortcuts.keys.deleteItem"),
            },
          ],
        });
        return;
      }
      choose(null);
      if (point.y >= musicLaneOf(state).top) {
        const under = musicHit(
          state.music,
          state.view,
          musicLaneOf(state),
          point.x,
          point.y,
          EDGE_GRAB_PIXELS,
        );
        state.selected = new Set();
        state.range = null;
        state.musicSelected = null;
        state.regionSelected = null;
        state.dirty = true;
        if (under === null) return;
        if (under.kind === "region") {
          state.regionSelected = {
            assetId: under.region.assetId,
            sourceAtUs: under.region.sourceAtUs,
          };
          setMenu({
            x: event.clientX,
            y: event.clientY,
            items: [
              { id: "regionOff", label: t("timeline.sequence.menu.regionOff") },
              { id: "regionDefault", label: t("timeline.sequence.menu.regionDefault") },
            ],
          });
          return;
        }
        const clip = state.music.music[under.index];
        if (clip === undefined) return;
        state.musicSelected = clip.id;
        setMenu({
          x: event.clientX,
          y: event.clientY,
          items: [
            {
              id: "deleteMusic",
              label: t("timeline.sequence.menu.deleteMusic"),
              keys: t("shortcuts.keys.deleteItem"),
            },
          ],
        });
        return;
      }
      const band = inBand(state, point.y)
        ? transitionHit(state.sequence.clips, state.blocks, (us) => xOf(state, us), point.x)
        : null;
      if (band !== null && band.kind !== "add") {
        state.selected = new Set();
        state.range = null;
        openTransition(band.block, event.clientX, event.clientY);
        return;
      }
      state.transitionSelected = null;
      const under = hit(state, point.x);
      const clip = under === null ? undefined : state.sequence.clips[under.index];
      if (clip !== undefined && !state.selected.has(clip.id) && state.range === null) {
        state.selected = new Set([clip.id]);
        state.dirty = true;
      }
      const deleteKeys = t("shortcuts.keys.deleteItem");
      const items: MenuItem[] = [
        { id: "split", label: t("timeline.sequence.menu.split"), keys: t("shortcuts.keys.split") },
      ];
      if (state.range !== null) {
        items.push({ id: "delete", label: t("timeline.sequence.menu.cut"), keys: deleteKeys });
      } else if (state.selected.size > 0) {
        items.push({
          id: "delete",
          label: t("timeline.sequence.menu.delete", { count: state.selected.size }),
          keys: deleteKeys,
        });
      }
      items.push({ id: "clear", label: t("timeline.sequence.menu.clear") });
      setMenu({ x: event.clientX, y: event.clientY, items });
    };

    // A video dragged from the list lands between the clips.
    const removeTarget = addDropTarget({
      element,
      hover: (point) => {
        state.dropUs =
          point === null ? null : usAt(state, point.x - element.getBoundingClientRect().left);
        state.dirty = true;
      },
      drop: (assetId, point) => {
        const asset = state.assets.get(assetId);
        state.dropUs = null;
        state.dirty = true;
        if (asset === undefined) return;
        const at = usAt(state, point.x - element.getBoundingClientRect().left);
        void insertClip(
          assetId,
          0,
          asset.durationMs * 1000,
          landingIndex(state.sequence.clips, -1, at),
        );
      },
    });

    // A sound file dropped from Windows on the music lane goes there, at
    // the instant under the pointer (ADR 0029, item 7).
    const removeFileTarget = addFileDropTarget({
      contains: (x, y) => {
        const box = element.getBoundingClientRect();
        const lane = musicLaneOf(state);
        return (
          x >= box.left &&
          x < box.right &&
          y >= box.top + lane.top &&
          y < box.top + lane.top + lane.height
        );
      },
      drop: (paths, x) =>
        addSequenceMusicFiles(
          paths,
          Math.max(0, timeAt(state.view, x - element.getBoundingClientRect().left)),
        ),
    });

    element.addEventListener("wheel", onWheel, { passive: false });
    element.addEventListener("pointerdown", onPointerDown);
    element.addEventListener("pointermove", onPointerMove);
    element.addEventListener("pointerup", onPointerUp);
    element.addEventListener("pointercancel", onPointerUp);
    element.addEventListener("pointerleave", onPointerLeave);
    element.addEventListener("keydown", onKeyDown);
    element.addEventListener("contextmenu", onContextMenu);
    return () => {
      cancelAnimationFrame(frame);
      observer?.disconnect();
      removeTarget();
      removeFileTarget();
      element.removeEventListener("wheel", onWheel);
      element.removeEventListener("pointerdown", onPointerDown);
      element.removeEventListener("pointermove", onPointerMove);
      element.removeEventListener("pointerup", onPointerUp);
      element.removeEventListener("pointercancel", onPointerUp);
      element.removeEventListener("pointerleave", onPointerLeave);
      element.removeEventListener("keydown", onKeyDown);
      element.removeEventListener("contextmenu", onContextMenu);
      actions.current = {};
      scene.current = null;
    };
    // The scene lives as long as the component; data and callbacks reach it
    // through the effects above and through refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const zoom = (factor: number): void => {
    const state = scene.current;
    if (state === null) return;
    state.view = zoomAt(state.view, factor, state.width / 2, lengthMs(state), state.width);
    state.dirty = true;
  };

  // S and Ctrl+B split at the playhead; N turns the magnet on and off; + and
  // − zoom. Never while typing.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.altKey || event.metaKey || isTyping(event.target)) return;
      const key = event.key.toLowerCase();
      if ((event.ctrlKey && key === "b" && !event.shiftKey) || (!event.ctrlKey && key === "s")) {
        actions.current.split?.();
        event.preventDefault();
        return;
      }
      if (event.ctrlKey) return;
      if (key === "n") {
        setMagnet((current) => !current);
        event.preventDefault();
        return;
      }
      const factor =
        event.key === "+" || event.key === "=" ? 1 / ZOOM_STEP : event.key === "-" ? ZOOM_STEP : 0;
      if (factor === 0) return;
      const state = scene.current;
      if (state === null) return;
      state.view = zoomAt(state.view, factor, state.width / 2, lengthMs(state), state.width);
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

  return (
    <div className="flex size-full items-stretch gap-2">
      <div
        aria-hidden
        className="flex w-20 shrink-0 select-none flex-col border-t border-border px-1 text-[10px] text-muted"
      >
        <span className="flex flex-1 items-center">{t("timeline.sequence.lane")}</span>
        <span
          className="flex shrink-0 items-center"
          style={{ height: overlays.rows.length * OVERLAY_HEIGHT + 2 }}
        >
          {t("timeline.sequence.overlayLane")}
        </span>
        <span className="flex h-[30px] shrink-0 items-center">
          {t("timeline.sequence.musicLane")}
        </span>
        <span className="h-0.5 shrink-0" />
      </div>
      <canvas
        ref={canvas}
        role="img"
        tabIndex={0}
        aria-label={t("timeline.sequence.canvas", {
          clips: t("timeline.sequence.clips", { count: sequence.clips.length }),
          videos: t("timeline.sequence.videos", { count: videos }),
          seams: t("timeline.sequence.seams", { count: seams.length }),
          length: formatDuration(sequence.durationUs),
          music: t("timeline.sequence.music", { count: music.music.length }),
          overlays: t("timeline.sequence.overlays", { count: overlays.byId.size }),
          transitions: t("timeline.sequence.transitions", { count: transitions }),
        })}
        title={t("timeline.sequence.help")}
        className="min-w-0 flex-1 rounded-sm focus-visible:outline focus-visible:outline-1 focus-visible:outline-accent"
      />
      <div className="flex w-12 shrink-0 flex-col items-center justify-center gap-1">
        <Button
          variant="ghost"
          size="icon"
          className="size-6"
          aria-label={t("timeline.sequence.clear")}
          title={t("timeline.sequence.clearHint")}
          onClick={() => void clearSequence()}
        >
          <Ungroup aria-hidden />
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
          onClick={() => {
            const state = scene.current;
            if (state === null) return;
            state.view = fitView(lengthMs(state), state.width);
            state.dirty = true;
          }}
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
