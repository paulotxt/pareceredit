import { useEffect, useImperativeHandle, useRef, type Ref } from "react";

import type { CaptionsView } from "@/lib/types";
import { reportFailure } from "@/lib/backend";

import { BUILTIN_FONT_URLS, ENGINE_WASM_URL } from "./engineAssets";
import type { EngineReply, EngineRequest } from "./engine.worker";
import { frameStartMicros, outputFrame } from "./timing";

export interface CaptionLayerHandle {
  /** Shows the subtitles of the source frame presented at `mediaTime` seconds. */
  show: (mediaTime: number) => void;
  /** The pixels the layer shows now, for the measurements of the probes. */
  capture: () => Promise<CaptionCapture>;
  /**
   * Draws `captions` from now on, named by `tag`, for a layer given no
   * `captions` prop (the stages of the sequence, ADR 0027, item 3).
   * Resolved once the engine has the scene, or could not start.
   */
  load: (captions: CaptionScene | null, tag: number) => Promise<void>;
}

/** What the layer reads of the subtitles of a video or of a clip. */
export type CaptionScene = Pick<
  CaptionsView,
  "scene" | "width" | "height" | "frameRate" | "keptFrames"
>;

/** The non-transparent part of the layer, and the output time it shows. */
export type CaptionCapture = Omit<Extract<EngineReply, { type: "capture" }>, "type">;

/** What a layer did, for the measurements of the probes. */
export interface CaptionLayerStats {
  ready: boolean;
  frames: number;
  redrawn: number;
  visible: number;
  /** Time the worker took for each frame it redrew, newest last. */
  renderMs: number[];
  /** Output time of each frame the worker drew, newest last. */
  drawnAtUs: (number | null)[];
  /** The tag of the scene of each frame of `drawnAtUs`. */
  drawnTags: number[];
  /** The tag of the scene of the last frame drawn. */
  drawnTag: number;
}

export function newCaptionLayerStats(): CaptionLayerStats {
  return {
    ready: false,
    frames: 0,
    redrawn: 0,
    visible: 0,
    renderMs: [],
    drawnAtUs: [],
    drawnTags: [],
    drawnTag: 0,
  };
}

/** The statistics of the layers given none of their own (the player of one video). */
export const captionLayerStats: CaptionLayerStats = newCaptionLayerStats();

/** Keeps the lists of the statistics from growing without end. */
const STATS_LIMIT = 10_000;

function record<T>(list: T[], value: T): void {
  list.push(value);
  if (list.length > STATS_LIMIT) list.splice(0, list.length - STATS_LIMIT);
}

function supported(): boolean {
  return (
    typeof Worker !== "undefined" &&
    typeof HTMLCanvasElement !== "undefined" &&
    "transferControlToOffscreen" in HTMLCanvasElement.prototype
  );
}

/**
 * The subtitles over the player, drawn by the same engine as the export, at
 * the size of the export and scaled by the page. The engine runs in a
 * worker, so drawing never holds up the page.
 */
