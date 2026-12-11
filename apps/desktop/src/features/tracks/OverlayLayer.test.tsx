import { act, fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { reportFailure } from "@/lib/backend";

import { OverlayLayer, type OverlayLayerHandle } from "./OverlayLayer";
import type { OverlayClip } from "./types";

vi.mock("@/lib/backend", () => ({ reportFailure: vi.fn() }));

function clip(overrides: Partial<OverlayClip> = {}): OverlayClip {
  return {
    id: 31,
    startMs: 2000,
    endMs: 6000,
    trimMs: 0,
    fileMs: 0,
    image: true,
    x: 0.88,
    y: 0.12,
    width: 0.18,
    opacity: 0.8,
    layer: 1,
    aspect: 1,
    name: "logo ação.png",
    path: "C:\\marca\\logo ação.png",
    missing: false,
    url: "http://overlay/31",
    ...overrides,
  };
}

function boxOf(id: number): HTMLElement {
  const box = document.querySelector<HTMLElement>(`[data-overlay="${id}"]`);
  if (box === null) throw new Error(`no box for ${id}`);
  return box;
}

describe("OverlayLayer", () => {
  beforeEach(() => vi.mocked(reportFailure).mockClear());

  it("shows an overlay only between its two instants of the output", () => {
    const ref = createRef<OverlayLayerHandle>();
    // A cut of 1 s at 0.5 s of the source: source 4 s is output 3 s.
    render(
      <OverlayLayer
        ref={ref}
        overlays={[clip(), clip({ id: 32, missing: true })]}
        removed={[{ start: 500, end: 1500 }]}
        pictureAspect={9 / 16}
      />,
    );
    // A missing file is not loaded at all.
    expect(document.querySelector('[data-overlay="32"]')).toBeNull();
    act(() => ref.current?.show(4, false, 1));
    expect(boxOf(31).style.visibility).toBe("visible");
    act(() => ref.current?.show(2.5, false, 1));
    expect(boxOf(31).style.visibility).toBe("hidden");
    act(() => ref.current?.show(7.5, false, 1));
    expect(boxOf(31).style.visibility).toBe("hidden");
  });

  it("a file that cannot be shown says so in its place, reported once", () => {
    const overlays = [clip(), clip({ id: 33, startMs: 7000, endMs: 9000 })];
    const { rerender } = render(
      <OverlayLayer overlays={overlays} removed={[]} pictureAspect={9 / 16} />,
    );
    const images = document.querySelectorAll("img");
    expect(images).toHaveLength(2);
    // Both pieces use the same file: it fails twice, it is named once.
    for (const image of images) fireEvent.error(image);
    expect(screen.getAllByText("Prévia indisponível: logo ação.png")).toHaveLength(2);
    expect(document.querySelectorAll("img")).toHaveLength(0);
    expect(reportFailure).toHaveBeenCalledTimes(1);
    expect(reportFailure).toHaveBeenCalledWith(
      "playback",
      expect.stringContaining("C:\\marca\\logo ação.png"),
    );
    // A new render does not report it again.
    rerender(<OverlayLayer overlays={overlays} removed={[]} pictureAspect={9 / 16} />);
    expect(reportFailure).toHaveBeenCalledTimes(1);
  });
});
