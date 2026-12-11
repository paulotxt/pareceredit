import { Pause, Play } from "lucide-react";
import {
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type Ref,
} from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { formatTimecode, framesPerSecond } from "@/lib/format";
import type { AssetView } from "@/lib/types";
import { playhead } from "@/store/playhead";

export interface PlayerHandle {
  /** Jumps to a time in seconds. */
  seek: (seconds: number) => void;
}

/** A stretch of the media that playback jumps over, in seconds. */
export interface Skip {
  start: number;
  end: number;
}

/**
 * How far into the first frame after a cut a jump lands, in seconds: enough
 * for the rounding of a timestamp not to land on the frame before it, and
 * little enough for that frame to stay up for its whole time.
 */
const LANDING_SECONDS = 0.001;

/**
 * Where playback must jump to when the frame at `mediaTime` is presented,
 * or `null` when it just goes on.
 *
 * Frames are counted at `fps`. A cut removes the frames from the one nearest
 * to its start up to, not including, the one nearest to its end, as the
 * export does. The jump is made when the last frame before the cut is
 * presented, so no frame of the cut gets to the screen, and goes to the
 * start of the first frame after the cut.
 */
export function skipTarget(skips: readonly Skip[], mediaTime: number, fps: number): number | null {
  const frame = Math.round(mediaTime * fps);
  for (const skip of skips) {
    const firstCut = Math.round(skip.start * fps);
    const firstKept = Math.round(skip.end * fps);
    // A cut shorter than half a frame removes no frame.
    if (firstKept > firstCut && frame >= firstCut - 1 && frame < firstKept) {
      return firstKept / fps + LANDING_SECONDS;
    }
  }
  return null;
}

/**
 * How far the treated voice may drift from the picture before it is put
 * back, in seconds: about two frames, below what lips show, and above the
 * jitter of `currentTime` between two elements.
 */
export const VOICE_DRIFT_SECONDS = 0.08;

/** The treated voice played beside the picture of the proxy. */
export interface Voice {
  /** The voice after the chain, on the source timeline. */
  url: string;
  /** Plays the sound of the proxy instead, without stopping anything. */
  bypass: boolean;
}

const isTyping = (target: EventTarget | null): boolean =>
  target instanceof HTMLInputElement ||
  target instanceof HTMLTextAreaElement ||
  target instanceof HTMLSelectElement ||
  (target instanceof HTMLElement && target.isContentEditable);

/**
 * Plays the proxy of one asset.
 *
 * The timecode and the position bar are written straight to the DOM on every
 * presented frame: going through React state would re-render on each frame.
 *
 * While playing, the stretches in `skips` (the accepted cuts) are jumped
 * over, so what is heard and seen is the result. Paused, any point of the
 * original can still be reached. The jump is a seek on the one element,
 * made without pausing it: the seek starts as the last frame before the cut
 * goes to the screen and the next frame shown is the first after the cut
 * (docs/adr/0012 has the measurements and what else was tried).
 *
 * With a `voice`, a second element plays the treated voice and follows the
 * video: it starts, stops and seeks with it (so the jumps over cuts too) and
 * is put back when it drifts. Both always play: the bypass only swaps which
 * one is muted, so comparing before and after never interrupts playback.
 */
