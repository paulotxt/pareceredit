/**
 * One stage of the player of the sequence (ADR 0027, items 3 to 6): the
 * picture of one of the two elements, the canvas of its colour, its
 * subtitles and its treated voice, laid out for the clip the element holds. The engine asks the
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
  exportFitBox,
  fitBox,
  place,
  WHOLE,
  windowPlacement,
  type Box,
  type PlayerFrame,
} from "@/features/frame/stage";
import type { PreviewEffect } from "@/features/effects/preview";
import { windowAt } from "@/features/frame/types";
import { reportMediaError } from "@/lib/backend";

import type { Removed } from "@/features/tracks/timemap";
import type { OverlayClip } from "@/features/tracks/types";

import { frameStartSeconds, type PlayClip } from "./sequencePlayback";
import { StageOverlays } from "./stageOverlays";
import { followVoice, STAGE_FOLLOW } from "./voiceFollower";

/** The layers of one clip, as the preview of the sequence gives them. */
export interface ClipLayers {
  clipId: number;
  /** The stretch of the video the layers were read for, in microseconds. */
  startUs: number;
  endUs: number;
  captions: CaptionScene | null;
  /** The format, windows and colour of its video; null shows the picture as it is. */
  frame: PlayerFrame | null;
  /** The treated voice of its video, on the time of the video; null plays the proxy. */
  voiceUrl: string | null;
  /** Its sound effects, from where they start on the time of its video. */
  effects: PreviewEffect[];
  /**
   * The export time minus the sequence time of its start, in microseconds:
   * the music of the sequence follows the export (ADR 0027, item 9a).
   */
  exportShiftUs: number;
  /** The overlays of its video kept to the clip, in its output time (ADR 0029, item 8). */
  overlays: OverlayClip[];
  /** What the clip leaves out of its video, in milliseconds of the video. */
  removed: Removed[];
}

/** The layers of `clip`, when they were read for it as it is now. */
export type LayersOf = (clip: PlayClip) => ClipLayers | null;

/** The tag of a layer that failed to load: never the clip of the picture. */
export const FAILED_LAYER = -2;

/** The clip each layer of a stage has, by index; -1 for none (the probe of S14-A2). */
export interface StageTags {
  picture: number;
  captions: number;
  colour: number;
  voice: number;
}

/** Waits for one of `events` on `element`; true when it was the first. */
function next(element: HTMLMediaElement, ...events: string[]): Promise<boolean> {
  return new Promise((resolve) => {
    const done = (event: Event): void => {
      for (const name of events) element.removeEventListener(name, done);
      resolve(event.type === events[0]);
    };
    for (const name of events) element.addEventListener(name, done);
  });
}

/** The colour tables, fetched once each, for both stages. */
const tables = new Map<string, Promise<Float32Array>>();

