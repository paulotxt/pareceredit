import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { commands, type PreviewProbeConfig, type ProbeJump, type ProbeSegment } from "@/bindings";
import { Player } from "@/features/player/Player";

import { cutsBetween, measureJumps, type Piece, type ShownFrame } from "./jumps";

/** Longest a cut list may take to play before the probe gives up on it. */
const PLAYBACK_TIMEOUT_MS = 120_000;

const toPieces = (segments: ProbeSegment[]): Piece[] =>
  segments.map(({ startUs, endUs }) => ({ start: startUs / 1_000_000, end: endUs / 1_000_000 }));

const pause = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

/** Waits for `ready` to hold, looking every 50 ms. False when time ran out. */
async function until(timeoutMs: number, ready: () => boolean): Promise<boolean> {
  const deadline = performance.now() + timeoutMs;
  while (!ready()) {
    if (performance.now() > deadline) return false;
    await pause(50);
  }
  return true;
}

/**
 * Plays `pieces` from the first to the last on the element the player
 * controls, and measures every jump from the frames it presented.
 */
async function playAndMeasure(
  video: HTMLVideoElement,
  pieces: Piece[],
  frameRate: number,
): Promise<ProbeJump[]> {
  const first = pieces[0];
  const last = pieces[pieces.length - 1];
  if (first === undefined || last === undefined) return [];

  video.pause();
  const seeked = new Promise((resolve) =>
    video.addEventListener("seeked", resolve, { once: true }),
  );
  // The middle of the frame, so rounding cannot land on the one before.
  video.currentTime = first.start + 0.5 / frameRate;
  await seeked;

  const shown: ShownFrame[] = [];
  let handle: number;
  const onFrame = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
    shown.push({ mediaTime: metadata.mediaTime, displayTime: metadata.expectedDisplayTime });
    handle = video.requestVideoFrameCallback(onFrame);
  };
  handle = video.requestVideoFrameCallback(onFrame);
  await video.play();
  // A few frames into the last piece every jump is behind.
  await until(
    PLAYBACK_TIMEOUT_MS,
    () => video.ended || video.currentTime >= last.start + 4 / frameRate,
  );
  video.pause();
  video.cancelVideoFrameCallback(handle);

  return measureJumps(pieces, shown, frameRate).map(({ delayFrames, resumedTime }) => ({
    delayFrames,
    resumedUs: Math.round(resumedTime * 1_000_000),
  }));
}

/**
 * Plays the probe cut lists with the player of the app and reports every
 * jump to the Rust side, which stores the measurements and closes the app.
 */
export function PreviewProbe({ config }: { config: PreviewProbeConfig }) {
  const { t } = useTranslation();
  const container = useRef<HTMLDivElement>(null);
  const lists = useMemo(
    () => [
      toPieces(config.segments),
      toPieces(config.shortSegments),
      toPieces(config.longSegments),
    ],
    [config],
  );
  // The list being played: the player jumps over what lies between its pieces.
  const [playing, setPlaying] = useState(0);
  const skips = useMemo(() => cutsBetween(lists[playing] ?? []), [lists, playing]);
  const media = useMemo(() => {
    // As long as the longest list: only the position bar of the player uses it.
    const ends = lists.flat().map((piece) => piece.end);
    return {
      proxyUrl: config.mediaUrl,
      proxyFrameRate: [config.frameRate, 1] as [number, number],
      durationMs: Math.ceil(Math.max(0, ...ends) * 1000),
    };
  }, [config, lists]);

  useEffect(() => {
    let cancelled = false;
    const run = async (): Promise<void> => {
      const find = (): HTMLVideoElement | null => container.current?.querySelector("video") ?? null;
      await until(PLAYBACK_TIMEOUT_MS, () => {
        const video = find();
        return video !== null && video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA;
      });
      const video = find();
      if (cancelled) return;
      if (video === null) {
        // Nothing to play: an empty report fails the measurement at once.
        await commands.previewProbeReport([], [], []);
        return;
      }
      // The probe runs unattended: it must not make sound. The volume, not
      // `muted`, so the element keeps its audio running as it does in use.
      video.volume = 0;

      const jumps: ProbeJump[][] = [];
      for (const [index, pieces] of lists.entries()) {
        // A list that does not fit in the media is left unplayed.
        if ((pieces[pieces.length - 1]?.end ?? 0) > video.duration) {
          jumps.push([]);
          continue;
        }
        setPlaying(index);
        // Time for the player to receive the list.
        await pause(200);
        if (cancelled) return;
        jumps.push(await playAndMeasure(video, pieces, config.frameRate));
      }
      if (!cancelled) {
        await commands.previewProbeReport(jumps[0] ?? [], jumps[1] ?? [], jumps[2] ?? []);
      }
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [config, lists]);

  return (
    <div ref={container} className="flex h-full flex-col gap-4 p-8">
      <p className="text-sm text-muted">{t("probe.running")}</p>
      <Player asset={media} skips={skips} />
    </div>
  );
}
