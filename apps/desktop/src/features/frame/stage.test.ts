import { describe, expect, it } from "vitest";

import { exportFitBox, fitBox, playerFrameOf, WHOLE, windowPlacement } from "./stage";
import type { Frame } from "./types";

const frame = (overrides: Partial<Frame>): Frame => ({
  assetId: 1,
  preset: "original",
  sourceWidth: 1920,
  sourceHeight: 1080,
  format: null,
  facesAvailable: false,
  effectiveAspect: null,
  outputWidth: 1920,
  outputHeight: 1080,
  formatUpscale: null,
  holds: [],
  zooms: [],
  windows: [],
  colour: null,
  colourTableUrl: null,
  colourTableSize: 0,
  missingLut: null,
  hdr: false,
  ...overrides,
});

describe("exportFitBox", () => {
  const format = { width: 1280, height: 720 };
  it("puts a 9:16 clip where the pad of the export puts it", () => {
    // 406 × 720 in 1280 × 720: the offset 437 rounds down to 436 (S14-A3).
    expect(
      exportFitBox({ left: 0, top: 0, width: 1280, height: 720 }, format, {
        width: 406,
        height: 720,
      }),
    ).toEqual({
      left: 436,
      top: 0,
      width: 406,
      height: 720,
    });
    // 1080 × 1920 is scaled to 405, then to the even 404, at 438.
    expect(
      exportFitBox({ left: 0, top: 0, width: 1280, height: 720 }, format, {
        width: 1080,
        height: 1920,
      }),
    ).toEqual({ left: 438, top: 0, width: 404, height: 720 });
  });

  it("fills the format with a clip of its shape, and scales to the box on screen", () => {
    expect(
      exportFitBox({ left: 10, top: 5, width: 640, height: 360 }, format, {
        width: 1920,
        height: 1080,
      }),
    ).toEqual({
      left: 10,
      top: 5,
      width: 640,
      height: 360,
    });
    expect(
      exportFitBox({ left: 0, top: 0, width: 640, height: 360 }, format, {
        width: 406,
        height: 720,
      }),
    ).toEqual({
      left: 218,
      top: 0,
      width: 203,
      height: 360,
    });
  });
});

describe("fitBox", () => {
  it("fits a 9:16 picture in a 16:9 sequence with bars on the sides", () => {
    const box = fitBox(1280, 720, 9 / 16);
    expect(box.height).toBe(720);
    expect(box.width).toBeCloseTo(405);
    expect(box.left).toBeCloseTo((1280 - 405) / 2);
    expect(box.top).toBe(0);
  });

  it("fits a wide picture in a tall one with bars above and below", () => {
    expect(fitBox(1080, 1920, 16 / 9)).toEqual({
      left: 0,
      top: (1920 - 607.5) / 2,
      width: 1080,
      height: 607.5,
    });
  });

  it("fills a box of the same proportions and gives nothing for no size", () => {
    expect(fitBox(640, 360, 16 / 9)).toEqual({ left: 0, top: 0, width: 640, height: 360 });
    expect(fitBox(0, 360, 16 / 9).width).toBe(0);
    expect(fitBox(640, 360, 0).width).toBe(0);
  });
});

describe("windowPlacement", () => {
  it("shows the whole picture at the size of the box", () => {
    const box = { left: 10, top: 20, width: 640, height: 360 };
    expect(windowPlacement(box, 1920, 1080, WHOLE)).toEqual({
      width: 640,
      height: 360,
      x: 10,
      y: 20,
      scale: 1,
    });
  });

  it("puts the window of a quarter on the box", () => {
    const box = { left: 0, top: 0, width: 400, height: 400 };
    const shown = { atUs: 0, x: 0.5, y: 0.25, width: 0.25, height: 0.25 };
    const placement = windowPlacement(box, 1000, 1000, shown);
    expect(placement.scale).toBe(4);
    // The left edge of the window lands on the left edge of the box.
    expect(placement.x + shown.x * placement.width * placement.scale).toBe(0);
    expect(placement.y + shown.y * placement.height * placement.scale).toBe(0);
  });
});

describe("playerFrameOf", () => {
  const key = { atUs: 0, x: 0.2, y: 0, width: 0.3, height: 1 };

  it("changes nothing without a window or a colour", () => {
    expect(playerFrameOf(frame({}), false)).toBeNull();
    expect(playerFrameOf(null, false)).toBeNull();
  });

  it("gives the output proportions and the windows", () => {
    const shown = playerFrameOf(
      frame({ outputWidth: 1080, outputHeight: 1920, windows: [key] }),
      false,
    );
    expect(shown).toEqual({
      aspect: 1080 / 1920,
      output: { width: 1080, height: 1920 },
      windows: [key],
      colour: null,
    });
  });

  it("shows the whole source with its colour when asked", () => {
    const shown = playerFrameOf(
      frame({
        outputWidth: 1080,
        outputHeight: 1920,
        windows: [key],
        colourTableUrl: "x://table",
        colourTableSize: 33,
      }),
      true,
    );
    expect(shown).toEqual({
      aspect: 1920 / 1080,
      output: { width: 1920, height: 1080 },
      windows: [],
      colour: { url: "x://table", size: 33 },
    });
  });
});
