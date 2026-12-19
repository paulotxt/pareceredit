import { act, render } from "@testing-library/react";
import { createRef, StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { CaptionLayer, newCaptionLayerStats, type CaptionLayerHandle } from "./CaptionLayer";

vi.mock("@/lib/backend");

/** A worker that only records what it is sent. */
class FakeWorker {
  static made: FakeWorker[] = [];
  terminated = false;
  onerror: ((event: ErrorEvent) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  sent: { type: string; tag?: number }[] = [];
  constructor() {
    FakeWorker.made.push(this);
  }
  postMessage(message: { type: string; tag?: number }): void {
    this.sent.push(message);
  }
  reply(data: unknown): void {
    this.onmessage?.({ data } as MessageEvent);
  }
  terminate(): void {
    this.terminated = true;
  }
}

describe("CaptionLayer", () => {
  const handedOver = new WeakSet<HTMLCanvasElement>();

  beforeEach(() => {
    FakeWorker.made = [];
    vi.stubGlobal("Worker", FakeWorker);
    // Like the browser: a canvas can be handed over to a worker only once.
    Object.defineProperty(HTMLCanvasElement.prototype, "transferControlToOffscreen", {
      configurable: true,
      value(this: HTMLCanvasElement) {
        if (handedOver.has(this)) {
          throw new DOMException(
            "Cannot transfer control from a canvas for more than one time.",
            "InvalidStateError",
          );
        }
        handedOver.add(this);
        return {};
      },
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    Reflect.deleteProperty(HTMLCanvasElement.prototype, "transferControlToOffscreen");
  });

  it("survives the double effects of StrictMode with one live canvas and worker", () => {
    const { container } = render(
      <StrictMode>
        <CaptionLayer captions={null} fontUrls={[]} />
      </StrictMode>,
    );
    expect(container.querySelectorAll("canvas")).toHaveLength(1);
    expect(FakeWorker.made.filter((worker) => !worker.terminated)).toHaveLength(1);
  });

  it("loads a scene once the engine confirms its tag, and counts on its own", async () => {
    const layer = createRef<CaptionLayerHandle>();
    const stats = newCaptionLayerStats();
    render(<CaptionLayer ref={layer} fontUrls={[]} stats={stats} />);
    const worker = FakeWorker.made.at(-1);
    if (worker === undefined || layer.current === null) throw new Error("no layer");
    let loaded = false;
    const scene = {
      scene: "{}",
      width: 1280,
      height: 720,
      frameRate: [30, 1] as [number, number],
      keptFrames: [],
    };
    const done = layer.current.load(scene, 7).then(() => {
      loaded = true;
    });
    expect(worker.sent.at(-1)).toMatchObject({ type: "scene", tag: 7 });
    // Another tag confirms nothing.
    await act(async () => worker.reply({ type: "scene", tag: 6 }));
    expect(loaded).toBe(false);
    await act(async () => worker.reply({ type: "scene", tag: 7 }));
    await done;
    expect(loaded).toBe(true);
    worker.reply({
      type: "frame",
      atUs: 0,
      tag: 7,
      changed: true,
      visible: true,
      renderMs: 1,
    });
    expect(stats).toMatchObject({ frames: 1, drawnTag: 7, visible: 1 });
  });

  it("does not leave a load waiting on an engine that could not start", async () => {
    const layer = createRef<CaptionLayerHandle>();
    render(<CaptionLayer ref={layer} fontUrls={[]} stats={newCaptionLayerStats()} />);
    const worker = FakeWorker.made.at(-1);
    if (worker === undefined || layer.current === null) throw new Error("no layer");
    const done = layer.current.load(null, 3);
    worker.reply({ type: "error", message: "no wasm" });
    await expect(done).resolves.toBeUndefined();
  });

  it("makes a new canvas and worker when the fonts change", () => {
    const { container, rerender } = render(<CaptionLayer captions={null} fontUrls={[]} />);
    const first = container.querySelector("canvas");
    rerender(<CaptionLayer captions={null} fontUrls={["blob:font"]} />);
    const canvases = container.querySelectorAll("canvas");
    expect(canvases).toHaveLength(1);
    expect(canvases[0]).not.toBe(first);
    expect(FakeWorker.made.filter((worker) => !worker.terminated)).toHaveLength(1);
  });
});
