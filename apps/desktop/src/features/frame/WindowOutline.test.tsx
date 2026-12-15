import { act, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { describe, expect, it } from "vitest";

import { playhead } from "@/store/playhead";

import { WindowOutline, type WindowOutlineHandle } from "./WindowOutline";

describe("WindowOutline", () => {
  const windows = [
    { atUs: 0, x: 0.1, y: 0, width: 0.3, height: 1 },
    { atUs: 2_000_000, x: 0.6, y: 0.1, width: 0.2, height: 0.5 },
  ];

  it("starts at the frame shown and follows the frames", () => {
    playhead.seconds = 2.5;
    const handle = createRef<WindowOutlineHandle>();
    render(<WindowOutline ref={handle} windows={windows} />);
    const outline = screen.getByRole("img", { name: "Janela que a exportação mantém" });
    expect(outline.style.left).toBe("60%");
    expect(outline.style.height).toBe("50%");
    act(() => handle.current?.show(1));
    expect(outline.style.left).toBe("10%");
    expect(outline.style.width).toBe("30%");
  });
});
