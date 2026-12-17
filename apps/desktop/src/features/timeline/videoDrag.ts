/**
 * Dragging a video from the media list onto the timeline (ADR 0025, item 6).
 *
 * With pointer events, not the HTML drag and drop: the webview of Windows
 * hands file drops to Tauri (the import of files dropped on the window), and
 * while it does the page gets no `dragover` or `drop` events.
 */

/** A place a video can be dropped on. */
export interface DropTarget {
  element: HTMLElement;
  /** The pointer moved over it, at client coordinates; `null` when it left. */
  hover: (point: { x: number; y: number } | null) => void;
  drop: (assetId: number, point: { x: number; y: number }) => void;
}

/** How far, in pixels, the pointer moves before a press becomes a drag. */
export const DRAG_START_PIXELS = 6;

const targets = new Set<DropTarget>();

export function addDropTarget(target: DropTarget): () => void {
  targets.add(target);
  return () => {
    targets.delete(target);
  };
}

function targetAt(x: number, y: number): DropTarget | null {
  for (const target of targets) {
    const box = target.element.getBoundingClientRect();
    if (x >= box.left && x < box.right && y >= box.top && y < box.bottom) return target;
  }
  return null;
}

/**
 * Watches a press on a video of the list: once the pointer moves far
 * enough it is a drag, the targets under the pointer are told, and on
 * release the one under it gets the video. Returns whether the press
 * became a drag, so that the click that follows it can be ignored.
 */
export function watchPress(assetId: number, event: PointerEvent): { dragged: () => boolean } {
  const startX = event.clientX;
  const startY = event.clientY;
  let dragging = false;
  let over: DropTarget | null = null;
  const move = (moved: PointerEvent): void => {
    if (!dragging) {
      if (Math.hypot(moved.clientX - startX, moved.clientY - startY) < DRAG_START_PIXELS) return;
      dragging = true;
      document.body.style.cursor = "copy";
    }
    const target = targetAt(moved.clientX, moved.clientY);
    if (target !== over) over?.hover(null);
    over = target;
    target?.hover({ x: moved.clientX, y: moved.clientY });
  };
  const end = (released: PointerEvent): void => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    if (!dragging) return;
    document.body.style.cursor = "";
    over?.hover(null);
    const target =
      released.type === "pointerup" ? targetAt(released.clientX, released.clientY) : null;
    target?.drop(assetId, { x: released.clientX, y: released.clientY });
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
  return { dragged: () => dragging };
}
