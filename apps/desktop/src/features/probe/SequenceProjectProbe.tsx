import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { commands, type SequenceProbeConfig } from "@/bindings";
import { SequencePlayer, type SequencePlayerHandle } from "@/features/player/SequencePlayer";
import { playlist, type PlayClip } from "@/features/player/sequencePlayback";
import { sequenceOf } from "@/features/timeline/sequence";
import { filePosition } from "@/features/tracks/musicPreview";
import { musicFrom } from "@/features/tracks/types";
import { connect, loadFonts, loadSequence, openProject } from "@/lib/backend";
import { framesPerSecond } from "@/lib/format";
import { useAppStore } from "@/store/app";

import type { ShownFrame } from "./jumps";
import { clipJumps, outputSeconds } from "./projectProbe";
import { measureSeams, type PresentedFrame } from "./seams";

/** The rate of the sequence the delays are counted in (ADR 0025, item 19). */
const SEQUENCE_FPS = 30;
/** Longest the app may take to make the proxies, the voices and the preview. */
const READY_TIMEOUT_MS = 600_000;
/** Longest the clips may take to play before the probe gives up. */
const PLAYBACK_TIMEOUT_MS = 60_000;
/** The samples of each clip counted from its 3rd frame on (ADR 0027, item 13). */
const SETTLED_FRAMES = 2;

const pause = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

/** What is not ready yet in the store, or `null` when everything is. */
function notReady(): string | null {
  const state = useAppStore.getState();
  if (state.project === undefined || state.project === null) return "no project";
  if (state.assets.length === 0) return "no videos";
  const proxies = state.assets.filter((asset) => asset.proxyUrl === null).length;
  if (proxies > 0) return `${proxies} proxies`;
  if (state.sequence === null || state.sequence.clips.length === 0) return "no sequence";
  const preview = state.sequencePreview;
  if (preview === null) return "no preview";
  if (preview.clips.length !== state.sequence.clips.length) return "preview of another sequence";
  const voices = preview.clips.filter((clip) => clip.voiceUrl === null).length;
  if (voices > 0) return `${voices} clips without their voice`;
  const scenes = preview.clips.filter((clip) => clip.captions.scene === null).length;
  if (scenes > 0) return `${scenes} clips without subtitles`;
  return null;
}

/** One frame of the stage on screen, with its layers and its sounds. */
interface Sample {
  clip: number;
  /** The clip each layer of the stage has: subtitles, colour, voice. */
  layers: [number, number, number, number];
  /** Voice minus the frame on screen, in seconds; `null` when the voice is paused. */
  voice: number | null;
  /** Music minus where the export has it at the frame, in seconds, per piece playing. */
  music: (number | null)[];
  /** From the 3rd frame of the clip on: the voice and the music count. */
  settled: boolean;
  /** To tell where in the clip the voice and the music drift (diagnosis). */
  mediaTime: number;
  voiceRate: number | null;
  voiceSeeking: boolean | null;
  musicRate: number[];
  /** When the sample was taken, and the clock of the audio output of the music. */
  now: number;
  musicClock: number | null;
}

/**
 * The probe of S14-A2 and S14-A4 (ADR 0027, items 11 and 13) on a real
 * project: the app opens it as it opens any, makes the proxies and the
 * treated voices, reads the preview of the sequence with the function of
 * the export, then plays the sequence from the first clip to the last and
 * reports, for every frame either element presented, what the layers and
 * the sounds of the stage on screen were.
 */
