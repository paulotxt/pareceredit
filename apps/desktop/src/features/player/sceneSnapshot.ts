/**
 * Pictures of scenes of the engine of the subtitles, drawn by its worker:
 * the texts of the overlays of the sequence (ADR 0031, item 14). The worker
 * starts with the first picture asked for and draws with the built-in fonts,
 * the ones the export draws the same texts with.
 */

import type { EngineReply, EngineRequest } from "@/features/captions/engine.worker";
import { BUILTIN_FONT_URLS, ENGINE_WASM_URL } from "@/features/captions/engineAssets";

import type { DrawScene } from "./sequenceOverlayLayer";

export interface SceneDrawer {
  draw: DrawScene;
  dispose(): void;
}

export function sceneDrawer(): SceneDrawer {
  let worker: Worker | null = null;
  let next = 0;
  const waiting = new Map<
    string,
    { resolve: (bitmap: ImageBitmap) => void; reject: (error: Error) => void }
  >();
  const failAll = (message: string) => {
    for (const { reject } of waiting.values()) reject(new Error(message));
    waiting.clear();
  };
  const start = (): Worker => {
    const made = new Worker(new URL("../captions/engine.worker.ts", import.meta.url), {
      type: "module",
    });
    made.onerror = (event: ErrorEvent) =>
      failAll(event.message || "the subtitle engine did not start");
    made.onmessage = (event: MessageEvent<EngineReply>) => {
      const reply = event.data;
      if (reply.type === "snapshot") {
        waiting.get(reply.id)?.resolve(reply.bitmap);
        waiting.delete(reply.id);
      } else if (reply.type === "error") {
        failAll(reply.message);
      }
    };
    const init: EngineRequest = {
      type: "init",
      canvas: null,
      wasmUrl: ENGINE_WASM_URL,
      fontUrls: [...BUILTIN_FONT_URLS],
    };
    made.postMessage(init);
    return made;
  };
  return {
    draw: (json, width, height) => {
      if (typeof Worker === "undefined" || typeof OffscreenCanvas === "undefined") {
        return Promise.reject(new Error("this window cannot draw a text apart"));
      }
      worker ??= start();
      next += 1;
      const id = `texto-${next}`;
      const request: EngineRequest = { type: "snapshot", id, json, width, height, atUs: 0 };
      const answer = new Promise<ImageBitmap>((resolve, reject) =>
        waiting.set(id, { resolve, reject }),
      );
      worker.postMessage(request);
      return answer;
    },
    dispose: () => {
      failAll("the preview was closed");
      worker?.terminate();
      worker = null;
    },
  };
}
