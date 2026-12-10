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
  /** Whether the layer followed the video in this pass (else it stood still). */
  layer: boolean;
  /** Long tasks of the main thread during the pass: start (ms from its start) and length. */
  longTasks: [number, number][];
  /** Time between animation frames of the page, in ms. */
  rafIntervals: number[];
  /** Whether the window had the focus and was visible, at the start and at the end. */
  focused: [boolean, boolean];
  visible: [boolean, boolean];
}

/** Passes played: the layer following the video, then still, twice. */
const PASSES = [true, false, true, false];

/**
 * The subtitle layer of the app over its player, measured: the pixels it
 * shows at chosen frames (S4-A1) and the frames presented while it animates
 * (S4-A4). The Rust side writes the report and closes the app.
 */
export function CaptionsProbe({ config }: { config: CaptionsProbeConfig }) {
  const { t } = useTranslation();
  const container = useRef<HTMLDivElement>(null);
  const layer = useRef<CaptionLayerHandle>(null);
  const forward = useRef(true);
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

      const play = async (layerOn: boolean): Promise<Playback> => {
        forward.current = layerOn;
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
          layer: layerOn,
          longTasks: [],
          rafIntervals: [],
          focused: [document.hasFocus(), false],
          visible: [document.visibilityState === "visible", false],
        };
        const started = performance.now();
        const observer = new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) {
            playback.longTasks.push([entry.startTime - started, entry.duration]);
          }
        });
        try {
          observer.observe({ type: "longtask", buffered: false });
        } catch {
          // Not every engine reports long tasks; the pass goes on without them.
        }
        let lastRaf = 0;
        let raf: number;
        const onRaf = (now: number): void => {
          if (lastRaf !== 0) playback.rafIntervals.push(now - lastRaf);
          lastRaf = now;
          raf = requestAnimationFrame(onRaf);
        };
        raf = requestAnimationFrame(onRaf);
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
        cancelAnimationFrame(raf);
        observer.disconnect();
        // The last frames asked for reach the worker.
        await pause(200);
        const after = video.getVideoPlaybackQuality();
        playback.totalVideoFrames = after.totalVideoFrames - before.totalVideoFrames;
        playback.droppedVideoFrames = after.droppedVideoFrames - before.droppedVideoFrames;
        playback.drawnAtUs = [...captionLayerStats.drawnAtUs];
        playback.renderMs = [...captionLayerStats.renderMs];
        playback.focused[1] = document.hasFocus();
        playback.visible[1] = document.visibilityState === "visible";
        return playback;
      };
      // The layer passes and the still passes take turns, so a hiccup of
      // the machine falls on both kinds and one of the layer shows alone.
      const passes: Playback[] = [];
      for (const layerOn of PASSES) {
        passes.push(await play(layerOn));
        if (cancelled) return;
      }
      forward.current = true;
      await commands.captionsProbeReport(JSON.stringify({ samples, passes }));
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
        onFrame={(mediaTime) => {
          if (forward.current) layer.current?.show(mediaTime);
        }}
        overlay={<CaptionLayer ref={layer} captions={captions} fontUrls={[]} />}
      />
    </div>
  );
}