export function CaptionLayer({
  captions,
  fontUrls,
  stats = captionLayerStats,
  ref,
}: {
  /** The subtitles to draw; left out, they are given by `load`. */
  captions?: CaptionScene | null;
  /** Fonts the user imported, besides those that ship with the app. */
  fontUrls: readonly string[];
  /** Where the layer counts what it draws. */
  stats?: CaptionLayerStats;
  ref?: Ref<CaptionLayerHandle>;
}) {
  const host = useRef<HTMLDivElement>(null);
  const worker = useRef<Worker | null>(null);
  const current = useRef<CaptionScene | null>(captions ?? null);
  const lastTime = useRef<number | null>(null);
  const captures = useRef<((capture: CaptionCapture) => void)[]>([]);
  /** The loads waiting for the engine to confirm their scene, by tag. */
  const loads = useRef(new Map<number, () => void>());
  const statsNow = useRef(stats);
  useEffect(() => {
    statsNow.current = stats;
  }, [stats]);
  const fontsKey = fontUrls.join("\n");

  const post = (request: EngineRequest, transfer: Transferable[] = []): void => {
    worker.current?.postMessage(request, transfer);
  };
  const show = (mediaTime: number): void => {
    lastTime.current = mediaTime;
    const view = current.current;
    if (view === null || view.scene === null) {
      post({ type: "frame", atUs: null });
      return;
    }
    const rate = view.frameRate;
    const frame = outputFrame(view.keptFrames, mediaTime, rate[0] / rate[1]);
    post({ type: "frame", atUs: frame === null ? null : frameStartMicros(frame, rate) });
  };

  const capture = (): Promise<CaptionCapture> =>
    new Promise((resolve) => {
      captures.current.push(resolve);
      post({ type: "capture" });
    });

  const setScene = (scene: CaptionScene | null, tag: number): void => {
    current.current = scene;
    post({
      type: "scene",
      json: scene?.scene ?? null,
      width: Math.max(1, scene?.width ?? 1),
      height: Math.max(1, scene?.height ?? 1),
      tag,
    });
  };

  const load = (scene: CaptionScene | null, tag: number): Promise<void> =>
    new Promise((resolve) => {
      // Without an engine (no OffscreenCanvas) there is nothing to wait for.
      if (worker.current === null) {
        current.current = scene;
        resolve();
        return;
      }
      loads.current.get(tag)?.();
      loads.current.set(tag, resolve);
      setScene(scene, tag);
    });

  useImperativeHandle(ref, () => ({ show, capture, load }));

  // One worker per set of fonts: a new font needs a new engine.
  useEffect(() => {
    const parent = host.current;
    if (parent === null || !supported()) return;
    // A canvas can be handed over to a worker only once, so each worker gets
    // a canvas of its own, made here and removed with the worker. Reusing the
    // rendered element threw when React ran this effect twice on it (the
    // development mode does that on every mount) and the error took down the
    // whole app.
    const element = document.createElement("canvas");
    element.setAttribute("aria-hidden", "true");
    element.dataset.testid = "caption-layer";
    element.className = "pointer-events-none absolute inset-0 h-full w-full";
    parent.appendChild(element);
    const engine = new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module" });
    let started = false;
    // An engine that could not start confirms nothing: the loads waiting on
    // it go on without subtitles, and the error says why.
    const release = (): void => {
      for (const resolve of loads.current.values()) resolve();
      loads.current.clear();
    };
    engine.onerror = (event: ErrorEvent) => {
      reportFailure("captionEngine", event.message || "the subtitle engine did not start");
      release();
    };
    engine.onmessage = (event: MessageEvent<EngineReply>) => {
      const reply = event.data;
      const counts = statsNow.current;
      if (reply.type === "ready") {
        started = true;
        counts.ready = true;
      } else if (reply.type === "scene") {
        const resolve = loads.current.get(reply.tag);
        loads.current.delete(reply.tag);
        resolve?.();
      } else if (reply.type === "capture") {
        captures.current.shift()?.(reply);
      } else if (reply.type === "error") {
        reportFailure("captionEngine", reply.message);
        if (!started) release();
      } else if (reply.type === "frame") {
        counts.frames += 1;
        counts.drawnTag = reply.tag;
        if (reply.changed) {
          counts.redrawn += 1;
          record(counts.renderMs, reply.renderMs);
        }
        if (reply.visible) counts.visible += 1;
        record(counts.drawnAtUs, reply.atUs);
        record(counts.drawnTags, reply.tag);
      }
    };
    const offscreen = element.transferControlToOffscreen();
    worker.current = engine;
    post(
      {
        type: "init",
        canvas: offscreen,
        wasmUrl: ENGINE_WASM_URL,
        fontUrls: [...BUILTIN_FONT_URLS, ...fontsKey.split("\n").filter((url) => url !== "")],
      },
      [offscreen],
    );
    // A new engine has no scene: the one shown so far is given to it again.
    if (captions === undefined) setScene(current.current, statsNow.current.drawnTag);
    return () => {
      engine.terminate();
      element.remove();
      worker.current = null;
      statsNow.current.ready = false;
      release();
    };
    // The worker is made again only when the fonts change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fontsKey]);

  // A new scene (another template, an edit, a cut) is drawn at once.
  useEffect(() => {
    if (captions === undefined) return;
    setScene(captions, 0);
    if (lastTime.current !== null) show(lastTime.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [captions, fontsKey]);

  // The canvas itself is made by the worker effect above.
  return <div ref={host} className="pointer-events-none absolute inset-0" />;
}
