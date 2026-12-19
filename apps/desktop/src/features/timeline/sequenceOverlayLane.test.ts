import { describe, expect, it } from "vitest";

import type { SequenceOverlayClip } from "@/features/tracks/types";

import { OVERLAY_HEIGHT } from "./lanes";
import {
  dragOverlayFades,
  dragOverlaySpan,
  MAX_FADE_MS,
  overlayHit,
  overlayLabel,
  overlayLaneSpace,
  overlayRowsOf,
} from "./sequenceOverlayLane";

const overlay = (id: number, change: Partial<SequenceOverlayClip> = {}): SequenceOverlayClip => ({
  id,
  startMs: 10_000,
  endMs: 20_000,
  fadeInMs: 1000,
  fadeOutMs: 2000,
  x: 0.5,
  y: 0.5,
  width: 0.25,
  opacity: 1,
  layer: 1,
  image: { name: "logo ação.png", path: "C:\\logo ação.png", missing: false, url: "", aspect: 1 },
  text: null,
  ...change,
});

// 10 ms a pixel from the start: 10 s is at x = 1000.
const view = { startMs: 0, msPerPixel: 10 };

describe("the lane of the overlays of the sequence", () => {
  it("has a row per layer used, the highest on top, and one when there is none", () => {
    const rows = overlayRowsOf([
      overlay(1, { layer: 0 }),
      overlay(2, { layer: 2, startMs: 5000 }),
      overlay(3, { layer: 2, startMs: 1000 }),
    ]);
    expect(rows.rows.map((row) => row.layer)).toEqual([2, 0]);
    expect(rows.rows[0]?.overlays.map((each) => each.id)).toEqual([3, 2]);
    expect(overlayLaneSpace(rows)).toBe(2 * OVERLAY_HEIGHT + 2);
    const empty = overlayRowsOf([]);
    expect(empty.rows).toHaveLength(1);
    expect(overlayLaneSpace(empty)).toBe(OVERLAY_HEIGHT + 2);
  });

  it("finds the fade handles at the top of a block, its edges and its body below", () => {
    const rows = overlayRowsOf([overlay(1, { layer: 3 }), overlay(2, { layer: 0 })]);
    const lane = { top: 100 };
    // Row 0 is layer 3; the handle of the fade in ends at 11 s (x 1100).
    expect(overlayHit(rows, view, lane, 1102, 102, 4)).toEqual({ kind: "fade", id: 1, fade: "in" });
    expect(overlayHit(rows, view, lane, 1800, 103, 4)).toEqual({
      kind: "fade",
      id: 1,
      fade: "out",
    });
    expect(overlayHit(rows, view, lane, 1500, 110, 4)).toEqual({
      kind: "piece",
      id: 1,
      grip: "move",
    });
    expect(overlayHit(rows, view, lane, 2001, 110, 4)).toEqual({
      kind: "piece",
      id: 1,
      grip: "end",
    });
    // Row 1 is layer 0.
    expect(overlayHit(rows, view, lane, 999, 100 + OVERLAY_HEIGHT + 10, 4)).toEqual({
      kind: "piece",
      id: 2,
      grip: "start",
    });
    expect(overlayHit(rows, view, lane, 1500, 100 + 2 * OVERLAY_HEIGHT + 2, 4)).toBeNull();
    expect(overlayHit(rows, view, lane, 500, 110, 4)).toBeNull();
  });

  it("moves and trims a block inside the sequence, never shorter than 100 ms", () => {
    const block = overlay(1);
    expect(dragOverlaySpan(block, "move", 4000, 6000, 60_000)).toEqual({
      startMs: 0,
      endMs: 10_000,
      trimMs: 0,
    });
    expect(dragOverlaySpan(block, "move", 59_000, 1000, 60_000)).toEqual({
      startMs: 50_000,
      endMs: 60_000,
      trimMs: 0,
    });
    expect(dragOverlaySpan(block, "start", 25_000, 0, 60_000).startMs).toBe(19_900);
    expect(dragOverlaySpan(block, "end", 90_000, 0, 60_000).endMs).toBe(60_000);
  });

  it("drags a fade inside the block and under 10 s, the two together never longer than it", () => {
    const block = overlay(1, { startMs: 0, endMs: 30_000 });
    expect(dragOverlayFades(block, "in", 5000)).toEqual({ fadeInMs: 5000, fadeOutMs: 2000 });
    expect(dragOverlayFades(block, "in", 29_000)).toEqual({
      fadeInMs: MAX_FADE_MS,
      fadeOutMs: 2000,
    });
    expect(dragOverlayFades(overlay(1), "out", 10_500)).toEqual({
      fadeInMs: 1000,
      fadeOutMs: 9000,
    });
    expect(dragOverlayFades(block, "out", 40_000)).toEqual({ fadeInMs: 1000, fadeOutMs: 0 });
  });

  it("names a block by its file or the start of its text", () => {
    expect(overlayLabel(overlay(1))).toBe("logo ação.png");
    const text = overlay(2, {
      image: null,
      text: {
        content: "Uma frase  longa\ncom quebra, que passa dos trinta e dois caracteres",
        template: "minimalista",
        size: 0.06,
      },
    });
    expect(overlayLabel(text)).toBe("Uma frase longa com quebra, que…");
  });
});
