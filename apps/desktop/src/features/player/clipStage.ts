/**
 * One stage of the player of the sequence (ADR 0027, items 3 to 5): the
 * picture of one of the two elements, the canvas of its colour and its
 * subtitles, laid out for the clip the element holds. The engine asks the
 * stage to get ready for a clip when it parks the element on it; from then
 * on every frame the element presents is drawn with the layers of that clip.
 *
 * Plain DOM code, like the engine: nothing of it goes through React.
 */

import type {
  CaptionLayerHandle,
  CaptionLayerStats,
  CaptionScene,
} from "@/features/captions/CaptionLayer";
import { ColourRenderer, fetchTable } from "@/features/frame/colourGl";
import {
  fitBox,
  place,
  WHOLE,
  windowPlacement,
  type Box,
  type PlayerFrame,
} from "@/features/frame/stage";
import { windowAt } from "@/features/frame/types";

import type { PlayClip } from "./sequencePlayback";

/** The layers of one clip, as the preview of the sequence gives them. */
export interface ClipLayers {
  clipId: number;
  /** The stretch of the video the layers were read for, in microseconds. */
  startUs: number;
  endUs: number;
  captions: CaptionScene | null;
  /** The format, windows and colour of its video; null shows the picture as it is. */
  frame: PlayerFrame | null;
}

/** The layers of `clip`, when they were read for it as it is now. */
export type LayersOf = (clip: PlayClip) => ClipLayers | null;

/** The clip each layer of a stage has, by index; -1 for none (the probe of S14-A2). */
export interface StageTags {
  picture: number;
  captions: number;
  colour: number;
}

/** The colour tables, fetched once each, for both stages. */
const tables = new Map<string, Promise<Float32Array>>();

function tableOf(url: string, size: number): Promise<Float32Array> {
  let table = tables.get(url);
  if (table === undefined) {
    table = fetchTable(url, size);
    // A table that failed is fetched again next time.
    table.catch(() => tables.delete(url));
    tables.set(url, table);
  }
  return table;
}

export interface StageParts {
  /** The box of the format of the sequence, faded with the element. */
  container: HTMLElement;
  /** The box of the clip, inside the container. */
  clipBox: HTMLElement;
  video: HTMLVideoElement;
  colour: HTMLCanvasElement;
  captions: () => CaptionLayerHandle | null;
  stats: CaptionLayerStats;
  /** A colour table that could not be read: the clip is shown without it. */
  onColourError: (message: string) => void;
}

export class ClipStage {
  private readonly parts: StageParts;
  private layersOf: LayersOf = () => null;
  private layers: ClipLayers | null = null;
  /** The clip the stage is ready for, by index. */
  private clip = -1;
  private colourClip = -1;
  private renderer: ColourRenderer | null = null;
  private box: Box = { left: 0, top: 0, width: 0, height: 0 };
  /** The box of the clip inside the container. */
  private clipSize: Box = { left: 0, top: 0, width: 0, height: 0 };
  /** Bumped by each preparation: one overtaken by another stops. */
  private preparing = 0;
  private sceneTag = 0;
  /** The clip of each scene given to the subtitle layer. */
  private readonly sceneClip = new Map<number, number>();
  private handle = 0;
  private readonly onSeeked: () => void;
  private readonly onMetadata: () => void;

