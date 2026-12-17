import { Magnet, Maximize2, Ungroup, ZoomIn, ZoomOut } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  clearSequence,
  cutSequence,
  deleteClips,
  insertClip,
  moveClip,
  splitClip,
  trimClip,
} from "@/lib/backend";
import { formatDuration } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type { AssetView, SequenceView } from "@/lib/types";
import { playhead, sequencePlayhead } from "@/store/playhead";

import { readColors, type Colors } from "./colors";
import {
  clipIndexAt,
  seamsOf,
  sequenceOf,
  sourceAt,
  toSequence,
  toSource,
  type Sequence,
  type SequencePoint,
} from "./sequence";
import { landingIndex, rippled, snapped, trimmedClip } from "./sequenceEdit";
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

// The magnet is the same for the session, as on the timeline of one video.
let sessionMagnet = true;

/** A gesture in progress; times in microseconds of the sequence. */
type Drag =
  | { kind: "scrub" }
  | { kind: "trim"; index: number; edge: "start" | "end"; edgeUs: number }
  | { kind: "move"; index: number; startX: number; pointerUs: number; moved: boolean }
  | { kind: "range"; anchorUs: number; startUs: number; endUs: number };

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
  /** The player's time when it was last followed, in seconds of its video. */
  lastPlayerSeconds: number;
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
  const { view, width, height, sequence, drag } = scene;
  const placed = placedClips(scene);
  const laneHeight = height - LANE_TOP - 2;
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
  const laneHeight = scene.height - LANE_TOP - 2;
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

  const laneHeight = height - LANE_TOP - 2;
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
  /** The playhead moved to a sequence instant, showing this video instant. */
  onSeek: (point: SequencePoint) => void;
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
  const seams = useMemo(() => seamsOf(sequence), [sequence]);
  const videos = useMemo(
    () => new Set(sequence.clips.map((clip) => clip.assetId)).size,
    [sequence],
  );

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
    state.dirty = true;
  }, [sequence, seams]);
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
      lastPlayerSeconds: -1,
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

    let pendingSeek: SequencePoint | null = null;
    const moveHead = (us: number): void => {
      const at = Math.min(Math.max(0, us), Math.max(0, state.sequence.durationUs - 1));
      sequencePlayhead.us = at;
      pendingSeek = toSource(state.sequence, at);
      state.dirty = true;
    };

    // Until the sequence has its own player, the playhead follows the player
    // of the chosen video: into the clip it is in, or the first clip of that
    // video that shows the instant.
    const followPlayer = (): void => {
      if (playhead.seconds === state.lastPlayerSeconds) return;
      state.lastPlayerSeconds = playhead.seconds;
      const assetId = state.selectedAssetId;
      if (assetId === null) return;
      const sourceUs = Math.round(playhead.seconds * 1_000_000);
      const current = clipIndexAt(state.sequence, sequencePlayhead.us);
      const inCurrent =
        state.sequence.clips[current]?.assetId === assetId
          ? toSequence(state.sequence, current, sourceUs)
          : null;
      if (inCurrent !== null) {
        sequencePlayhead.us = inCurrent;
        return;
      }
      for (let index = 0; index < state.sequence.clips.length; index += 1) {
        if (state.sequence.clips[index]?.assetId !== assetId) continue;
        const at = toSequence(state.sequence, index, sourceUs);
        if (at !== null) {
          sequencePlayhead.us = at;
          return;
        }
      }
    };

    let frame = 0;
    const tick = (): void => {
      if (pendingSeek !== null) {
        callbacks.current.onSeek(pendingSeek);
        state.lastPlayerSeconds = pendingSeek.sourceUs / 1_000_000;
        pendingSeek = null;
      } else if (state.drag === null) {
        followPlayer();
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
    const deleteChosen = (): void => {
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
    actions.current = {
      split: splitAtPlayhead,
      delete: deleteChosen,
      clear: () => void clearSequence(),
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
      const { x } = position(event);
      if (drag === null) {
        const under = hit(state, x);
        element.style.cursor = under?.edge != null ? "ew-resize" : "default";
        return;
      }
      if (drag.kind === "scrub") moveHead(usAt(state, x));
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

    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        state.selected = new Set();
        state.range = null;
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
      const under = hit(state, position(event).x);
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

    element.addEventListener("wheel", onWheel, { passive: false });
    element.addEventListener("pointerdown", onPointerDown);
    element.addEventListener("pointermove", onPointerMove);
    element.addEventListener("pointerup", onPointerUp);
    element.addEventListener("pointercancel", onPointerUp);
    element.addEventListener("keydown", onKeyDown);
    element.addEventListener("contextmenu", onContextMenu);
    return () => {
      cancelAnimationFrame(frame);
      observer?.disconnect();
      removeTarget();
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
        className="flex w-20 shrink-0 select-none items-center border-t border-border px-1 text-[10px] text-muted"
      >
        {t("timeline.sequence.lane")}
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
