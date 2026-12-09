import { Maximize2, ZoomIn, ZoomOut } from "lucide-react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { fetchWaveform } from "@/lib/backend";
import { formatDuration } from "@/lib/format";
import type { AssetView, OperationView, WaveformWindow } from "@/lib/types";
import { playhead } from "@/store/playhead";

import {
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

const RULER_HEIGHT = 18;
const THUMBNAIL_HEIGHT = 40;
/** Zoom step of one wheel notch or one press of + or −. */
const ZOOM_STEP = 1.25;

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

/** Everything the drawing loop reads. Kept in a ref: changing it never re-renders. */
interface Scene {
  asset: AssetView;
  operations: OperationView[];
  view: TimelineView;
  width: number;
  height: number;
  waveform: WaveformWindow | null;
  sprite: HTMLImageElement | null;
  /** An edge being dragged, with the region as it would become. */
  drag: { id: number; edge: Edge; startMs: number; endMs: number } | null;
  dirty: boolean;
  lastPlayheadX: number;
}

function draw(context: CanvasRenderingContext2D, scene: Scene, colors: Colors): void {
  const { view, width, height, asset } = scene;
  context.clearRect(0, 0, width, height);
  context.fillStyle = colors.surface;
  context.fillRect(0, 0, width, height);
  const endX = Math.min(width, xAt(view, asset.durationMs));

  // Ruler.
  const step = rulerStep(view.msPerPixel);
  context.fillStyle = colors.muted;
  context.strokeStyle = colors.border;
  context.font = '10px "JetBrains Mono Variable", ui-monospace, monospace';
  context.textBaseline = "top";
  context.beginPath();
  for (
    let mark = Math.ceil(view.startMs / step) * step;
    mark <= Math.min(asset.durationMs, timeAt(view, width));
    mark += step
  ) {
    const x = Math.round(xAt(view, mark)) + 0.5;
    context.moveTo(x, 0);
    context.lineTo(x, RULER_HEIGHT);
    context.fillText(formatDuration(mark * 1000), x + 3, 3);
  }
  context.stroke();

  // Thumbnails: one tile per slot, picked by the time at the middle of the slot.
  let top = RULER_HEIGHT;
  const sprite = asset.sprite;
  if (sprite !== null && scene.sprite !== null && scene.sprite.complete) {
    const tileWidth = Math.max(
      1,
      Math.round((sprite.tileWidth * THUMBNAIL_HEIGHT) / sprite.tileHeight),
    );
    for (let x = 0; x < endX; x += tileWidth) {
      const ms = timeAt(view, x + tileWidth / 2);
      const index = Math.min(sprite.count - 1, Math.max(0, Math.floor(ms / sprite.intervalMs)));
      context.drawImage(
        scene.sprite,
        (index % sprite.columns) * sprite.tileWidth,
        Math.floor(index / sprite.columns) * sprite.tileHeight,
        sprite.tileWidth,
        sprite.tileHeight,
        x,
        top,
        Math.min(tileWidth, endX - x),
        THUMBNAIL_HEIGHT,
      );
    }
    top += THUMBNAIL_HEIGHT;
  }

  // Waveform: one vertical line per pixel, from the lowest to the highest
  // peak that falls in it.
  const waveHeight = height - top;
  const middle = top + waveHeight / 2;
  const waveform = scene.waveform;
  if (waveform !== null && waveform.peaks.length > 0 && waveHeight > 4) {
    const pairsPerMs = waveform.peaksPerKilosecond / 1_000_000;
    const scale = waveHeight / 2 / 32768;
    const pairs = waveform.peaks.length / 2;
    context.strokeStyle = colors.accent;
    context.beginPath();
    for (let x = 0; x < endX; x += 1) {
      const from = Math.floor((timeAt(view, x) - waveform.startMs) * pairsPerMs);
      const to = Math.max(
        from + 1,
        Math.ceil((timeAt(view, x + 1) - waveform.startMs) * pairsPerMs),
      );
      if (to <= 0 || from >= pairs) continue;
      let low = 0;
      let high = 0;
      for (let pair = Math.max(0, from); pair < Math.min(pairs, to); pair += 1) {
        low = Math.min(low, waveform.peaks[pair * 2] ?? 0);
        high = Math.max(high, waveform.peaks[pair * 2 + 1] ?? 0);
      }
      context.moveTo(x + 0.5, middle - high * scale);
      context.lineTo(x + 0.5, middle - low * scale + 1);
    }
    context.stroke();
  }

  // Cuts and gains over everything below the ruler.
  for (const operation of visibleRegions(scene.operations, view, width)) {
    const dragged = scene.drag?.id === operation.id ? scene.drag : operation;
    const x = xAt(view, dragged.startMs);
    // The real width, even under a pixel: zoomed out, thousands of cuts
    // then shade the timeline by how much they remove instead of hiding it.
    const regionWidth = xAt(view, dragged.endMs) - x;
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
    context.fillRect(x, RULER_HEIGHT, regionWidth, height - RULER_HEIGHT);
    context.globalAlpha = 1;
    // Edges are drawn only when there is room to tell them apart.
    if (operation.kind === "cut" && operation.state !== "rejected" && regionWidth >= 8) {
      context.fillRect(x, RULER_HEIGHT, 1.5, height - RULER_HEIGHT);
      context.fillRect(x + regionWidth - 1.5, RULER_HEIGHT, 1.5, height - RULER_HEIGHT);
    }
  }

  // Playhead.
  const playheadX = Math.round(xAt(view, playhead.seconds * 1000));
  scene.lastPlayheadX = playheadX;
  if (playheadX >= 0 && playheadX <= width) {
    context.fillStyle = colors.foreground;
    context.fillRect(playheadX, 0, 1.5, height);
  }
}

/**
 * The timeline of one asset: ruler, thumbnails, waveform, cuts and playhead
 * on a canvas, redrawn in animation frames outside the React render cycle.
 * Click to seek, drag the edge of a cut to adjust it, wheel to zoom.
 */
export function Timeline({
  asset,
  operations,
  onSeek,
  onAdjust,
}: {
  asset: AssetView;
  operations: OperationView[];
  onSeek: (seconds: number) => void;
  onAdjust: (operationId: number, startMs: number, endMs: number) => void;
}) {
  const { t } = useTranslation();
  const canvas = useRef<HTMLCanvasElement>(null);
  const scene = useRef<Scene | null>(null);
  // The latest callbacks, without restarting the drawing loop when they change.
  const callbacks = useRef({ onSeek, onAdjust });
  useEffect(() => {
    callbacks.current = { onSeek, onAdjust };
  }, [onSeek, onAdjust]);

  // New operations are drawn in the next frame; the view is kept.
  useEffect(() => {
    const state = scene.current;
    if (state === null || state.asset.id !== asset.id) return;
    state.operations = operations;
    state.asset = asset;
    state.dirty = true;
  }, [asset, operations]);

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
    const state: Scene = {
      asset,
      operations,
      view: fitView(asset.durationMs, Math.max(1, element.clientWidth)),
      width: Math.max(1, element.clientWidth),
      height: Math.max(1, element.clientHeight),
      waveform: null,
      sprite: null,
      drag: null,
      dirty: true,
      lastPlayheadX: -1,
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
      state.width = Math.max(1, element.clientWidth);
      state.height = Math.max(1, element.clientHeight);
      element.width = Math.round(state.width * ratio);
      element.height = Math.round(state.height * ratio);
      context?.setTransform(ratio, 0, 0, ratio, 0, 0);
      state.view = clampView(state.view, state.asset.durationMs, state.width);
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
    const requestWaveform = (): void => {
      if (!state.asset.analysed) return;
      const key = `${Math.round(state.view.startMs)}:${state.view.msPerPixel}:${state.width}`;
      if (key === wanted) return;
      wanted = key;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        const start = state.view.startMs;
        const end = Math.min(state.asset.durationMs, timeAt(state.view, state.width));
        void fetchWaveform(state.asset.id, start, end, state.width).then((result) => {
          if (disposed || result === null) return;
          state.waveform = result;
          state.dirty = true;
        });
      }, 80);
    };

    let frame = 0;
    const tick = (): void => {
      const playheadMs = playhead.seconds * 1000;
      // Follow the playhead while it plays, unless the user is dragging.
      if (state.drag === null && Math.round(xAt(state.view, playheadMs)) !== state.lastPlayheadX) {
        const next = reveal(state.view, playheadMs, state.asset.durationMs, state.width);
        state.view = next;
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

    const position = (event: MouseEvent): number =>
      event.clientX - element.getBoundingClientRect().left;
    const cuts = (): OperationView[] =>
      visibleRegions(state.operations, state.view, state.width).filter(
        (operation) => operation.kind === "cut" && operation.state !== "rejected",
      );

    const onWheel = (event: WheelEvent): void => {
      event.preventDefault();
      if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
        const pixels = event.deltaX !== 0 ? event.deltaX : event.deltaY;
        state.view = scrollBy(state.view, pixels, state.asset.durationMs, state.width);
      } else {
        state.view = zoomAt(
          state.view,
          event.deltaY > 0 ? ZOOM_STEP : 1 / ZOOM_STEP,
          position(event),
          state.asset.durationMs,
          state.width,
        );
      }
      state.dirty = true;
    };
    const onPointerDown = (event: PointerEvent): void => {
      if (event.button !== 0) return;
      const x = position(event);
      const edge = edgeAt(cuts(), state.view, x);
      if (edge === null) {
        callbacks.current.onSeek(Math.max(0, timeAt(state.view, x)) / 1000);
        return;
      }
      const operation = state.operations.find((candidate) => candidate.id === edge.id);
      if (operation === undefined) return;
      state.drag = { ...edge, startMs: operation.startMs, endMs: operation.endMs };
      element.setPointerCapture(event.pointerId);
    };
    const onPointerMove = (event: PointerEvent): void => {
      const x = position(event);
      if (state.drag === null) {
        element.style.cursor = edgeAt(cuts(), state.view, x) === null ? "default" : "ew-resize";
        return;
      }
      const moved = dragEdge(
        state.drag,
        state.drag.edge,
        timeAt(state.view, x),
        state.asset.durationMs,
      );
      state.drag = { ...state.drag, startMs: moved.startMs, endMs: moved.endMs };
      state.dirty = true;
    };
    const onPointerUp = (event: PointerEvent): void => {
      const drag = state.drag;
      if (drag === null) return;
      state.drag = null;
      state.dirty = true;
      element.releasePointerCapture(event.pointerId);
      const before = state.operations.find((candidate) => candidate.id === drag.id);
      if (
        before !== undefined &&
        (before.startMs !== drag.startMs || before.endMs !== drag.endMs)
      ) {
        callbacks.current.onAdjust(drag.id, drag.startMs, drag.endMs);
      }
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    element.addEventListener("pointerdown", onPointerDown);
    element.addEventListener("pointermove", onPointerMove);
    element.addEventListener("pointerup", onPointerUp);
    element.addEventListener("pointercancel", onPointerUp);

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
      scene.current = null;
    };
    // The scene is rebuilt only for another asset or when its derived files
    // arrive; operations and callbacks are picked up through refs.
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
        aria-label={t("timeline.canvas", { file: asset.fileName, cuts: accepted, suggested })}
        title={t("timeline.help")}
        className="min-w-0 flex-1 rounded-sm"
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
