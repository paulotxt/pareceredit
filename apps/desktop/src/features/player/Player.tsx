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
import { ColourRenderer, fetchTable } from "@/features/frame/colourGl";
import { windowAt, type WindowKey } from "@/features/frame/types";
import { playMedia, reportMediaError } from "@/lib/backend";
import { formatTimecode, framesPerSecond } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type { AssetView } from "@/lib/types";
import { playhead } from "@/store/playhead";

export interface PlayerHandle {
  /** Jumps to a time in seconds. */
  seek: (seconds: number) => void;
}

/** A stretch of the media that playback jumps over, in seconds. */
/**
 * What the export does to the picture, shown the same way (ADR 0020,
 * items 14, 17 and 19): the output proportions, the window of each frame
 * and the colour table.
 */
export interface PlayerFrame {
  /** Output width over height. */
  aspect: number;
  /** The window by source time; empty shows the whole picture. */
  windows: WindowKey[];
  /** The colour table Rust serves, or null without colour. */
  colour: { url: string; size: number } | null;
}

const WHOLE: WindowKey = { atUs: 0, x: 0, y: 0, width: 1, height: 1 };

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
 * Drift of the treated voice from the picture, in seconds, under which it is
 * left alone. Above it the voice plays slightly faster or slower until it
 * is back: no seek, so nothing is heard. The voice starts about 50 ms late
 * (the start-up of the audio element) and catches up in about a second.
 */
export const VOICE_DRIFT_SECONDS = 0.015;

/** Drift beyond which the voice is put back by a seek, in seconds. */
export const VOICE_RESYNC_SECONDS = 0.25;

/** Largest change of the voice's speed while it catches up. */
const MAX_RATE_CHANGE = 0.05;

/** Frames averaged to judge the drift: one reading jitters by a frame. */
const DRIFT_WINDOW = 10;

/**
 * Speed of the voice that brings back a `drift` (voice minus picture, in
 * seconds) of the average of the last frames, or `null` when only a seek
 * will do.
 */
export function catchUpRate(drift: number): number | null {
  if (Math.abs(drift) > VOICE_RESYNC_SECONDS) return null;
  if (Math.abs(drift) <= VOICE_DRIFT_SECONDS) return 1;
  return 1 - Math.min(MAX_RATE_CHANGE, Math.max(-MAX_RATE_CHANGE, drift * 2));
}

/** The treated voice played beside the picture of the proxy. */
export interface Voice {
  /** The voice after the chain, on the source timeline. */
  url: string;
  /** Plays the sound of the proxy instead, without stopping anything. */
  bypass: boolean;
}

/** The I and O marks of the player, in seconds of the media. */
export interface Marks {
  in: number | null;
  out: number | null;
}

const NO_MARKS: Marks = { in: null, out: null };

/**
 * `marks` with one of them set at `seconds`. A mark that would end up on the
 * wrong side of the other one clears that other one: the stretch is always
 * from the in mark forward.
 */
export function withMark(marks: Marks, which: "in" | "out", seconds: number): Marks {
  if (which === "in") {
    return { in: seconds, out: marks.out !== null && marks.out > seconds ? marks.out : null };
  }
  return { out: seconds, in: marks.in !== null && marks.in < seconds ? marks.in : null };
}

/** The next speed of J or L pressed again: 1×, 2×, 4× and no faster. */
export function nextShuttleRate(rate: number): number {
  return Math.min(4, rate * 2);
}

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
 * plays a little faster or slower when it drifts. Both always play: the bypass only swaps which
 * one is muted, so comparing before and after never interrupts playback.
 */