export function Player({
  asset,
  skips = [],
  overlay,
  onFrame,
  voice = null,
  ref,
}: {
  asset: Pick<AssetView, "proxyUrl" | "proxyFrameRate" | "durationMs">;
  skips?: readonly Skip[];
  /** Drawn over the picture, at its size (subtitles, safe areas). */
  overlay?: ReactNode;
  /** Told the media time of every frame shown, playing, paused or seeking. */
  onFrame?: (mediaTime: number) => void;
  voice?: Voice | null;
  ref?: Ref<PlayerHandle>;
}) {
  const { t } = useTranslation();
  const video = useRef<HTMLVideoElement>(null);
  const voiceElement = useRef<HTMLAudioElement>(null);
  const voiceUrl = voice?.url ?? null;
  const bypass = voice?.bypass ?? false;
  const frameListener = useRef(onFrame);
  useEffect(() => {
    frameListener.current = onFrame;
  }, [onFrame]);
  const [pictureBox, setPictureBox] = useState<CSSProperties>({ display: "none" });
  const timecode = useRef<HTMLSpanElement>(null);
  const position = useRef<HTMLInputElement>(null);
  const [playing, setPlaying] = useState(false);
  const fps = framesPerSecond(asset.proxyFrameRate) ?? 30;
  // Read by the frame callback, which must not restart when the cuts change.
  const skipList = useRef(skips);
  useEffect(() => {
    skipList.current = skips;
  }, [skips]);
  const duration = asset.durationMs / 1000;

  useImperativeHandle(ref, () => ({
    seek: (seconds) => {
      playhead.seconds = seconds;
      if (video.current !== null) video.current.currentTime = seconds;
    },
  }));

  // Timecode and position follow the video, outside the React render cycle.
  useEffect(() => {
    const element = video.current;
    if (element === null) return;
    const show = (): void => {
      playhead.seconds = element.currentTime;
      if (timecode.current !== null) {
        timecode.current.textContent = formatTimecode(element.currentTime, fps);
      }
      if (position.current !== null && document.activeElement !== position.current) {
        position.current.value = String(element.currentTime);
      }
    };
    /** Jumps over the cut that begins after the frame at `mediaTime`, if one does. */
    const jumpIfDue = (mediaTime: number): void => {
      if (element.paused) return;
      const target = skipTarget(skipList.current, mediaTime, fps);
      if (target !== null) element.currentTime = Math.min(target, element.duration || target);
    };
    let handle = 0;
    const onFrame = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
      // The time of the frame itself: `currentTime` has already moved on.
      frameListener.current?.(metadata.mediaTime);
      jumpIfDue(metadata.mediaTime);
      show();
      handle = element.requestVideoFrameCallback(onFrame);
    };
    const onSeeked = (): void => {
      frameListener.current?.(element.currentTime);
      show();
    };
    // Started from a pause on the last frame before a cut, the next frame
    // presented would already be one of the cut.
    const onPlay = (): void => jumpIfDue(element.currentTime);
    handle = element.requestVideoFrameCallback(onFrame);
    element.addEventListener("seeked", onSeeked);
    element.addEventListener("play", onPlay);
    show();
    return () => {
      element.cancelVideoFrameCallback(handle);
      element.removeEventListener("seeked", onSeeked);
      element.removeEventListener("play", onPlay);
    };
  }, [asset.proxyUrl, fps]);

  // The treated voice follows the picture.
  useEffect(() => {
    const picture = video.current;
    const sound = voiceElement.current;
    if (picture === null || sound === null || voiceUrl === null) return;
    const align = (): void => {
      sound.currentTime = picture.currentTime;
    };
    const start = (): void => {
      align();
      void sound.play().catch(() => {
        // Refused (no gesture yet): the next play of the video retries.
      });
    };
    const stop = (): void => {
      sound.pause();
      align();
    };
    let handle = 0;
    const check = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
      if (!picture.paused && !picture.seeking && !sound.seeking) {
        if (Math.abs(sound.currentTime - metadata.mediaTime) > VOICE_DRIFT_SECONDS) align();
        if (sound.paused) start();
      }
      handle = picture.requestVideoFrameCallback(check);
    };
    picture.addEventListener("play", start);
    picture.addEventListener("pause", stop);
    picture.addEventListener("seeking", align);
    handle = picture.requestVideoFrameCallback(check);
    // A voice that arrives while playing joins in.
    if (picture.paused) align();
    else start();
    return () => {
      picture.cancelVideoFrameCallback(handle);
      picture.removeEventListener("play", start);
      picture.removeEventListener("pause", stop);
      picture.removeEventListener("seeking", align);
      sound.pause();
    };
  }, [asset.proxyUrl, voiceUrl]);

  // Before and after: only which element is heard changes.
  useEffect(() => {
    const picture = video.current;
    if (picture !== null) picture.muted = voiceUrl !== null && !bypass;
    if (voiceElement.current !== null) voiceElement.current.muted = bypass;
  }, [asset.proxyUrl, voiceUrl, bypass]);

  // The overlay covers exactly the picture, whatever the size of the panel.
  useEffect(() => {
    const element = video.current;
    if (element === null) return;
    const measure = (): void => {
      if (element.videoWidth === 0) return;
      setPictureBox({
        left: element.offsetLeft,
        top: element.offsetTop,
        width: element.offsetWidth,
        height: element.offsetHeight,
      });
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    element.addEventListener("loadedmetadata", measure);
    measure();
    return () => {
      observer.disconnect();
      element.removeEventListener("loadedmetadata", measure);
    };
  }, [asset.proxyUrl]);

  // Space, arrows and J/K/L, as in every editor.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      const element = video.current;
      if (
        element === null ||
        isTyping(event.target) ||
        event.ctrlKey ||
        event.altKey ||
        event.metaKey
      ) {
        return;
      }
      const step = (seconds: number): void => {
        element.pause();
        element.currentTime = Math.min(duration, Math.max(0, element.currentTime + seconds));
      };
      switch (event.key) {
        case " ":
          // A focused button already reacts to Space.
          if (event.target instanceof HTMLButtonElement) return;
          void (element.paused ? element.play() : element.pause());
          break;
        case "k":
          element.pause();
          break;
        case "l":
          void element.play();
          break;
        case "j":
          step(-5);
          break;
        case "ArrowLeft":
          step(event.shiftKey ? -1 : -1 / fps);
          break;
        case "ArrowRight":
          step(event.shiftKey ? 1 : 1 / fps);
          break;
        default:
          return;
      }
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [duration, fps]);

  if (asset.proxyUrl === null) {
    return <p className="text-sm text-muted">{t("player.waitingProxy")}</p>;
  }

  return (
    <div
      aria-label={t("player.label")}
      role="group"
      className="flex min-h-0 w-full flex-1 flex-col gap-2"
    >
      <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden rounded-lg bg-black">
        <video
          // A new element per source: no frame of the previous asset lingers.
          key={asset.proxyUrl}
          ref={video}
          src={asset.proxyUrl}
          preload="auto"
          playsInline
          className="max-h-full max-w-full"
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onClick={(event) =>
            void (event.currentTarget.paused
              ? event.currentTarget.play()
              : event.currentTarget.pause())
          }
        />
        {voiceUrl !== null && (
          <audio
            key={voiceUrl}
            ref={voiceElement}
            src={voiceUrl}
            preload="auto"
            data-testid="voice"
          />
        )}
        {overlay !== undefined && (
          <div className="pointer-events-none absolute" style={pictureBox}>
            {overlay}
          </div>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-3">
        <Button
          size="icon"
          aria-label={playing ? t("player.pause") : t("player.play")}
          onClick={() => {
            const element = video.current;
            if (element !== null) void (element.paused ? element.play() : element.pause());
          }}
        >
          {playing ? <Pause aria-hidden /> : <Play aria-hidden />}
        </Button>
        <input
          ref={position}
          type="range"
          aria-label={t("player.position")}
          min={0}
          max={duration}
          step={1 / fps}
          defaultValue={0}
          className="min-w-0 flex-1 accent-accent"
          onInput={(event) => {
            if (video.current !== null)
              video.current.currentTime = Number(event.currentTarget.value);
          }}
          // Give the keyboard back to the player shortcuts.
          onPointerUp={(event) => event.currentTarget.blur()}
        />
        <span ref={timecode} className="font-mono text-sm tabular-nums">
          {formatTimecode(0, fps)}
        </span>
      </div>
    </div>
  );
}
