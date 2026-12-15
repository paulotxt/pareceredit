import { useEffect, useImperativeHandle, useRef, type Ref } from "react";
import { useTranslation } from "react-i18next";

import { playhead } from "@/store/playhead";

import { windowAt, type WindowKey } from "./types";

function place(element: HTMLElement, shown: WindowKey): void {
  element.style.left = `${shown.x * 100}%`;
  element.style.top = `${shown.y * 100}%`;
  element.style.width = `${shown.width * 100}%`;
  element.style.height = `${shown.height * 100}%`;
}

export interface WindowOutlineHandle {
  /** Moves the outline to the window of the frame at `mediaTime`. */
  show: (mediaTime: number) => void;
}

/**
 * "Mostrar o quadro inteiro" (ADR 0020, item 17): the whole source, with
 * the window the export keeps drawn over it. Moved on every frame by the
 * player, outside React.
 */
export function WindowOutline({
  windows,
  ref,
}: {
  windows: WindowKey[];
  ref?: Ref<WindowOutlineHandle>;
}) {
  const { t } = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  useImperativeHandle(
    ref,
    () => ({
      show: (mediaTime) => {
        const element = box.current;
        const shown = windowAt(windows, mediaTime);
        if (element === null || shown === null) return;
        place(element, shown);
      },
    }),
    [windows],
  );
  // Paused, no frame comes: the outline starts at the frame shown.
  useEffect(() => {
    const element = box.current;
    const shown = windowAt(windows, playhead.seconds);
    if (element === null || shown === null) return;
    place(element, shown);
  }, [windows]);
  return (
    <div
      ref={box}
      role="img"
      aria-label={t("frame.whole.outline")}
      data-testid="window-outline"
      className="absolute border-2 border-accent shadow-[0_0_0_9999px_rgb(0_0_0/0.45)]"
      style={{ left: 0, top: 0, width: "100%", height: "100%" }}
    />
  );
}