export function Player({
  asset,
  skips = [],
  overlay,
  onFrame,
  voice = null,
  onCutRange,
  onPlayingChange,
  frame = null,
  ref,
}: {
  asset: Pick<AssetView, "proxyUrl" | "proxyFrameRate" | "durationMs">;
  /** The format, window and colour of the export; null shows the source. */
  frame?: PlayerFrame | null;
  skips?: readonly Skip[];
  /** Drawn over the picture, at its size (subtitles, safe areas). */
  overlay?: ReactNode;
  /** Told the media time of every frame shown, playing, paused or seeking. */
  onFrame?: (mediaTime: number, rate: number) => void;
  voice?: Voice | null;
  /**
   * Cuts the stretch between the I and O marks, in seconds of the media, when
   * Delete is pressed. Without it the marks are not offered. The marks belong
   * to one media: give the player a `key` per media to start without them.
   */
  onCutRange?: (start: number, end: number) => void;
  /** Told when playback starts and stops (the sound effects follow it). */
  onPlayingChange?: (playing: boolean) => void;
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
  const stage = useRef<HTMLDivElement>(null);
  const colourCanvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<ColourRenderer | null>(null);
  const [colourError, setColourError] = useState<string | null>(null);
  const framed = frame !== null && frame.windows.length > 0;
  const coloured = frame?.colour !== null && frame?.colour !== undefined;
  // Read on every frame, outside React.
  const frameNow = useRef(frame);
  useEffect(() => {
    frameNow.current = frame;
  }, [frame]);
  /** The box of the output picture inside the stage, in framed mode. */
  const viewport = useRef({ left: 0, top: 0, width: 0, height: 0 });
  /**
   * Places the picture for the frame at `mediaTime` and draws its colour:
   * the window of the frame fills the viewport (a scale and a translation
   * of the whole picture), and the canvas of the colour lies exactly over
   * the video.
   */
  const showFrame = useRef((mediaTime: number): void => {
    const element = video.current;
    const current = frameNow.current;
    if (element === null || current === null || element.videoWidth === 0) return;
    const canvas = colourCanvas.current;
    if (current.windows.length > 0) {
      const box = viewport.current;
      const shown = windowAt(current.windows, mediaTime) ?? WHOLE;
      const scale = 1 / shown.width;
      const width = box.width;
      const height = (box.width * element.videoHeight) / element.videoWidth;
      const x = box.left - shown.x * width * scale;
      const y = box.top - shown.y * height * scale;
      for (const target of [element, canvas]) {
        if (target === null) continue;
        target.style.width = `${width}px`;
        target.style.height = `${height}px`;
        target.style.transform = `translate(${x}px, ${y}px) scale(${scale})`;
      }
    }
    if (canvas !== null && renderer.current?.hasTable === true) {
      renderer.current.draw(element, element.videoWidth, element.videoHeight);
    }
  });
  const timecode = useRef<HTMLSpanElement>(null);
  const position = useRef<HTMLInputElement>(null);
  const [playing, setPlaying] = useState(false);
  const playingListener = useRef(onPlayingChange);
  useEffect(() => {
    playingListener.current = onPlayingChange;
  }, [onPlayingChange]);
  useEffect(() => {
    playingListener.current?.(playing);
  }, [playing]);
  const [marks, setMarks] = useState<Marks>(NO_MARKS);
  // Read by the key handler, which is not re-attached for every mark.
  const marksNow = useRef(marks);
  useEffect(() => {
    marksNow.current = marks;
  }, [marks]);
  const cutRange = useRef(onCutRange);
  useEffect(() => {
    cutRange.current = onCutRange;
  }, [onCutRange]);
  /** Playing backwards (J): the speed, and the frame request that drives it. */
  const reverse = useRef<{ rate: number; handle: number; last: number } | null>(null);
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
      showFrame.current(metadata.mediaTime);
      frameListener.current?.(metadata.mediaTime, element.playbackRate);
      jumpIfDue(metadata.mediaTime);
      show();
      handle = element.requestVideoFrameCallback(onFrame);
    };
    const onSeeked = (): void => {
      showFrame.current(element.currentTime);
      frameListener.current?.(element.currentTime, element.playbackRate);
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
    const drifts: number[] = [];
    const align = (): void => {
      drifts.length = 0;
      sound.playbackRate = picture.playbackRate;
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
    const check = (): void => {
      if (!picture.paused && !picture.seeking && !sound.seeking) {
        if (sound.paused) start();
        else {
          // Both read now: the time of the frame lags `currentTime`.
          drifts.push(sound.currentTime - picture.currentTime);
          if (drifts.length > DRIFT_WINDOW) drifts.shift();
          const drift = drifts.reduce((sum, value) => sum + value, 0) / drifts.length;
          const rate = drifts.length < DRIFT_WINDOW ? 1 : catchUpRate(drift);
          if (rate === null) align();
          else sound.playbackRate = rate * picture.playbackRate;
        }
      }
      handle = picture.requestVideoFrameCallback(check);
    };
    picture.addEventListener("play", start);
    picture.addEventListener("pause", stop);
    picture.addEventListener("seeking", align);
    picture.addEventListener("ratechange", align);
    handle = picture.requestVideoFrameCallback(check);
    // A voice that arrives while playing joins in.
    if (picture.paused) align();
    else start();
    return () => {
      picture.cancelVideoFrameCallback(handle);
      picture.removeEventListener("play", start);
      picture.removeEventListener("pause", stop);
      picture.removeEventListener("seeking", align);
      picture.removeEventListener("ratechange", align);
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
  // Framed, the picture is the output's: the largest box of its
  // proportions inside the stage.
  const aspect = framed ? frame.aspect : null;
  useEffect(() => {
    const element = video.current;
    const area = stage.current;
    if (element === null || area === null) return;
    const measure = (): void => {
      if (element.videoWidth === 0) return;
      if (aspect !== null) {
        const width = Math.min(area.clientWidth, area.clientHeight * aspect);
        const height = width / aspect;
        const left = (area.clientWidth - width) / 2;
        const top = (area.clientHeight - height) / 2;
        viewport.current = { left, top, width, height };
        setPictureBox({ left, top, width, height });
        showFrame.current(element.currentTime);
        return;
      }
      for (const target of [element, colourCanvas.current]) {
        if (target === null) continue;
        target.style.width = "";
        target.style.height = "";
        target.style.transform = "";
      }
      setPictureBox({
        left: element.offsetLeft,
        top: element.offsetTop,
        width: element.offsetWidth,
        height: element.offsetHeight,
      });
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    observer.observe(area);
    element.addEventListener("loadedmetadata", measure);
    measure();
    return () => {
      observer.disconnect();
      element.removeEventListener("loadedmetadata", measure);
    };
  }, [asset.proxyUrl, aspect]);

  // A new window track: the paused frame moves at once.
  useEffect(() => {
    const element = video.current;
    if (element !== null) showFrame.current(element.currentTime);
  }, [frame?.windows]);

  // The colour table, fetched once per change of the colour.
  const colourUrl = frame?.colour?.url ?? null;
  const colourSize = frame?.colour?.size ?? 0;
  useEffect(() => {
    const canvas = colourCanvas.current;
    if (colourUrl === null || canvas === null) return;
    let cancelled = false;
    setColourError(null);
    void (async () => {
      try {
        renderer.current ??= new ColourRenderer(canvas);
        const table = await fetchTable(colourUrl, colourSize);
        if (cancelled) return;
        renderer.current.setTable(table, colourSize);
        const element = video.current;
        if (element !== null) showFrame.current(element.currentTime);
      } catch (error) {
        if (!cancelled) setColourError(error instanceof Error ? error.message : String(error));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [colourUrl, colourSize]);

  // Space, arrows, J/K/L, I/O and Delete, as in every editor.
  useEffect(() => {
    const stopReverse = (): void => {
      if (reverse.current === null) return;
      cancelAnimationFrame(reverse.current.handle);
      reverse.current = null;
    };
    /** Plays backwards at `rate` by moving the picture back every frame. */
    const playBackwards = (element: HTMLVideoElement, rate: number): void => {
      stopReverse();
      element.pause();
      const step = (now: number): void => {
        const state = reverse.current;
        if (state === null) return;
        const back = ((now - state.last) / 1000) * state.rate;
        state.last = now;
        element.currentTime = Math.max(0, element.currentTime - back);
        if (element.currentTime <= 0) {
          reverse.current = null;
          return;
        }
        state.handle = requestAnimationFrame(step);
      };
      reverse.current = { rate, last: performance.now(), handle: requestAnimationFrame(step) };
    };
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
        stopReverse();
        element.pause();
        element.currentTime = Math.min(duration, Math.max(0, element.currentTime + seconds));
      };
      const marking = cutRange.current !== undefined;
      switch (event.key) {
        case " ":
          // A focused button already reacts to Space.
          if (event.target instanceof HTMLButtonElement) return;
          stopReverse();
          element.playbackRate = 1;
          if (element.paused) playMedia(element);
          else element.pause();
          break;
        case "k":
          stopReverse();
          element.pause();
          element.playbackRate = 1;
          break;
        case "l":
          if (reverse.current !== null) {
            stopReverse();
            element.playbackRate = 1;
          } else if (!element.paused) {
            element.playbackRate = nextShuttleRate(element.playbackRate);
          } else {
            element.playbackRate = 1;
          }
          playMedia(element);
          break;
        case "j":
          element.playbackRate = 1;
          playBackwards(
            element,
            reverse.current === null ? 1 : nextShuttleRate(reverse.current.rate),
          );
          break;
        case "ArrowLeft":
          step(event.shiftKey ? -1 : -1 / fps);
          break;
        case "ArrowRight":
          step(event.shiftKey ? 1 : 1 / fps);
          break;
        case "i":
          if (!marking) return;
          setMarks((now) => withMark(now, "in", element.currentTime));
          break;
        case "o":
          if (!marking) return;
          setMarks((now) => withMark(now, "out", element.currentTime));
          break;
        case "Escape":
          if (!marking) return;
          setMarks(NO_MARKS);
          break;
        case "Delete":
        case "Backspace": {
          const marked = marksNow.current;
          if (!marking || marked.in === null || marked.out === null) return;
          cutRange.current?.(marked.in, marked.out);
          setMarks(NO_MARKS);
          break;
        }
        default:
          return;
      }
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      stopReverse();
    };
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
      <div
        ref={stage}
        className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden rounded-lg bg-black"
      >
        <video
          // A new element per source: no frame of the previous asset lingers.
          key={asset.proxyUrl}
          ref={video}
          src={asset.proxyUrl}
          preload="auto"
          playsInline
          className={
            framed ? "absolute top-0 left-0 max-w-none origin-top-left" : "max-h-full max-w-full"
          }
          data-framed={framed ? "true" : undefined}
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onClick={(event) => {
            if (event.currentTarget.paused) playMedia(event.currentTarget);
            else event.currentTarget.pause();
          }}
          onError={(event) => reportMediaError(event.currentTarget)}
        />
        {coloured && (
          <canvas
            ref={colourCanvas}
            aria-hidden
            data-testid="colour-preview"
            className="pointer-events-none absolute top-0 left-0 origin-top-left"
            style={framed ? undefined : pictureBox}
          />
        )}
        {colourError !== null && (
          <p role="alert" className="absolute bottom-2 left-2 text-xs text-danger">
            {t("player.colourError", { detail: colourError })}
          </p>
        )}
        {voiceUrl !== null && (
          <audio
            key={voiceUrl}
            ref={voiceElement}
            src={voiceUrl}
            preload="auto"
            data-testid="voice"
            onError={(event) => reportMediaError(event.currentTarget)}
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
            if (element === null) return;
            if (element.paused) playMedia(element);
            else element.pause();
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
      {onCutRange !== undefined && (marks.in !== null || marks.out !== null) && (
        <div role="status" className="flex shrink-0 items-center gap-3 text-xs">
          <span className="font-mono tabular-nums">
            {t("player.marks.range", {
              in: marks.in === null ? "—" : formatTimecode(marks.in, fps),
              out: marks.out === null ? "—" : formatTimecode(marks.out, fps),
            })}
          </span>
          <span className="text-muted">
            {marks.in !== null && marks.out !== null
              ? t("player.marks.ready")
              : t("player.marks.incomplete")}
          </span>
          <Button size="sm" variant="ghost" onClick={() => setMarks(NO_MARKS)}>
            {t("player.marks.clear")}
          </Button>
        </div>
      )}
    </div>
  );
}
