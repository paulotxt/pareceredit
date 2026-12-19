import { useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import { commands, type SequenceProbeConfig } from "@/bindings";
import { SequencePlayer, type SequencePlayerHandle } from "@/features/player/SequencePlayer";
import { playlist } from "@/features/player/sequencePlayback";
import { videoCuts, type Sequence } from "@/features/timeline/sequence";

import { measureSeams, type PresentedFrame } from "./seams";
import { SequenceProjectProbe } from "./SequenceProjectProbe";

/** The rate of the sequence the delays are counted in (ADR 0025, item 19). */
const SEQUENCE_FPS = 30;
/** Longest the clips may take to play before the probe gives up. */
const PLAYBACK_TIMEOUT_MS = 180_000;

const pause = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

/** The clips of the probe as a sequence with no cut: each lasts its own length. */
function sequenceOf(config: SequenceProbeConfig): Sequence {
  let at = 0;
  const clips = config.clips.map((clip, index) => {
    const startUs = clip.startUs;
    const endUs = clip.endUs;
    const placed = {
      id: index + 1,
      assetId: clip.video + 1,
      startUs,
      endUs,
      atUs: at,
      durationUs: endUs - startUs,
      outputStartUs: startUs,
      entry: null,
      window: null,
    };
    at += endUs - startUs;
    return placed;
  });
  const videos = new Map(
    config.videos.map((video, index) => [
      index + 1,
      videoCuts(index + 1, video.durationMs * 1000, []),
    ]),
  );
  return { clips, durationUs: at, videos };
}

/**
 * Plays the clips of the probe with the player of the sequence, from the
 * first to the last, and reports every passage from one video to the other
 * (S13-A1) to the Rust side, which stores it and closes the app.
 */
export function SequenceProbe({ config }: { config: SequenceProbeConfig }) {
  // A real project instead of clips of proxies (ADR 0027, item 11).
  if (config.projectPath !== null && config.projectPath !== undefined)
    return <SequenceProjectProbe config={config} />;
  return <ClipsProbe config={config} />;
}

function ClipsProbe({ config }: { config: SequenceProbeConfig }) {
  const { t } = useTranslation();
  const container = useRef<HTMLDivElement>(null);
  const player = useRef<SequencePlayerHandle>(null);
  const frames = useRef<PresentedFrame[]>([]);
  const ended = useRef<(() => void) | null>(null);
  const sequence = useMemo(() => sequenceOf(config), [config]);
  const assets = useMemo(
    () =>
      config.videos.map((video, index) => ({
        id: index + 1,
        proxyUrl: video.url ?? null,
        proxyFrameRate: video.frameRate,
        frameRate: video.frameRate,
      })),
    [config],
  );

  useEffect(() => {
    let cancelled = false;
    const run = async (): Promise<void> => {
      // The probe runs unattended: no sound. The volume, not `muted`, so the
      // elements keep their audio running as they do in use.
      for (const video of container.current?.querySelectorAll("video") ?? []) video.volume = 0;
      // Time for the first clip to load and the second to wait on its entry.
      await pause(3000);
      if (cancelled) return;
      frames.current = [];
      const done = new Promise<void>((resolve) => {
        ended.current = resolve;
      });
      player.current?.play();
      const finished = await Promise.race([
        done.then(() => true),
        pause(PLAYBACK_TIMEOUT_MS).then(() => false),
      ]);
      if (cancelled) return;
      const clips = playlist(sequence, (assetId) => ({
        url: null,
        fps: framesPerSecondOf(config, assetId - 1),
      }));
      const seams = measureSeams(clips, frames.current, SEQUENCE_FPS);
      await commands.sequenceProbeReport(
        JSON.stringify({
          standby: config.standby,
          finished,
          frames: frames.current.length,
          clips: clips.map(({ fps, firstFrame, lastFrame }) => ({ fps, firstFrame, lastFrame })),
          seams,
        }),
      );
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [config, sequence]);

  return (
    <div ref={container} className="flex h-full flex-col gap-4 p-8">
      <p className="text-sm text-muted">{t("probe.running")}</p>
      <SequencePlayer
        ref={player}
        sequence={sequence}
        assets={assets}
        standby={config.standby}
        onPresented={(element, clip, mediaTime, displayTime) =>
          frames.current.push({ element, clip, mediaTime, displayTime })
        }
        onPlayingChange={(playing) => {
          if (!playing) ended.current?.();
        }}
      />
    </div>
  );
}

function framesPerSecondOf(config: SequenceProbeConfig, video: number): number {
  const rate = config.videos[video]?.frameRate;
  return rate === undefined || rate[1] === 0 ? 30 : rate[0] / rate[1];
}
