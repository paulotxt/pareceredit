import { describe, expect, it } from "vitest";

import {
  clampView,
  dragEdge,
  edgeAt,
  fitView,
  regionAt,
  reveal,
  rulerStep,
  scrollBy,
  timeAt,
  visibleRegions,
  xAt,
  zoomAt,
  type Region,
} from "./timelineModel";

const TWO_HOURS = 2 * 60 * 60 * 1000;
const WIDTH = 1200;

describe("timeline view", () => {
  it("fits the whole media and maps time to pixels both ways", () => {
    const view = fitView(60_000, WIDTH);
    expect(view).toEqual({ startMs: 0, msPerPixel: 50 });
    expect(timeAt(view, 600)).toBe(30_000);
    expect(xAt(view, 45_000)).toBe(900);
  });

  it("keeps the time under the pointer in place while zooming", () => {
    const view = fitView(TWO_HOURS, WIDTH);
    const before = timeAt(view, 300);
    const zoomed = zoomAt(view, 0.5, 300, TWO_HOURS, WIDTH);
    expect(zoomed.msPerPixel).toBe(view.msPerPixel / 2);
    expect(timeAt(zoomed, 300)).toBeCloseTo(before, 6);
  });

  it("does not zoom out past the whole media nor in past the limit", () => {
    const fit = fitView(60_000, WIDTH);
    expect(zoomAt(fit, 4, 600, 60_000, WIDTH)).toEqual(fit);
    let view = fit;
    for (let step = 0; step < 40; step += 1) view = zoomAt(view, 0.5, 600, 60_000, WIDTH);
    expect(view.msPerPixel).toBe(2);
  });

  it("scrolls inside the media only", () => {
    const view = { startMs: 10_000, msPerPixel: 10 };
    expect(scrollBy(view, 100, 60_000, WIDTH).startMs).toBe(11_000);
    expect(scrollBy(view, -5000, 60_000, WIDTH).startMs).toBe(0);
    // The last screenful starts at 60 s minus 12 s.
    expect(scrollBy(view, 1e9, 60_000, WIDTH).startMs).toBe(48_000);
    expect(clampView({ startMs: -5, msPerPixel: 0.01 }, 60_000, WIDTH)).toEqual({
      startMs: 0,
      msPerPixel: 2,
    });
  });

  it("follows the playhead only when it leaves the view", () => {
    const view = { startMs: 10_000, msPerPixel: 10 };
    expect(reveal(view, 15_000, 60_000, WIDTH)).toBe(view);
    // Past the right edge: the playhead goes to the left margin.
    expect(reveal(view, 23_000, 60_000, WIDTH).startMs).toBe(22_200);
    expect(reveal(view, 5000, 60_000, WIDTH).startMs).toBe(4200);
  });

  it("spaces the ruler marks by round numbers", () => {
    expect(rulerStep(2)).toBe(200);
    expect(rulerStep(50)).toBe(5000);
    expect(rulerStep(6000)).toBe(600_000);
    expect(rulerStep(1e9)).toBe(3_600_000);
  });
});

describe("timeline regions", () => {
  const regions: Region[] = [
    { id: 1, startMs: 1000, endMs: 2000 },
    { id: 2, startMs: 5000, endMs: 5600 },
    { id: 3, startMs: 9000, endMs: 12_000 },
  ];
  const view = { startMs: 0, msPerPixel: 10 };

  it("finds only the regions that touch the view", () => {
    expect(visibleRegions(regions, view, 400).map((region) => region.id)).toEqual([1]);
    expect(
      visibleRegions(regions, { startMs: 5500, msPerPixel: 10 }, 400).map((region) => region.id),
    ).toEqual([2, 3]);
    expect(visibleRegions(regions, { startMs: 20_000, msPerPixel: 10 }, 400)).toEqual([]);
  });

  it("stays fast and correct with thousands of regions", () => {
    const many: Region[] = Array.from({ length: 5000 }, (_, index) => ({
      id: index,
      startMs: index * 1400,
      endMs: index * 1400 + 600,
    }));
    const zoomed = { startMs: 3_500_000, msPerPixel: 10 };
    const visible = visibleRegions(many, zoomed, WIDTH);
    // 12 s of view, one region every 1.4 s.
    expect(visible.map((region) => region.id)).toEqual([
      2500, 2501, 2502, 2503, 2504, 2505, 2506, 2507, 2508,
    ]);
  });

  it("grabs the nearest edge within a few pixels", () => {
    expect(edgeAt(regions, view, 101)).toEqual({ id: 1, edge: "start" });
    expect(edgeAt(regions, view, 197)).toEqual({ id: 1, edge: "end" });
    expect(edgeAt(regions, view, 150)).toBeNull();
    expect(regionAt(regions, view, 150)?.id).toBe(1);
    expect(regionAt(regions, view, 300)).toBeNull();
  });

  it("drags an edge without crossing the other nor leaving the media", () => {
    const [first] = regions;
    if (first === undefined) throw new Error("no region");
    expect(dragEdge(first, "start", 1300.4, 60_000)).toEqual({ id: 1, startMs: 1300, endMs: 2000 });
    expect(dragEdge(first, "start", 5000, 60_000).startMs).toBe(1960);
    expect(dragEdge(first, "start", -50, 60_000).startMs).toBe(0);
    expect(dragEdge(first, "end", 500, 60_000).endMs).toBe(1040);
    expect(dragEdge(first, "end", 99_000, 60_000).endMs).toBe(60_000);
  });
});
