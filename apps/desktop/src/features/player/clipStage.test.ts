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
    atUs: 0,
    entry: null,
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
    overlays: [],
    removed: [],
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
      still: document.createElement("canvas"),
      colour: document.createElement("canvas"),
      voice: document.createElement("audio"),
      overlayHost: document.createElement("div"),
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

  it("shows a still image in place of its video while it waits in a dissolve, and the video again", () => {
    const stage = new ClipStage(parts);
    parts.video.style.width = "1080px";
    stage.setStill(true);
    expect(parts.video.style.visibility).toBe("hidden");
    expect(parts.still.style.display).toBe("block");
    expect(parts.still.width).toBe(1080);
    expect(parts.still.style.width).toBe("1080px");
    stage.setStill(false);
    expect(parts.video.style.visibility).toBe("");
    expect(parts.still.style.display).toBe("none");
    stage.destroy();
  });

  it("shows an overlay of the clip in its output time, past what the clip leaves out", async () => {
    const stage = new ClipStage(parts);
    // The clip starts at 2 s of its video, which has a cut [3 s, 4 s): the
    // logo is at [1 s, 2 s) of the output of the clip.
    const logo = {
      id: 7,
      startMs: 1000,
      endMs: 2000,
      trimMs: 0,
      fileMs: 0,
      image: true,
      x: 0.5,
      y: 0.25,
      width: 0.5,
      opacity: 0.8,
      layer: 1,
      aspect: 1,
      name: "logo.png",
      path: "C:/logo.png",
      missing: false,
      url: "http://stream.localhost/logo",
    };
    stage.setLayers(() =>
      layers({
        overlays: [logo],
        removed: [
          { start: 0, end: 2000 },
          { start: 3000, end: 4000 },
        ],
      }),
    );
    stage.setBox({ left: 0, top: 0, width: 1280, height: 720 }, { width: 1280, height: 720 });
    await stage.prepare(clip(30), 2);
    const box = parts.overlayHost.querySelector<HTMLElement>('[data-overlay="7"]');
    expect(box).not.toBeNull();
    // Half the width of a 406 × 720 picture, square: its height is a
    // fraction 406 / 2 / 720 of the picture.
    expect(box?.style.width).toBe("50%");
    expect(Number.parseFloat(box?.style.height ?? "")).toBeCloseTo((0.5 * 406 * 100) / 720, 3);
    expect(box?.style.opacity).toBe("0.8");
    const at = (seconds: number): string => {
      parts.video.currentTime = seconds;
      parts.video.dispatchEvent(new Event("seeked"));
      return box?.style.visibility ?? "";
    };
    // 2.5 s of the video is 0.5 s of the clip; 4.5 s is 1.5 s; 5.5 s is 2.5 s.
    expect(at(2.5)).toBe("hidden");
    expect(at(4.5)).toBe("visible");
    expect(at(5.5)).toBe("hidden");
    stage.destroy();
    expect(parts.overlayHost.children).toHaveLength(0);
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

  it("covers the jump of a cut with a still while the video plays under it, then shows the frame it got to", async () => {
    const stage = new ClipStage(parts);
    stage.setLayers(() => layers());
    stage.setBox({ left: 0, top: 0, width: 1280, height: 720 }, { width: 1280, height: 720 });
    await stage.prepare(clip(30), 0);
    parts.video.style.width = "1080px";
    shown.length = 0;
    expect(stage.cover(true)).toBe(true);
    expect(parts.still.style.display).toBe("block");
    // The video is not hidden: it plays on under the still (ADR 0031, item 19).
    expect(parts.video.style.visibility).toBe("");
    expect(stage.cover(true)).toBe(false);
    // The frame after the cut arrives under the still: its layers wait.
    parts.video.currentTime = 1.3;
    parts.video.dispatchEvent(new Event("seeked"));
    expect(shown).toHaveLength(0);
    expect(stage.cover(false)).toBe(true);
    expect(parts.still.style.display).toBe("none");
    expect(shown.at(-1)).toBeCloseTo(39 / 30, 9);
    expect(stage.cover(false)).toBe(false);
    stage.destroy();
  });

  it("does not cover a stage that is still for a transition", () => {
    const stage = new ClipStage(parts);
    stage.setStill(true);
    expect(stage.cover(true)).toBe(false);
    stage.setStill(false);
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
