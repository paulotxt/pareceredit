import { describe, expect, it } from "vitest";

import { pictureWeights, windowFrame, type EntryWindow } from "./transitionPlayback";

const FRAME = 1_000_000 / 30;
const dissolve: EntryWindow = { kind: "dissolve", before: 7, after: 8, frameUs: FRAME };
const black: EntryWindow = { kind: "black", before: 7, after: 8, frameUs: FRAME };

describe("the window of a transition", () => {
  it("counts its frames from 7 before the cut to 8 after it", () => {
    const cut = 10_000_000;
    expect(windowFrame(dissolve, cut, cut - 8 * FRAME)).toBeNull();
    expect(windowFrame(dissolve, cut, cut - 7 * FRAME)).toBe(0);
    // A hair off the exact instant of the frame is the same frame.
    expect(windowFrame(dissolve, cut, cut - 1 + 0)).toBe(7);
    expect(windowFrame(dissolve, cut, cut)).toBe(7);
    expect(windowFrame(dissolve, cut, cut + 7 * FRAME)).toBe(14);
    expect(windowFrame(dissolve, cut, cut + 8 * FRAME)).toBeNull();
  });

  it("gives an instant inside a frame the frame that holds it", () => {
    const cut = 10_000_000;
    // The second half of the frame after the cut is still that frame.
    expect(windowFrame(dissolve, cut, cut + 0.5 * FRAME)).toBe(7);
    expect(windowFrame(dissolve, cut, cut + 0.9 * FRAME)).toBe(7);
    expect(windowFrame(dissolve, cut, cut + 1 * FRAME)).toBe(8);
    // A hair before the next frame starts is already that frame.
    expect(windowFrame(dissolve, cut, cut + FRAME - 100)).toBe(8);
    // The middle of the last frame of the window, and the middle of the
    // frame before the window.
    expect(windowFrame(dissolve, cut, cut + 7.5 * FRAME)).toBe(14);
    expect(windowFrame(dissolve, cut, cut - 7.5 * FRAME)).toBeNull();
  });

  it("dissolves by (k + 1/2) / D, half and half on the middle frame", () => {
    expect(pictureWeights(dissolve, 0).coming).toBeCloseTo(0.5 / 15);
    expect(pictureWeights(dissolve, 7)).toEqual({ leaving: 0.5, coming: 0.5 });
    expect(pictureWeights(dissolve, 14).leaving).toBeCloseTo(0.5 / 15);
  });

  it("goes through the black: the clip leaving up to the cut, the other after it", () => {
    expect(pictureWeights(black, 0)).toEqual({ leaving: 1 - 0.5 / 7, coming: 0 });
    expect(pictureWeights(black, 6).leaving).toBeCloseTo(0.5 / 7);
    expect(pictureWeights(black, 6).coming).toBe(0);
    expect(pictureWeights(black, 7)).toEqual({ leaving: 0, coming: 0.5 / 8 });
    expect(pictureWeights(black, 14)).toEqual({ leaving: 0, coming: 7.5 / 8 });
  });
});
