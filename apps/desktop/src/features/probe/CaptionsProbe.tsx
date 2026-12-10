import { useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import { commands, type CaptionsProbeConfig } from "@/bindings";
import {
  CaptionLayer,
  captionLayerStats,
  type CaptionLayerHandle,
} from "@/features/captions/CaptionLayer";
import { Player } from "@/features/player/Player";
import type { CaptionsView } from "@/lib/types";

/** Longest any wait of the probe may take before it gives up. */
const TIMEOUT_MS = 60_000;

const pause = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

async function until(ready: () => boolean): Promise<boolean> {
  const deadline = performance.now() + TIMEOUT_MS;
  while (!ready()) {
    if (performance.now() > deadline) return false;
    await pause(20);
  }
  return true;
}

function base64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  let text = "";
  for (let at = 0; at < bytes.length; at += 0x8000) {
    text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  }
  return btoa(text);
}

interface Sample {
  sourceFrame: number;
  mediaTime: number;
  atUs: number | null;
  x: number;
  y: number;
  width: number;
  height: number;
  /** RGBA of the crop, base64. */
  pixels: string;
}

interface Playback {
  /** `mediaTime` and `presentedFrames` of every frame the video presented. */
  mediaTimes: number[];
  presentedFrames: number[];
  /** Output time of every frame the subtitle worker drew, in order. */
  drawnAtUs: (number | null)[];
  renderMs: number[];
  totalVideoFrames: number;
  droppedVideoFrames: number;
}

/**
 * The subtitle layer of the app over its player, measured: the pixels it
 * shows at chosen frames (S4-A1) and the frames presented while it animates
 * (S4-A4). The Rust side writes the report and closes the app.
 */
export function CaptionsProbe({ config }: { config: CaptionsProbeConfig }) {
  const { t } = useTranslation();
  const container = useRef<HTMLDivElement>(null);
  const layer = useRef<CaptionLayerHandle>(null);
  const media = useMemo(
    () => ({
      proxyUrl: config.mediaUrl ?? null,
      proxyFrameRate: config.frameRate,
      durationMs: config.durationMs,
    }),
    [config],
  );
  const skips = useMemo(
    () => config.skips.map(({ startUs, endUs }) => ({ start: startUs / 1e6, end: endUs / 1e6 })),
    [config],
  );
  const captions = useMemo<CaptionsView>(
    () => ({
      assetId: 0,
      revision: 0,
      template: null,
      blocks: [],
      scene: config.scene,
      width: config.width,
      height: config.height,
      frameRate: config.frameRate,
      keptFrames: config.keptFrames,
    }),
    [config],
  );

  useEffect(() => {
    let cancelled = false;
    const fps = config.frameRate[0] / config.frameRate[1];
    const run = async (): Promise<void> => {
      const find = (): HTMLVideoElement | null => container.current?.querySelector("video") ?? null;
      const ready = await until(() => {
        const video = find();
        return (
          video !== null &&
          video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA &&
          captionLayerStats.ready
        );
      });
      const video = find();
      if (cancelled) return;
      if (!ready || video === null || layer.current === null) {
        await commands.captionsProbeReport(
          JSON.stringify({ error: "the player or the subtitle engine did not start" }),
        );
        return;
      }
      video.volume = 0;

      const samples: Sample[] = [];
      for (const sourceFrame of config.samples) {
        video.pause();
        const before = captionLayerStats.frames;
        const seeked = new Promise((resolve) =>
          video.addEventListener("seeked", resolve, { once: true }),
        );
        // The middle of the frame, so rounding cannot land on the one before.
        video.currentTime = (sourceFrame + 0.5) / fps;
        await seeked;
        await until(() => captionLayerStats.frames > before);
        await pause(50);
        const captured = await layer.current.capture();
        samples.push({
          sourceFrame,
          mediaTime: video.currentTime,
          atUs: captured.atUs,
          x: captured.x,
          y: captured.y,
          width: captured.width,
          height: captured.height,
          pixels: base64(captured.pixels),
        });
        if (cancelled) return;
      }

      const seeked = new Promise((resolve) =>
        video.addEventListener("seeked", resolve, { once: true }),
      );
      video.currentTime = config.playFromUs / 1e6;
      await seeked;
      await pause(300);
      captionLayerStats.drawnAtUs.length = 0;
      captionLayerStats.renderMs.length = 0;
      const before = video.getVideoPlaybackQuality();
      const playback: Playback = {
        mediaTimes: [],
        presentedFrames: [],
        drawnAtUs: [],
        renderMs: [],
        totalVideoFrames: 0,
        droppedVideoFrames: 0,
      };
      let handle: number;
      const onFrame = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
        playback.mediaTimes.push(metadata.mediaTime);
        playback.presentedFrames.push(metadata.presentedFrames);
        handle = video.requestVideoFrameCallback(onFrame);
      };
      handle = video.requestVideoFrameCallback(onFrame);
      await video.play();
      await pause(config.playMs);
      video.pause();
      video.cancelVideoFrameCallback(handle);
      // The last frames asked for reach the worker.
      await pause(200);
      const after = video.getVideoPlaybackQuality();
      playback.totalVideoFrames = after.totalVideoFrames - before.totalVideoFrames;
      playback.droppedVideoFrames = after.droppedVideoFrames - before.droppedVideoFrames;
      playback.drawnAtUs = [...captionLayerStats.drawnAtUs];
      playback.renderMs = [...captionLayerStats.renderMs];
      if (!cancelled) await commands.captionsProbeReport(JSON.stringify({ samples, playback }));
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [config]);

  return (
    <div ref={container} className="flex h-full flex-col gap-4 p-8">
      <p className="text-sm text-muted">{t("probe.running")}</p>
      <Player
        asset={media}
        skips={skips}
        onFrame={(mediaTime) => layer.current?.show(mediaTime)}
        overlay={<CaptionLayer ref={layer} captions={captions} fontUrls={[]} />}
      />
    </div>
  );
}
