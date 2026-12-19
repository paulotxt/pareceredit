/**
 * The overlays of the sequence in the preview (ADR 0031, item 14): over
 * both stages, in the box of the frame of the sequence, one element each,
 * from the lowest layer up. A picture is an `<img>`; a text is a `<canvas>`
 * the size of the frame with the picture the engine of the subtitles draws
 * of its scene, the same scene the export draws. The opacity of every
 * element is set on each frame from the formula of item 10, on the clock of
 * the export.
 */

import type { PreviewOverlayView_Serialize } from "../../bindings";
import { frameAt, overlayAlpha } from "./sequenceOverlay";

/** An overlay of the sequence as the layer draws it, its numbers read. */
export interface PreviewOverlay {
  id: number;
  startUs: number;
  endUs: number;
  fadeInUs: number;
  fadeOutUs: number;
  x: number;
  y: number;
  width: number;
  opacity: number;
  layer: number;
  image: { url: string; aspect: number } | null;
  scene: string | null;
}

export function previewOverlayFrom(view: PreviewOverlayView_Serialize): PreviewOverlay {
  return {
    id: view.id,
    startUs: view.startUs ?? 0,
    endUs: view.endUs ?? 0,
    fadeInUs: view.fadeInUs ?? 0,
    fadeOutUs: view.fadeOutUs ?? 0,
    x: view.x ?? 0.5,
    y: view.y ?? 0.5,
    width: view.width ?? 1,
    opacity: view.opacity ?? 1,
    layer: view.layer,
    image: view.image === null ? null : { url: view.image.url, aspect: view.image.aspect ?? 1 },
    scene: view.scene,
  };
}

/** A value as the graph of the export writes it: six decimals. */
const asWritten = (value: number): number => Math.round(value * 1e6) / 1e6;

/**
 * Where the export puts a picture on a frame of `frameWidth` ×
 * `frameHeight` pixels (ADR 0031, item 23, amended): an even width from
 * the fraction of the frame, the height of `scale=w:-2` for the
 * proportions `aspect` (height over width), and the corner at the even
 * pixel at or below the place of the centre, as `overlay` puts it on a
 * 4:2:0 frame.
 */
export function pictureBox(
  overlay: Pick<PreviewOverlay, "x" | "y" | "width">,
  aspect: number,
  frameWidth: number,
  frameHeight: number,
): { left: number; top: number; width: number; height: number } {
  const fraction = Math.min(1, Math.max(0, overlay.width));
  const width = Math.max(2, Math.round((fraction * frameWidth) / 2) * 2);
  const height = Math.max(2, Math.round((width * aspect) / 2) * 2);
  const left = 2 * Math.floor((frameWidth * asWritten(overlay.x) - width / 2) / 2);
  const top = 2 * Math.floor((frameHeight * asWritten(overlay.y) - height / 2) / 2);
  return { left, top, width, height };
}

/** Draws the scene `json` at `width` × `height`, as the worker of the subtitles does. */
export type DrawScene = (json: string, width: number, height: number) => Promise<ImageBitmap>;

interface Shown {
  overlay: PreviewOverlay;
  element: HTMLElement;
}

export class SequenceOverlayLayer {
  private shown: Shown[] = [];
  private rate: readonly [number, number] = [30, 1];
  private frame: number | null = null;
  // Each list replaces the one before; a picture that comes late for an
  // older list is dropped.
  private generation = 0;

  constructor(
    private readonly host: HTMLElement,
    private readonly draw: DrawScene,
    private readonly onError: (detail: string) => void,
  ) {}

  /** The overlays of the sequence, in the time of the export, at `rate` and `size`. */
  setOverlays(
    overlays: readonly PreviewOverlay[],
    rate: readonly [number, number],
    [width, height]: readonly [number, number],
  ): void {
    this.generation += 1;
    const generation = this.generation;
    this.rate = rate;
    this.host.replaceChildren();
    this.shown = overlays.map((overlay) => {
      const element = this.element(overlay, width, height, generation);
      element.dataset.testid = `sequence-overlay-${overlay.id}`;
      element.dataset.overlayId = String(overlay.id);
      // The opacity without the fades: the control of the probe of S17-A2.
      element.dataset.opacity = String(overlay.opacity);
      element.style.position = "absolute";
      element.style.zIndex = String(overlay.layer);
      element.style.opacity = "0";
      element.style.display = "none";
      this.host.append(element);
      return { overlay, element };
    });
    if (this.frame !== null) this.paint(this.frame);
  }

  private element(
    overlay: PreviewOverlay,
    width: number,
    height: number,
    generation: number,
  ): HTMLElement {
    if (overlay.image !== null) {
      const picture = document.createElement("img");
      picture.src = overlay.image.url;
      picture.alt = "";
      picture.draggable = false;
      // The pixels of the export (ADR 0031, item 23, amended), as fractions
      // of the frame, so the box is the same on a screen of another size.
      const box = pictureBox(overlay, overlay.image.aspect, width, height);
      const [frameWidth, frameHeight] = [Math.max(1, width), Math.max(1, height)];
      picture.style.left = `${(box.left / frameWidth) * 100}%`;
      picture.style.top = `${(box.top / frameHeight) * 100}%`;
      picture.style.width = `${(box.width / frameWidth) * 100}%`;
      picture.style.height = `${(box.height / frameHeight) * 100}%`;
      return picture;
    }
    // A text: drawn once at the size of the frame, laid over all of it.
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, width);
    canvas.height = Math.max(1, height);
    canvas.style.left = "0";
    canvas.style.top = "0";
    canvas.style.width = "100%";
    canvas.style.height = "100%";
    if (overlay.scene !== null) {
      this.draw(overlay.scene, canvas.width, canvas.height).then(
        (bitmap) => {
          if (generation !== this.generation) return;
          canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
        },
        (error: unknown) => this.onError(error instanceof Error ? error.message : String(error)),
      );
    }
    return canvas;
  }

  /** The frame on screen at `seconds` of the export. */
  frameAt(seconds: number): void {
    const frame = frameAt(seconds, this.rate);
    if (frame === this.frame) return;
    this.frame = frame;
    this.paint(frame);
  }

  private paint(frame: number): void {
    // The frame shown, for the probe of S17-A2.
    this.host.dataset.frame = String(frame);
    for (const { overlay, element } of this.shown) {
      const alpha = overlayAlpha(
        frame,
        this.rate,
        [overlay.startUs, overlay.endUs],
        [overlay.fadeInUs, overlay.fadeOutUs],
        overlay.opacity,
      );
      element.style.display = alpha > 0 ? "block" : "none";
      element.style.opacity = String(alpha);
    }
  }

  dispose(): void {
    this.generation += 1;
    this.host.replaceChildren();
    this.shown = [];
  }
}
