import { beforeEach, describe, expect, it, vi } from "vitest";

import { newCaptionLayerStats, type CaptionLayerHandle } from "@/features/captions/CaptionLayer";

import { ClipStage, FAILED_LAYER, type ClipLayers } from "./clipStage";
import type { PlayClip } from "./sequencePlayback";

vi.mock("@/lib/backend");

/** A video of jsdom with what the stage reads of a real one. */
function video(width: number, height: number): HTMLVideoElement {
  const element = document.createElement("video");
  Object.defineProperty(element, "videoWidth", { value: width });
  Object.defineProperty(element, "videoHeight", { value: height });
  Object.defineProperty(element, "currentTime", { value: 0, writable: true });
  Object.assign(element, {
    requestVideoFrameCallback: () => 1,
    cancelVideoFrameCallback: () => undefined,
  });
  return element;
}

function clip(fps: number): PlayClip {
  return {
    index: 3,
    clipId: 30,
    assetId: 1,
    url: "http://stream.localhost/proxy",
    fps,
    startUs: 0,
    endUs: 4_000_000,
    skips: [],
    firstFrame: 0,
    lastFrame: fps * 4 - 1,
  };
}

function layers(overrides: Partial<ClipLayers> = {}): ClipLayers {
  return {
    clipId: 30,
    startUs: 0,
    endUs: 4_000_000,
    captions: null,
    frame: {
      aspect: 406 / 720,
      output: { width: 406, height: 720 },
      windows: [],
      colour: null,
    },
    voiceUrl: null,
    effects: [],
    exportShiftUs: 0,
    ...overrides,
  };
}

describe("ClipStage", () => {
  let parts: ConstructorParameters<typeof ClipStage>[0];
  let shown: number[];

  beforeEach(() => {
    shown = [];
    const captions: CaptionLayerHandle = {
      show: (mediaTime) => shown.push(mediaTime),
      capture: () => Promise.reject(new Error("not in this test")),
      load: () => Promise.resolve(),
    };
    parts = {
      container: document.createElement("div"),
      clipBox: document.createElement("div"),
      video: video(1080, 1920),
      colour: document.createElement("canvas"),
      voice: document.createElement("audio"),
      captions: () => captions,
      stats: newCaptionLayerStats(),
      onColourError: vi.fn(),
    };
  });

  it("puts a 9:16 clip where the export puts it: 406 pixels from 436 in 1280 × 720", async () => {
    const stage = new ClipStage(parts);
    stage.setLayers(() => layers());
    stage.setBox({ left: 0, top: 0, width: 1280, height: 720 }, { width: 1280, height: 720 });
    await stage.prepare(clip(30), 0);
    expect(parts.clipBox.style.left).toBe("436px");
    expect(parts.clipBox.style.width).toBe("406px");
    expect(parts.clipBox.style.height).toBe("720px");
    stage.destroy();
  });

  it("draws the subtitles of the frame on screen after a seek, not of the next one", async () => {
    const stage = new ClipStage(parts);
    stage.setLayers(() => layers());
    stage.setBox({ left: 0, top: 0, width: 1280, height: 720 }, { width: 1280, height: 720 });
    await stage.prepare(clip(30), 0);
    shown.length = 0;
    // A seek lands in the middle of frame 31 of a clip of 30 fps.
    parts.video.currentTime = 1.05;
    parts.video.dispatchEvent(new Event("seeked"));
    expect(shown.at(-1)).toBeCloseTo(31 / 30, 9);
    stage.destroy();
  });

  it("marks a voice that cannot load as failed, never as the clip", async () => {
    const stage = new ClipStage(parts);
    stage.setLayers(() => layers({ voiceUrl: "http://stream.localhost/sem-arquivo" }));
    const ready = stage.prepare(clip(30), 0);
    parts.voice.dispatchEvent(new Event("error"));
    await ready;
    expect(stage.tags().voice).toBe(FAILED_LAYER);
    expect(stage.tags().picture).toBe(3);
    stage.destroy();
  });

  it("marks a colour table that cannot be read as failed, and says so", async () => {
    vi.stubGlobal("fetch", () => Promise.reject(new Error("sem tabela")));
    const stage = new ClipStage(parts);
    stage.setLayers(() =>
      layers({
        frame: {
          aspect: 16 / 9,
          output: { width: 1280, height: 720 },
          windows: [],
          colour: { url: "http://stream.localhost/tabela-que-falha", size: 33 },
        },
      }),
    );
    await stage.prepare(clip(30), 0);
    expect(stage.tags().colour).toBe(FAILED_LAYER);
    expect(parts.onColourError).toHaveBeenCalled();
    vi.unstubAllGlobals();
    stage.destroy();
  });
});
