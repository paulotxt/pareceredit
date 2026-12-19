import { describe, expect, it, vi } from "vitest";

import { pictureBox, type PreviewOverlay, SequenceOverlayLayer } from "./sequenceOverlayLayer";

function overlay(id: number, extra: Partial<PreviewOverlay>): PreviewOverlay {
  return {
    id,
    startUs: 1_000_000,
    endUs: 3_000_000,
    fadeInUs: 400_000,
    fadeOutUs: 250_000,
    x: 0.5,
    y: 0.5,
    width: 0.25,
    opacity: 0.8,
    layer: 1,
    image: null,
    scene: null,
    ...extra,
  };
}

const picture = {
  aspect: 1,
  name: "logo.png",
  path: "C:\\logo.png",
  missing: false,
  url: "asset://logo",
};

describe("the layer of the overlays of the sequence", () => {
  it("puts a picture on the pixels of the export", () => {
    // A picture of 128 × 72 at a quarter of a frame of 640 × 360, centred:
    // 160 × 90, the corner on the even row under 135.
    expect(pictureBox({ x: 0.5, y: 0.5, width: 0.25 }, 72 / 128, 640, 360)).toEqual({
      left: 240,
      top: 134,
      width: 160,
      height: 90,
    });
    // The default corner of a new picture: 0.88 and 0.12 of a frame of
    // 1920 × 1080, a width of 0.18 (346 px) of a square picture.
    expect(pictureBox({ x: 0.88, y: 0.12, width: 0.18 }, 1, 1920, 1080)).toEqual({
      left: 1516,
      top: -44,
      width: 346,
      height: 346,
    });
  });

  it("sets the opacity of each frame on the clock of the export", () => {
    const host = document.createElement("div");
    const layer = new SequenceOverlayLayer(host, vi.fn(), vi.fn());
    layer.setOverlays([overlay(7, { image: picture })], [30, 1], [320, 180]);
    const element = host.querySelector<HTMLElement>("[data-overlay-id='7']");
    expect(element?.tagName).toBe("IMG");
    expect(element?.style.display).toBe("none");
    // Frame 30 of the program: the first of the fade in.
    layer.frameAt(1);
    expect(element?.style.display).toBe("block");
    expect(Number(element?.style.opacity)).toBeCloseTo((0.8 * (0.5 / 30)) / 0.4, 6);
    layer.frameAt(2);
    expect(Number(element?.style.opacity)).toBeCloseTo(0.8, 6);
    // The picture is placed by its centre and the width of the frame; its
    // height follows its proportions in a frame of 16:9.
    expect(element?.style.left).toBe("37.5%");
    expect(element?.style.width).toBe("25%");
    expect(parseFloat(element?.style.height ?? "")).toBeCloseTo(((0.25 * 320) / 180) * 100, 3);
    layer.frameAt(3);
    expect(element?.style.display).toBe("none");
  });

  it("draws a text from its scene over the whole frame, above the lower layers", async () => {
    const host = document.createElement("div");
    const bitmap = {} as ImageBitmap;
    const draw = vi.fn().mockResolvedValue(bitmap);
    const layer = new SequenceOverlayLayer(host, draw, vi.fn());
    layer.setOverlays(
      [overlay(1, { image: picture, layer: 0 }), overlay(2, { scene: "{}", layer: 2 })],
      [30, 1],
      [320, 180],
    );
    expect(draw).toHaveBeenCalledWith("{}", 320, 180);
    const text = host.querySelector<HTMLCanvasElement>("[data-overlay-id='2']");
    expect(text?.tagName).toBe("CANVAS");
    expect(text?.style.width).toBe("100%");
    expect(text?.style.zIndex).toBe("2");
    expect(host.lastElementChild).toBe(text);
    await Promise.resolve();
    layer.dispose();
    expect(host.childElementCount).toBe(0);
  });
});
