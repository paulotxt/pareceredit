/**
 * The overlays of the clip on one stage of the player of the sequence (ADR
 * 0029, items 8 and 19): the B-roll and the logos of its video, kept to the
 * clip, drawn over the picture of the clip and under its subtitles, as the
 * export lays them over the picture of the video before fitting it into the
 * sequence. Plain DOM code, like the stage.
 */

import i18n from "@/i18n";
import { reportFailure } from "@/lib/backend";
import { overlayBox } from "@/features/tracks/OverlayLayer";
import { toOutput, type Removed } from "@/features/tracks/timemap";
import type { OverlayClip } from "@/features/tracks/types";

/** Drift of a B-roll from the picture, in seconds, beyond which it is put back. */
const RESYNC_SECONDS = 0.25;

interface Shown {
  clip: OverlayClip;
  box: HTMLDivElement;
  video: HTMLVideoElement | null;
}

export class StageOverlays {
  private shown: Shown[] = [];
  private removed: Removed[] = [];
  private readonly reported = new Set<string>();

  constructor(
    private readonly host: HTMLElement,
    private readonly report: (detail: string) => void = (detail) =>
      reportFailure("playback", detail),
  ) {}

  /**
   * The overlays of a clip, in its output time, and what it leaves out of
   * its video; `pictureAspect` is the height over the width of the picture
   * of the video as exported.
   */
  set(overlays: OverlayClip[], removed: Removed[], pictureAspect: number): void {
    this.clear();
    this.removed = removed;
    for (const clip of overlays.filter((overlay) => !overlay.missing)) {
      const box = document.createElement("div");
      const place = overlayBox(clip, pictureAspect);
      box.dataset.overlay = String(clip.id);
      Object.assign(box.style, {
        position: "absolute",
        left: `${place.left * 100}%`,
        top: `${place.top * 100}%`,
        width: `${place.width * 100}%`,
        height: `${place.height * 100}%`,
        opacity: String(clip.opacity),
        zIndex: String(clip.layer),
        visibility: "hidden",
      });
      const shown: Shown = { clip, box, video: null };
      if (clip.image) {
        const image = document.createElement("img");
        image.alt = "";
        image.style.cssText = "width:100%;height:100%;object-fit:fill";
        image.addEventListener("error", () => this.fail(shown, "the picture cannot be shown"));
        image.src = clip.url;
        box.append(image);
      } else {
        const video = document.createElement("video");
        video.muted = true;
        video.playsInline = true;
        video.preload = "auto";
        video.style.cssText = "width:100%;height:100%;object-fit:fill";
        video.addEventListener("error", () =>
          this.fail(shown, video.error?.message ?? "the video cannot be played"),
        );
        video.src = clip.url;
        box.append(video);
        shown.video = video;
      }
      this.host.append(box);
      this.shown.push(shown);
    }
  }

  /** Shows the overlays of the frame of the video at `mediaTime` seconds. */
  show(mediaTime: number, playing: boolean, rate = 1): void {
    const outputMs = toOutput(this.removed, mediaTime * 1000);
    for (const { clip, box, video } of this.shown) {
      const visible = outputMs >= clip.startMs && outputMs < clip.endMs;
      box.style.visibility = visible ? "visible" : "hidden";
      if (video === null) continue;
      if (!visible) {
        if (!video.paused) video.pause();
        continue;
      }
      const position = (clip.trimMs + outputMs - clip.startMs) / 1000;
      if (playing) {
        video.playbackRate = rate;
        if (Math.abs(video.currentTime - position) > RESYNC_SECONDS) video.currentTime = position;
        if (video.paused) {
          video.play().catch((error: unknown) => {
            if (error instanceof DOMException && error.name === "AbortError") return;
            this.failClip(clip, error instanceof Error ? error.message : String(error));
          });
        }
      } else {
        if (!video.paused) video.pause();
        if (Math.abs(video.currentTime - position) > 0.02) video.currentTime = position;
      }
    }
  }

  /** Takes every overlay away. */
  clear(): void {
    for (const { box, video } of this.shown) {
      video?.pause();
      video?.removeAttribute("src");
      box.remove();
    }
    this.shown = [];
  }

  private failClip(clip: OverlayClip, reason: string): void {
    const shown = this.shown.find((entry) => entry.clip.id === clip.id);
    if (shown !== undefined) this.fail(shown, reason);
  }

  /** The place of a file the webview cannot show says so; the file is named once. */
  private fail(shown: Shown, reason: string): void {
    const { clip, box } = shown;
    shown.video?.pause();
    shown.video = null;
    box.replaceChildren();
    box.textContent = i18n.t("tracks.overlay.unavailable", { name: clip.name });
    Object.assign(box.style, {
      opacity: "1",
      border: "1px dashed var(--color-warning)",
      color: "var(--color-warning)",
      fontSize: "10px",
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
    });
    if (this.reported.has(clip.path)) return;
    this.reported.add(clip.path);
    this.report(`overlay ${clip.name} (${clip.path}): ${reason}`);
  }
}
