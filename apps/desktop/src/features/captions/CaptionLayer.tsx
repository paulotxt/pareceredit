import { useEffect, useImperativeHandle, useRef, type Ref } from "react";

import type { CaptionsView } from "@/lib/types";
import { useAppStore } from "@/store/app";

import { BUILTIN_FONT_URLS, ENGINE_WASM_URL } from "./engineAssets";
import type { EngineReply, EngineRequest } from "./engine.worker";
import { frameStartMicros, outputFrame } from "./timing";

export interface CaptionLayerHandle {
  /** Shows the subtitles of the source frame presented at `mediaTime` seconds. */
  show: (mediaTime: number) => void;
}

/** What the layer did with the last frames, for the measurements of the probes. */
export const captionLayerStats = { frames: 0, redrawn: 0, visible: 0 };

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
  const canvas = useRef<HTMLCanvasElement>(null);
  const worker = useRef<Worker | null>(null);
  const current = useRef(captions);
  const lastTime = useRef<number | null>(null);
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

  useImperativeHandle(ref, () => ({ show }));

  // One worker per set of fonts: a new font needs a new engine.
  useEffect(() => {
    const element = canvas.current;
    if (element === null || !supported()) return;
    const engine = new Worker(new URL("./engine.worker.ts", import.meta.url), { type: "module" });
    engine.onmessage = (event: MessageEvent<EngineReply>) => {
      const reply = event.data;
      if (reply.type === "error") {
        useAppStore
          .getState()
          .notify({ kind: "error", code: "captionEngine", detail: reply.message });
      } else if (reply.type === "frame") {
        captionLayerStats.frames += 1;
        if (reply.changed) captionLayerStats.redrawn += 1;
        if (reply.visible) captionLayerStats.visible += 1;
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
      worker.current = null;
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

  return (
    <canvas
      // A new element per worker: a canvas can be handed over only once.
      key={fontsKey}
      ref={canvas}
      aria-hidden
      data-testid="caption-layer"
      className="pointer-events-none absolute inset-0 h-full w-full"
    />
  );
}
