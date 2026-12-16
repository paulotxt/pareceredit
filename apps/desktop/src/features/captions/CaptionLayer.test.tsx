import { render } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { CaptionLayer } from "./CaptionLayer";

vi.mock("@/lib/backend");

/** A worker that only records what it is sent. */
class FakeWorker {
  static made: FakeWorker[] = [];
  terminated = false;
  onerror: ((event: ErrorEvent) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  constructor() {
    FakeWorker.made.push(this);
  }
  postMessage(): void {}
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
