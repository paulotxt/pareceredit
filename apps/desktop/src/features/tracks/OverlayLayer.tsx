import { useImperativeHandle, useLayoutEffect, useRef, useState, type Ref } from "react";
import { useTranslation } from "react-i18next";

import { reportFailure } from "@/lib/backend";

import { toOutput, type Removed } from "./timemap";
import type { OverlayClip } from "./types";

export interface OverlayLayerHandle {
  /** Shows the overlays of the source frame presented at `mediaTime` seconds. */
  show: (mediaTime: number, playing: boolean, rate: number) => void;
}

/** Drift of a B-roll from the picture, in seconds, beyond which it is put back. */
const RESYNC_SECONDS = 0.25;

/** The box of an overlay on the picture, in fractions of its size. */
export function overlayBox(
  clip: Pick<OverlayClip, "x" | "y" | "width" | "aspect">,
  pictureAspect: number,
): { left: number; top: number; width: number; height: number } {
  // The width is a fraction of the picture's width; the height keeps the
  // file's proportions on a picture of `pictureAspect` (height over width).
  const height = (clip.width * clip.aspect) / pictureAspect;
  return {
    left: clip.x - clip.width / 2,
    top: clip.y - height / 2,
    width: clip.width,
    height,
  };
}

/**
 * The overlays over the player (docs/adr/0019-decisoes-da-sprint-8.md,
 * item 13): one `<video>` or `<img>` per piece, shown between its two
 * instants of the output and kept on the clock of the frames. A file the
 * webview cannot play is named once in a notice, and its place says the
 * preview is unavailable: nothing else is drawn there.
 */
export function OverlayLayer({
  ref,
  overlays,
  removed,
  pictureAspect,
}: {
  ref?: Ref<OverlayLayerHandle>;
  overlays: OverlayClip[];
  removed: Removed[];
  /** Height over width of the exported picture. */
  pictureAspect: number;
}) {
  const { t } = useTranslation();
  const boxes = useRef(new Map<number, HTMLDivElement>());
  const videos = useRef(new Map<number, HTMLVideoElement>());
  const [failed, setFailed] = useState<ReadonlySet<number>>(new Set());
  const reported = useRef(new Set<string>());
  const shown = overlays.filter((clip) => !clip.missing);

  const fail = (clip: OverlayClip, reason: string): void => {
    setFailed((current) => new Set(current).add(clip.id));
    if (reported.current.has(clip.path)) return;
    reported.current.add(clip.path);
    reportFailure("playback", `overlay ${clip.name} (${clip.path}): ${reason}`);
  };

  /** The last frame shown: applied again after every render. */
  const last = useRef({ mediaTime: 0, playing: false, rate: 1 });
  const show = (mediaTime: number, playing: boolean, rate: number): void => {
    last.current = { mediaTime, playing, rate };
    const outputMs = toOutput(removed, mediaTime * 1000);
    for (const clip of shown) {
      const box = boxes.current.get(clip.id);
      if (box === undefined) continue;
      const visible = outputMs >= clip.startMs && outputMs < clip.endMs;
      box.style.visibility = visible ? "visible" : "hidden";
      const video = videos.current.get(clip.id);
      if (video === undefined) continue;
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
            fail(clip, error instanceof Error ? error.message : String(error));
          });
        }
      } else {
        if (!video.paused) video.pause();
        // Paused, the frame shown is the one of the playhead.
        if (Math.abs(video.currentTime - position) > 0.02) video.currentTime = position;
      }
    }
  };
  useImperativeHandle(ref, () => ({ show }));
  // A new or changed piece shows at once, even with the player paused.
  useLayoutEffect(() => {
    const { mediaTime, playing, rate } = last.current;
    show(mediaTime, playing, rate);
  });

  return (
    <div aria-hidden className="pointer-events-none absolute inset-0 overflow-hidden">
      {shown.map((clip) => {
        const box = overlayBox(clip, pictureAspect);
        const style = {
          left: `${box.left * 100}%`,
          top: `${box.top * 100}%`,
          width: `${box.width * 100}%`,
          height: `${box.height * 100}%`,
          opacity: clip.opacity,
          zIndex: clip.layer,
        };
        const setBox = (element: HTMLDivElement | null): void => {
          if (element === null) boxes.current.delete(clip.id);
          else boxes.current.set(clip.id, element);
        };
        if (failed.has(clip.id)) {
          return (
            <div
              key={clip.id}
              ref={setBox}
              data-overlay={clip.id}
              className="absolute flex items-center justify-center border border-dashed border-warning text-[10px] text-warning"
              style={{ ...style, opacity: 1 }}
            >
              {t("tracks.overlay.unavailable", { name: clip.name })}
            </div>
          );
        }
        return (
          <div key={clip.id} ref={setBox} data-overlay={clip.id} className="absolute" style={style}>
            {clip.image ? (
              <img
                src={clip.url}
                alt=""
                className="size-full object-fill"
                onError={() => fail(clip, "the picture cannot be shown")}
              />
            ) : (
              <video
                ref={(element) => {
                  if (element === null) videos.current.delete(clip.id);
                  else videos.current.set(clip.id, element);
                }}
                src={clip.url}
                muted
                playsInline
                preload="auto"
                className="size-full object-fill"
                onError={(event) =>
                  fail(clip, event.currentTarget.error?.message ?? "the video cannot be played")
                }
              />
            )}
          </div>
        );
      })}
    </div>
  );
}
