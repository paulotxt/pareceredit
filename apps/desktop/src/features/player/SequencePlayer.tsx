import { Pause, Play } from "lucide-react";
import { useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import type { Sequence } from "@/features/timeline/sequence";
import { formatTimecode, framesPerSecond } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type { AssetView } from "@/lib/types";
import { sequencePlayhead } from "@/store/playhead";

import { SequenceEngine } from "./sequenceEngine";
import { playlist, type PlayClip } from "./sequencePlayback";

export interface SequencePlayerHandle {
  /** Moves the playhead to a sequence instant, in microseconds. */
  seek: (us: number) => void;
  play: () => void;
}

/** The rate of the timecode until the sequence has a format of its own. */
const TIMECODE_FPS = 30;

/**
 * The player of the sequence of several videos: the clips one after the
 * other, without a pause at the seams (ADR 0025, item 12). The picture and
 * the sound are the proxies'.
 */
export function SequencePlayer({
  sequence,
  assets,
  onFrame,
  onPlayingChange,
  onPresented,
  standby = true,
  ref,
}: {
  sequence: Sequence;
  assets: readonly Pick<AssetView, "id" | "proxyUrl" | "proxyFrameRate" | "frameRate">[];
  /** Told the video and the instant of every frame shown, playing or seeking. */
  onFrame?: (assetId: number, mediaTime: number) => void;
  /** Told when playback starts and stops. */
  onPlayingChange?: (playing: boolean) => void;
  /** Every frame each element presents (the probe of S13-A1). */
  onPresented?: (element: number, clip: number, mediaTime: number, displayTime: number) => void;
  /** Off only for the control of the probe: nothing waits on the next clip. */
  standby?: boolean;
  ref?: Ref<SequencePlayerHandle>;
}) {
  const { t } = useTranslation();
  const first = useRef<HTMLVideoElement>(null);
  const second = useRef<HTMLVideoElement>(null);
  const engine = useRef<SequenceEngine | null>(null);
  const timecode = useRef<HTMLSpanElement>(null);
  const position = useRef<HTMLInputElement>(null);
  const [playing, setPlaying] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const listeners = useRef({ onFrame, onPresented, onPlayingChange });
  useEffect(() => {
    listeners.current = { onFrame, onPresented, onPlayingChange };
  }, [onFrame, onPresented, onPlayingChange]);

  const list = useMemo(() => {
    const byId = new Map(assets.map((asset) => [asset.id, asset]));
    return playlist(sequence, (assetId) => {
      const asset = byId.get(assetId);
      return {
        url: asset?.proxyUrl ?? null,
        fps:
          framesPerSecond(asset?.proxyFrameRate ?? null) ??
          framesPerSecond(asset?.frameRate ?? null) ??
          30,
      };
    });
  }, [sequence, assets]);

  useEffect(() => {
    const a = first.current;
    const b = second.current;
    if (a === null || b === null) return;
    const probing = listeners.current.onPresented !== undefined;
    const created = new SequenceEngine(
      [a, b],
      {
        time: (us: number, clip: PlayClip | null, mediaTime: number) => {
          sequencePlayhead.us = us;
          setWaiting(clip !== null && clip.url === null);
          if (timecode.current !== null) {
            timecode.current.textContent = formatTimecode(us / 1_000_000, TIMECODE_FPS);
          }
          if (position.current !== null && document.activeElement !== position.current) {
            position.current.value = String(us / 1_000_000);
          }
          if (clip !== null) listeners.current.onFrame?.(clip.assetId, mediaTime);
        },
        playing: (now: boolean) => {
          setPlaying(now);
          listeners.current.onPlayingChange?.(now);
        },
        ...(probing
          ? {
              presented: (element: number, clip: number, mediaTime: number, displayTime: number) =>
                listeners.current.onPresented?.(element, clip, mediaTime, displayTime),
            }
          : {}),
      },
      standby,
      sequencePlayhead.us,
    );
    engine.current = created;
    return () => {
      created.destroy();
      engine.current = null;
    };
  }, [standby]);

  // A new list (an edit, a proxy that got ready) keeps the playhead where it is.
  useEffect(() => {
    engine.current?.setSequence(sequence, list);
  }, [sequence, list]);

  useImperativeHandle(ref, () => ({
    seek: (us) => void engine.current?.seek(us),
    play: () => engine.current?.play(),
  }));

  // Space and K play and pause, from anywhere but a text field.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.ctrlKey || event.altKey || event.metaKey || isTyping(event.target)) return;
      if (event.key !== " " && event.key.toLowerCase() !== "k") return;
      // A focused button would also take the space as a click.
      if (event.target instanceof HTMLButtonElement) return;
      engine.current?.toggle();
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const durationSeconds = sequence.durationUs / 1_000_000;
  return (
    <div
      aria-label={t("player.sequence.label")}
      role="group"
      className="flex min-h-0 w-full flex-1 flex-col gap-2"
    >
      <div
        className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden rounded-lg bg-black"
        onClick={() => engine.current?.toggle()}
      >
        <video
          ref={first}
          preload="auto"
          playsInline
          data-testid="sequence-video-0"
          className="absolute inset-0 size-full object-contain"
        />
        <video
          ref={second}
          preload="auto"
          playsInline
          data-testid="sequence-video-1"
          className="absolute inset-0 size-full object-contain"
        />
        {waiting && (
          <p className="absolute inset-x-0 text-center text-sm text-muted">
            {t("player.waitingProxy")}
          </p>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-3">
        <Button
          size="icon"
          aria-label={playing ? t("player.pause") : t("player.play")}
          onClick={() => engine.current?.toggle()}
        >
          {playing ? <Pause aria-hidden /> : <Play aria-hidden />}
        </Button>
        <input
          ref={position}
          type="range"
          aria-label={t("player.position")}
          min={0}
          max={durationSeconds}
          step={1 / TIMECODE_FPS}
          defaultValue={0}
          className="min-w-0 flex-1 accent-accent"
          onInput={(event) =>
            void engine.current?.seek(Number(event.currentTarget.value) * 1_000_000)
          }
          onPointerUp={(event) => event.currentTarget.blur()}
        />
        <span ref={timecode} className="font-mono text-sm tabular-nums">
          {formatTimecode(0, TIMECODE_FPS)}
        </span>
      </div>
    </div>
  );
}