export function SequenceProjectProbe({ config }: { config: SequenceProbeConfig }) {
  const { t } = useTranslation();
  const container = useRef<HTMLDivElement>(null);
  const player = useRef<SequencePlayerHandle>(null);
  const frames = useRef<PresentedFrame[]>([]);
  const samples = useRef<Sample[]>([]);
  const counted = useRef<number[]>([]);
  /** The music elements already seen, to note when each appears. */
  const musicSeen = useRef(new Set<string>());
  const ended = useRef<(() => void) | null>(null);
  const [ready, setReady] = useState(false);
  /** What changed while the probe ran, with when: to tell why playback stopped. */
  const events = useRef<[number, string][]>([]);
  const note = (what: string): void => {
    events.current.push([Math.round(performance.now()), what]);
  };
  const view = useAppStore((state) => state.sequence);
  const assets = useAppStore((state) => state.assets);
  const preview = useAppStore((state) => state.sequencePreview);
  const fonts = useAppStore((state) => state.fonts);
  const fontUrls = useMemo(() => fonts.map((font) => font.url), [fonts]);
  const sequence = useMemo(() => (view === null ? null : sequenceOf(view)), [view]);
  const clips = useMemo<PlayClip[]>(() => {
    if (sequence === null) return [];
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
  const music = useMemo(() => (preview?.music ?? []).map(musicFrom), [preview]);
  const holdPlayer = useCallback((handle: SequencePlayerHandle | null) => {
    player.current = handle;
    events.current.push([
      Math.round(performance.now()),
      handle === null ? "player gone" : "player",
    ]);
  }, []);
  useEffect(() => note(`sequence ${view === null ? "null" : view.revision}`), [view]);
  useEffect(() => note(`assets ${assets.length}`), [assets]);
  useEffect(() => note(`preview ${preview === null ? "null" : preview.revision}`), [preview]);
  const clipsNow = useRef(clips);
  const previewNow = useRef(preview);
  const musicNow = useRef(music);
  useEffect(() => {
    clipsNow.current = clips;
    previewNow.current = preview;
    musicNow.current = music;
  }, [clips, preview, music]);

  // Open the project as the app does, then wait for what the player needs.
  useEffect(() => {
    let cancelled = false;
    const run = async (): Promise<void> => {
      const started = performance.now();
      await connect();
      await openProject(config.projectPath ?? "");
      // What the shell of the app reads when a project opens: the sequence,
      // whose arrival reads its preview and asks for the missing voices.
      await loadSequence();
      await loadFonts();
      let reason = notReady();
      while (reason !== null && performance.now() - started < READY_TIMEOUT_MS) {
        await pause(500);
        if (cancelled) return;
        reason = notReady();
      }
      if (reason !== null) {
        await commands.sequenceProbeReport(
          JSON.stringify({ project: true, ready: false, reason, finished: false }),
        );
        return;
      }
      setReady(true);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [config]);

  // Play the sequence once and report.
  useEffect(() => {
    if (!ready) return;
    let cancelled = false;
    const silence = (): void => {
      // The probe runs unattended: no sound. The volume, never `muted`:
      // that is what "Antes/Depois" changes and the stages read.
      for (const element of container.current?.querySelectorAll("video, audio") ?? [])
        (element as HTMLMediaElement).volume = 0;
      for (const element of player.current?.music()?.elements.values() ?? []) element.volume = 0;
    };
    const run = async (): Promise<void> => {
      silence();
      // Time for the first clip to load and the second to wait on its entry.
      await pause(3000);
      if (cancelled) return;
      frames.current = [];
      samples.current = [];
      counted.current = [];
      const done = new Promise<void>((resolve) => {
        ended.current = resolve;
      });
      // Whether the page keeps being drawn while it plays.
      let ticks = 0;
      let lastTick = 0;
      const raf = { handle: 0 };
      const tick = (now: number): void => {
        ticks += 1;
        lastTick = Math.round(now);
        raf.handle = requestAnimationFrame(tick);
      };
      raf.handle = requestAnimationFrame(tick);
      note("play");
      player.current?.play();
      const finished = await Promise.race([
        done.then(() => true),
        pause(PLAYBACK_TIMEOUT_MS).then(() => false),
      ]);
      cancelAnimationFrame(raf.handle);
      note(`raf ${ticks} ticks, last at ${lastTick}`);
      if (cancelled) return;
      const list = clipsNow.current;
      const shown: ShownFrame[][] = list.map(() => []);
      for (const frame of frames.current) if (frame.shown) shown[frame.clip]?.push(frame);
      const voices = [...(container.current?.querySelectorAll("audio") ?? [])];
      await commands.sequenceProbeReport(
        JSON.stringify({
          project: true,
          ready: true,
          standby: config.standby,
          finished,
          frames: frames.current.length,
          clips: list.map((clip) => ({
            fps: clip.fps,
            firstFrame: clip.firstFrame,
            lastFrame: clip.lastFrame,
            assetId: clip.assetId,
          })),
          seams: measureSeams(list, frames.current, SEQUENCE_FPS),
          jumps: clipJumps(list, shown),
          samples: samples.current,
          voiceElements: voices.map((voice) => ({
            src: voice.getAttribute("src") !== null,
            paused: voice.paused,
            error: voice.error?.code ?? null,
            readyState: voice.readyState,
            networkState: voice.networkState,
            currentTime: voice.currentTime,
            seeking: voice.seeking,
          })),
          // Where each stage was when playback stopped: what it waited on.
          stages: player.current?.stages() ?? null,
          events: events.current,
          presented: frames.current,
          visibility: document.visibilityState,
          focused: document.hasFocus(),
          videoElements: [...(container.current?.querySelectorAll("video") ?? [])].map((video) => ({
            readyState: video.readyState,
            paused: video.paused,
            currentTime: video.currentTime,
            seeking: video.seeking,
          })),
        }),
      );
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [ready, config]);

  const onPresented = (
    element: number,
    clip: number,
    mediaTime: number,
    displayTime: number,
  ): void => {
    const handle = player.current;
    const active = handle?.stages().active;
    frames.current.push({ element, clip, mediaTime, displayTime, shown: element === active });
    if (handle === null) return;
    const { tags } = handle.stages();
    if (element !== active) return;
    const seen = (counted.current[clip] ?? 0) + 1;
    counted.current[clip] = seen;
    const settled = seen > SETTLED_FRAMES;
    const stage = tags[element];
    const voice = container.current?.querySelector<HTMLAudioElement>(
      `[data-testid="sequence-voice-${element}"]`,
    );
    const playClip = clipsNow.current[clip];
    const view = previewNow.current?.clips[clip];
    const exportSeconds =
      playClip === undefined || view === undefined
        ? null
        : (view.exportAtUs ?? 0) / 1_000_000 + outputSeconds(playClip, mediaTime);
    const probe = handle.music();
    // Made as they start: silenced on the frame they appear.
    for (const [url, out] of probe?.elements ?? []) {
      out.volume = 0;
      if (!musicSeen.current.has(url)) {
        musicSeen.current.add(url);
        note(`music element ${out.readyState} at clip ${clip} ${mediaTime.toFixed(3)}`);
      }
    }
    const music = musicNow.current
      .map((piece) => {
        const position = exportSeconds === null ? null : filePosition(piece, exportSeconds * 1000);
        if (position === null) return undefined;
        const playing = probe?.elements.get(piece.url);
        return playing === undefined || playing.paused ? null : playing.currentTime - position;
      })
      .filter((delta): delta is number | null => delta !== undefined);
    samples.current.push({
      settled,
      clip,
      layers: [stage.picture, stage.captions, stage.colour, stage.voice],
      voice:
        voice === null || voice === undefined || voice.paused
          ? null
          : voice.currentTime - mediaTime,
      music,
      mediaTime,
      voiceRate: voice?.playbackRate ?? null,
      voiceSeeking: voice?.seeking ?? null,
      musicRate: [...(probe?.elements.values() ?? [])].map((out) => out.playbackRate),
      now: performance.now(),
      musicClock: probe?.clock ?? null,
    });
  };

  return (
    <div ref={container} className="flex h-full flex-col gap-4 p-8">
      <p className="text-sm text-muted">{t("probe.running")}</p>
      {ready && sequence !== null && (
        <SequencePlayer
          ref={holdPlayer}
          sequence={sequence}
          assets={assets}
          preview={preview}
          fontUrls={fontUrls}
          standby={config.standby}
          onPresented={onPresented}
          onPlayingChange={(playing) => {
            note(`playing ${playing}`);
            if (!playing) ended.current?.();
          }}
        />
      )}
    </div>
  );
}