/** The table of 2³ points that changes no colour, red fastest. */
const IDENTITY = new Float32Array([
  0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1,
]);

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
  /**
   * The picture of the video as a still image, shown in its place while
   * the stage waits under the other in a dissolve (ADR 0030, item 12).
   */
  still: HTMLCanvasElement;
  colour: HTMLCanvasElement;
  /** The treated voice, heard instead of the sound of the proxy. */
  voice: HTMLAudioElement;
  /** Over the picture of the clip and under its subtitles: its overlays. */
  overlayHost: HTMLElement;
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
  /** The rate of the video of the clip the stage holds. */
  private fps = 30;
  private colourClip = -1;
  /** The picture is shown as a still image instead of the video. */
  private stilled = false;
  /**
   * The still covers the video, which plays on under it, over the jump of a
   * cut (ADR 0031, item 19): the layers of the frames under it wait for the
   * still to go, so the whole stage changes at once.
   */
  private covered = false;
  /** The frame the layers wait to show while the still covers the video. */
  private coveredTime: number | null = null;
  private voiceClip = -1;
  /** "Antes/Depois": the sound of the proxy is heard instead of the voice. */
  private bypass = false;
  private readonly unfollow: () => void;
  private readonly onVoiceError: () => void;
  private renderer: ColourRenderer | null = null;
  private box: Box = { left: 0, top: 0, width: 0, height: 0 };
  /** The size of the export of the format of the sequence, in pixels. */
  private format: { width: number; height: number } | null = null;
  /** The box of the clip inside the container. */
  private clipSize: Box = { left: 0, top: 0, width: 0, height: 0 };
  /** Bumped by each preparation: one overtaken by another stops. */
  private preparing = 0;
  private sceneTag = 0;
  /** The clip of each scene given to the subtitle layer. */
  private readonly sceneClip = new Map<number, number>();
  private captionsFrozen = false;
  private handle = 0;
  private readonly onSeeked: () => void;
  private readonly onMetadata: () => void;
  private readonly overlays: StageOverlays;

  constructor(parts: StageParts) {
    this.parts = parts;
    this.overlays = new StageOverlays(parts.overlayHost);
    const { video } = parts;
    const onFrame = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
      this.renderOrWait(metadata.mediaTime);
      this.handle = video.requestVideoFrameCallback(onFrame);
    };
    this.handle = video.requestVideoFrameCallback(onFrame);
    this.onSeeked = () => this.renderOrWait(video.currentTime);
    this.onMetadata = () => this.layout();
    video.addEventListener("seeked", this.onSeeked);
    video.addEventListener("loadedmetadata", this.onMetadata);
    this.unfollow = followVoice(video, parts.voice, STAGE_FOLLOW);
    this.onVoiceError = () => reportMediaError(parts.voice);
    parts.voice.addEventListener("error", this.onVoiceError);
  }

  destroy(): void {
    this.preparing += 1;
    this.parts.video.cancelVideoFrameCallback(this.handle);
    this.parts.video.removeEventListener("seeked", this.onSeeked);
    this.parts.video.removeEventListener("loadedmetadata", this.onMetadata);
    this.parts.voice.removeEventListener("error", this.onVoiceError);
    this.unfollow();
    this.overlays.clear();
  }

  /**
   * Shows the picture as a still image of the frame the video is on, with
   * the video out of the composition, or the video again (ADR 0030, item
   * 12). Two videos shown one over the other made the WebView2 present the
   * frames of the one playing off by a frame (the proof of the item); one
   * video and an image did not. The colour canvas keeps its last frame,
   * over the still.
   */
  setStill(still: boolean): void {
    if (still === this.stilled) return;
    const { video, still: canvas } = this.parts;
    this.stilled = still;
    // A still of a transition takes the place of the cover of a jump.
    this.covered = false;
    this.coveredTime = null;
    if (still && video.videoWidth > 0) {
      canvas.width = video.videoWidth;
      canvas.height = video.videoHeight;
      canvas.getContext("2d")?.drawImage(video, 0, 0);
      canvas.style.width = video.style.width;
      canvas.style.height = video.style.height;
      canvas.style.transform = video.style.transform;
      canvas.style.display = "block";
      video.style.visibility = "hidden";
      return;
    }
    canvas.style.display = "none";
    video.style.visibility = "";
  }

  /**
   * Covers the video with a still image of the frame it is on, while the
   * video stays in the composition and plays on under it (ADR 0031, item
   * 19), or takes the still away and shows the layers of the frame the
   * video got to. Returns whether it covered or uncovered: a stage still for
   * a transition, or with no picture yet, is not covered.
   */
  cover(cover: boolean): boolean {
    const { video, still: canvas } = this.parts;
    if (cover) {
      if (this.stilled || this.covered || video.videoWidth === 0) return false;
      canvas.width = video.videoWidth;
      canvas.height = video.videoHeight;
      canvas.getContext("2d")?.drawImage(video, 0, 0);
      canvas.style.width = video.style.width;
      canvas.style.height = video.style.height;
      canvas.style.transform = video.style.transform;
      canvas.style.display = "block";
      this.covered = true;
      return true;
    }
    if (!this.covered) return false;
    this.covered = false;
    canvas.style.display = "none";
    const waiting = this.coveredTime;
    this.coveredTime = null;
    if (waiting !== null) this.render(waiting);
    return true;
  }

  private renderOrWait(time: number): void {
    if (this.covered) this.coveredTime = time;
    else this.render(time);
  }

  /** "Antes/Depois": only which of the two sounds is heard changes. */
  setBypass(bypass: boolean): void {
    this.bypass = bypass;
    this.mute();
  }

  private mute(): void {
    const voiced = this.layers?.voiceUrl !== null && this.layers?.voiceUrl !== undefined;
    this.parts.video.muted = voiced && !this.bypass;
    this.parts.voice.muted = this.bypass;
  }

  /** Where the layers of each clip come from; the next preparation uses them. */
  setLayers(layersOf: LayersOf): void {
    this.layersOf = layersOf;
  }

  /**
   * The box of the format of the sequence in the panel, and the size of the
   * export of that format, in pixels, when the sequence has one: the clip
   * is then placed in it as the export places it.
   */
  setBox(box: Box, format: { width: number; height: number } | null): void {
    this.box = box;
    this.format = format;
    const { container } = this.parts;
    container.style.left = `${box.left}px`;
    container.style.top = `${box.top}px`;
    container.style.width = `${box.width}px`;
    container.style.height = `${box.height}px`;
    this.layout();
  }

  /** The clip of the scene `tag`, -1 if unknown (for the probes). */
  clipOfScene(tag: number): number {
    return this.sceneClip.get(tag) ?? -1;
  }

  /**
   * The subtitles stand still while it plays (the passes without the layer
   * of the probe of S14-A5), or follow the picture again.
   */
  freezeCaptions(frozen: boolean): void {
    this.captionsFrozen = frozen;
  }

  tags(): StageTags {
    return {
      picture: this.clip,
      captions: this.sceneClip.get(this.parts.stats.drawnTag) ?? -1,
      colour: this.colourClip,
      voice: this.voiceClip,
    };
  }

  /**
   * Gets the layers ready for `clip`, whose picture the element shows at
   * `seconds`: the subtitle engine has its scene, the colour its table and
   * the voice can play from there. The frame of the entry is drawn with
   * them before the stage is shown.
   */
  async prepare(clip: PlayClip, seconds: number): Promise<void> {
    this.preparing += 1;
    const run = this.preparing;
    const layers = this.layersOf(clip);
    this.layers = layers;
    this.clip = clip.index;
    this.fps = clip.fps;
    this.mute();
    this.layout();
    this.overlays.set(layers?.overlays ?? [], layers?.removed ?? [], this.pictureAspect());
    this.sceneTag += 1;
    const tag = this.sceneTag;
    this.sceneClip.set(tag, clip.index);
    // Only the recent scenes are kept: those in flight, and those the
    // probes still name in the frames they read.
    for (const old of this.sceneClip.keys()) if (old < tag - 64) this.sceneClip.delete(old);
    const captions = this.parts.captions();
    await Promise.all([
      captions?.load(layers?.captions ?? null, tag) ?? Promise.resolve(),
      this.loadColour(clip.index, layers?.frame?.colour ?? null, run),
      this.loadVoice(clip.index, layers?.voiceUrl ?? null, seconds, run),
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
      this.colourClip = FAILED_LAYER;
      return;
    }
    this.colourClip = clip;
  }

  /** Parks the voice of the clip on `seconds` of its video, ready to play. */
  private async loadVoice(
    clip: number,
    url: string | null,
    seconds: number,
    run: number,
  ): Promise<void> {
    const voice = this.parts.voice;
    if (url === null) {
      if (voice.getAttribute("src") !== null) {
        voice.pause();
        voice.removeAttribute("src");
        voice.load();
      }
      this.voiceClip = clip;
      return;
    }
    if (voice.getAttribute("src") !== url) {
      voice.src = url;
      if (!(await next(voice, "loadeddata", "error"))) {
        if (run === this.preparing) this.voiceClip = FAILED_LAYER;
        return;
      }
      if (run !== this.preparing) return;
    }
    if (Math.abs(voice.currentTime - seconds) > 1e-3 || voice.seeking) {
      voice.currentTime = seconds;
      const sought = await next(voice, "seeked", "error");
      if (run !== this.preparing) return;
      if (!sought) {
        this.voiceClip = FAILED_LAYER;
        return;
      }
    }
    // Enough is buffered to start at the entry with the picture.
    if (voice.readyState < HTMLMediaElement.HAVE_FUTURE_DATA) {
      const buffered = await next(voice, "canplay", "error");
      if (run !== this.preparing) return;
      if (!buffered) {
        this.voiceClip = FAILED_LAYER;
        return;
      }
    }
    this.voiceClip = clip;
  }

  /** Height over width of the picture of the video of the clip, as exported. */
  private pictureAspect(): number {
    const { video } = this.parts;
    const output =
      this.layers?.frame?.output ??
      (video.videoHeight > 0 ? { width: video.videoWidth, height: video.videoHeight } : null);
    return output === null ? 9 / 16 : output.height / output.width;
  }

  /** The box of the clip in the format of the sequence, and the picture in it. */
  private layout(): void {
    const { video, clipBox } = this.parts;
    const output =
      this.layers?.frame?.output ??
      (video.videoHeight > 0 ? { width: video.videoWidth, height: video.videoHeight } : null);
    const box =
      this.format !== null && output !== null
        ? exportFitBox(
            { left: 0, top: 0, width: this.box.width, height: this.box.height },
            this.format,
            output,
          )
        : fitBox(
            this.box.width,
            this.box.height,
            output === null ? 16 / 9 : output.width / output.height,
          );
    this.clipSize = { left: 0, top: 0, width: box.width, height: box.height };
    clipBox.style.left = `${box.left}px`;
    clipBox.style.top = `${box.top}px`;
    clipBox.style.width = `${box.width}px`;
    clipBox.style.height = `${box.height}px`;
    this.render(video.currentTime);
  }

  /**
   * Draws `rgb` (`width` × `height`, three bytes a pixel) on the colour
   * canvas in place of the frame of the video, where the frame is drawn,
   * through the colour of the clip, or `table`, or the identity table when
   * there is neither: the measurement of S14-A3 (ADR 0027, item 12) gives
   * the stage the lossless frame of the source the export reads.
   */
  async drawSource(
    rgb: Uint8Array,
    width: number,
    height: number,
    table: { url: string; size: number } | null,
  ): Promise<void> {
    const canvas = this.parts.colour;
    const colour = table ?? this.layers?.frame?.colour ?? null;
    this.renderer ??= new ColourRenderer(canvas);
    if (colour === null) this.renderer.setTable(IDENTITY, 2);
    else this.renderer.setTable(await tableOf(colour.url, colour.size), colour.size);
    canvas.style.display = "block";
    this.renderer.drawRgb(rgb, width, height);
  }

  /** Draws the frame of the source at `mediaTime` with the layers of the clip. */
  render(time: number): void {
    const { video, colour } = this.parts;
    if (video.videoWidth === 0) return;
    // The frame on screen, whether `time` is that of a presented frame or of a seek.
    const mediaTime = frameStartSeconds(time, this.fps);
    const frame = this.layers?.frame ?? null;
    const shown = frame === null ? WHOLE : (windowAt(frame.windows, mediaTime) ?? WHOLE);
    const placement = windowPlacement(this.clipSize, video.videoWidth, video.videoHeight, shown);
    place(video, placement);
    place(colour, placement);
    if (colour.style.display === "block" && this.renderer?.hasTable === true) {
      try {
        this.renderer.draw(video, video.videoWidth, video.videoHeight);
      } catch (error) {
        // A picture the canvas may not read: the clip plays on without its
        // colour, and the user is told (invariant 9).
        colour.style.display = "none";
        this.parts.onColourError(error instanceof Error ? error.message : String(error));
      }
    }
    this.overlays.show(mediaTime, !video.paused, video.playbackRate);
    if (!this.captionsFrozen) this.parts.captions()?.show(mediaTime);
  }
}
