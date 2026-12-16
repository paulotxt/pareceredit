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
}

/** The non-transparent part of the layer, and the output time it shows. */
export type CaptionCapture = Omit<Extract<EngineReply, { type: "capture" }>, "type">;

/** What the layer did, for the measurements of the probes. */
export const captionLayerStats = {
  ready: false,
  frames: 0,
  redrawn: 0,
  visible: 0,
  /** Time the worker took for each frame it redrew, newest last. */
  renderMs: [] as number[],
  /** Output time of each frame the worker drew, newest last. */
  drawnAtUs: [] as (number | null)[],
};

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
  ref,
}: {
  captions: CaptionsView | null;
  /** Fonts the user imported, besides those that ship with the app. */
  fontUrls: readonly string[];
  ref?: Ref<CaptionLayerHandle>;
}) {
  const host = useRef<HTMLDivElement>(null);
  const worker = useRef<Worker | null>(null);
  const current = useRef(captions);
  const lastTime = useRef<number | null>(null);
  const captures = useRef<((capture: CaptionCapture) => void)[]>([]);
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

  useImperativeHandle(ref, () => ({ show, capture }));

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
    engine.onerror = (event: ErrorEvent) => {
      reportFailure("captionEngine", event.message || "the subtitle engine did not start");
    };
    engine.onmessage = (event: MessageEvent<EngineReply>) => {
      const reply = event.data;
      if (reply.type === "ready") {
        captionLayerStats.ready = true;
      } else if (reply.type === "capture") {
        captures.current.shift()?.(reply);
      } else if (reply.type === "error") {
        reportFailure("captionEngine", reply.message);
      } else if (reply.type === "frame") {
        captionLayerStats.frames += 1;
        if (reply.changed) {
          captionLayerStats.redrawn += 1;
          record(captionLayerStats.renderMs, reply.renderMs);
        }
        if (reply.visible) captionLayerStats.visible += 1;
        record(captionLayerStats.drawnAtUs, reply.atUs);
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
    return () => {
      engine.terminate();
      element.remove();
      worker.current = null;
      captionLayerStats.ready = false;
    };
    // The worker is made again only when the fonts change.
  }, [fontsKey]);

  // A new scene (another template, an edit, a cut) is drawn at once.
  useEffect(() => {
    current.current = captions;
    post({
      type: "scene",
      json: captions?.scene ?? null,
      width: Math.max(1, captions?.width ?? 1),
      height: Math.max(1, captions?.height ?? 1),
    });
    if (lastTime.current !== null) show(lastTime.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [captions, fontsKey]);

  // The canvas itself is made by the worker effect above.
  return <div ref={host} className="pointer-events-none absolute inset-0" />;
}
