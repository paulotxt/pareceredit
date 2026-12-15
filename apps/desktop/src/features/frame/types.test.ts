import { describe, expect, it } from "vitest";

import { frameFrom, isNeutral, NEUTRAL_COLOUR, windowAt, type WindowKey } from "./types";

const key = (atUs: number, x: number): WindowKey => ({ atUs, x, y: 0, width: 0.3, height: 1 });

describe("windowAt", () => {
  it("finds the last key at or before the moment", () => {
    const keys = [key(0, 0.35), key(2_000_000, 0.1), key(2_033_333, 0.05)];
    expect(windowAt(keys, 0)?.x).toBe(0.35);
    expect(windowAt(keys, 1.99)?.x).toBe(0.35);
    expect(windowAt(keys, 2)?.x).toBe(0.1);
    expect(windowAt(keys, 2.04)?.x).toBe(0.05);
    expect(windowAt(keys, 600)?.x).toBe(0.05);
  });

  it("gives none when every frame shows the whole picture", () => {
    expect(windowAt([], 3)).toBeNull();
  });
});

describe("frameFrom", () => {
  it("turns the nulls of the bindings into neutral values", () => {
    const frame = frameFrom(1, "original", {
      sourceWidth: 1920,
      sourceHeight: 1080,
      format: { aspect: "16:9", mode: "center" },
      facesAvailable: false,
      effectiveAspect: null,
      outputWidth: 1920,
      outputHeight: 1080,
      formatUpscale: null,
      holds: [{ id: 1, startMs: 0, endMs: 100, x: null, y: 0.3 }],
      zooms: [],
      windows: [{ atUs: null, x: null, y: null, width: null, height: null }],
      colour: { lut: null, intensity: null, exposure: null, contrast: null, saturation: null },
      colourTableUrl: null,
      colourTableSize: 65,
      colourError: null,
      hdr: false,
    });
    // An unknown proportion is not shown as a format.
    expect(frame.format).toBeNull();
    expect(frame.holds[0]).toMatchObject({ x: 0.5, y: 0.3 });
    expect(frame.windows[0]).toEqual({ atUs: 0, x: 0, y: 0, width: 1, height: 1 });
    expect(frame.colour).toEqual(NEUTRAL_COLOUR);
    expect(isNeutral(NEUTRAL_COLOUR)).toBe(true);
    expect(isNeutral({ ...NEUTRAL_COLOUR, saturation: 120 })).toBe(false);
  });
});