  constructor(parts: StageParts) {
    this.parts = parts;
    const { video } = parts;
    const onFrame = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
      this.render(metadata.mediaTime);
      this.handle = video.requestVideoFrameCallback(onFrame);
    };
    this.handle = video.requestVideoFrameCallback(onFrame);
    this.onSeeked = () => this.render(video.currentTime);
    this.onMetadata = () => this.layout();
    video.addEventListener("seeked", this.onSeeked);
    video.addEventListener("loadedmetadata", this.onMetadata);
  }

  destroy(): void {
    this.preparing += 1;
    this.parts.video.cancelVideoFrameCallback(this.handle);
    this.parts.video.removeEventListener("seeked", this.onSeeked);
    this.parts.video.removeEventListener("loadedmetadata", this.onMetadata);
  }

  /** Where the layers of each clip come from; the next preparation uses them. */
  setLayers(layersOf: LayersOf): void {
    this.layersOf = layersOf;
  }

  /** The box of the format of the sequence in the panel. */
  setBox(box: Box): void {
    this.box = box;
    const { container } = this.parts;
    container.style.left = `${box.left}px`;
    container.style.top = `${box.top}px`;
    container.style.width = `${box.width}px`;
    container.style.height = `${box.height}px`;
    this.layout();
  }

  tags(): StageTags {
    return {
      picture: this.clip,
      captions: this.sceneClip.get(this.parts.stats.drawnTag) ?? -1,
      colour: this.colourClip,
    };
  }

  /**
   * Gets the layers ready for `clip`, whose picture the element shows at
   * `seconds`: the subtitle engine has its scene and the colour its table.
   * The frame of the entry is drawn with them before the stage is shown.
   */
  async prepare(clip: PlayClip, seconds: number): Promise<void> {
    this.preparing += 1;
    const run = this.preparing;
    const layers = this.layersOf(clip);
    this.layers = layers;
    this.clip = clip.index;
    this.layout();
    this.sceneTag += 1;
    const tag = this.sceneTag;
    this.sceneClip.set(tag, clip.index);
    // Only the scenes still in flight are kept.
    for (const old of this.sceneClip.keys()) if (old < tag - 4) this.sceneClip.delete(old);
    const captions = this.parts.captions();
    await Promise.all([
      captions?.load(layers?.captions ?? null, tag) ?? Promise.resolve(),
      this.loadColour(clip.index, layers?.frame?.colour ?? null, run),
    ]);
    if (run !== this.preparing) return;
    this.render(seconds);
  }

  private async loadColour(
    clip: number,
    colour: PlayerFrame["colour"],
    run: number,
  ): Promise<void> {
    const canvas = this.parts.colour;
    if (colour === null) {
      canvas.style.display = "none";
      this.colourClip = clip;
      return;
    }
    try {
      const table = await tableOf(colour.url, colour.size);
      if (run !== this.preparing) return;
      this.renderer ??= new ColourRenderer(canvas);
      this.renderer.setTable(table, colour.size);
      canvas.style.display = "block";
    } catch (error) {
      if (run !== this.preparing) return;
      canvas.style.display = "none";
      this.parts.onColourError(error instanceof Error ? error.message : String(error));
    }
    this.colourClip = clip;
  }

  /** The box of the clip in the format of the sequence, and the picture in it. */
  private layout(): void {
    const { video, clipBox } = this.parts;
    const aspect =
      this.layers?.frame?.aspect ??
      (video.videoHeight > 0 ? video.videoWidth / video.videoHeight : 16 / 9);
    const box = fitBox(this.box.width, this.box.height, aspect);
    this.clipSize = { left: 0, top: 0, width: box.width, height: box.height };
    clipBox.style.left = `${box.left}px`;
    clipBox.style.top = `${box.top}px`;
    clipBox.style.width = `${box.width}px`;
    clipBox.style.height = `${box.height}px`;
    this.render(video.currentTime);
  }

  /** Draws the frame of the source at `mediaTime` with the layers of the clip. */
  render(mediaTime: number): void {
    const { video, colour } = this.parts;
    if (video.videoWidth === 0) return;
    const frame = this.layers?.frame ?? null;
    const shown = frame === null ? WHOLE : (windowAt(frame.windows, mediaTime) ?? WHOLE);
    const placement = windowPlacement(this.clipSize, video.videoWidth, video.videoHeight, shown);
    place(video, placement);
    place(colour, placement);
    if (colour.style.display === "block" && this.renderer?.hasTable === true) {
      this.renderer.draw(video, video.videoWidth, video.videoHeight);
    }
    this.parts.captions()?.show(mediaTime);
  }
}
