import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { commands, type SequenceProbeConfig } from "@/bindings";
import { SequencePlayer, type SequencePlayerHandle } from "@/features/player/SequencePlayer";
import { playlist, type PlayClip } from "@/features/player/sequencePlayback";
import { sequenceOf, toSequence } from "@/features/timeline/sequence";
import { contextAt, heardAt } from "@/features/tracks/bufferMusic";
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
function notReady(voices: boolean, captions: boolean): string | null {
  const state = useAppStore.getState();
  if (state.project === undefined || state.project === null) return "no project";
  if (state.assets.length === 0) return "no videos";
  const proxies = state.assets.filter((asset) => asset.proxyUrl === null).length;
  if (proxies > 0) return `${proxies} proxies`;
  if (state.sequence === null || state.sequence.clips.length === 0) return "no sequence";
  const preview = state.sequencePreview;
  if (preview === null) return "no preview";
  if (preview.clips.length !== state.sequence.clips.length) return "preview of another sequence";
  const unvoiced = preview.clips.filter((clip) => clip.voiceUrl === null).length;
  if (voices && unvoiced > 0) return `${unvoiced} clips without their voice`;
  const scenes = preview.clips.filter((clip) => clip.captions.scene === null).length;
  if (captions && scenes > 0) return `${scenes} clips without subtitles`;
  return null;
}

/** Passes of the subtitles probe: the layer following the picture, then still, twice. */
const CAPTION_PASSES = [true, false, true, false];

/** Waits until `ready`, or `ms`; whether it got ready. */
async function waitFor(ready: () => boolean, ms: number): Promise<boolean> {
  const deadline = performance.now() + ms;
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

/** A frame of the subtitles of the stage on screen, captured (S14-A1). */
interface CaptionSampleReport {
  clip: number;
  sourceUs: number;
  error?: string;
  sequenceUs?: number;
  mediaTime?: number | null;
  atUs?: number | null;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  /** RGBA of the crop, base64. */
  pixels?: string;
}

/** A pass of the subtitles probe (S14-A5). */
interface CaptionPass {
  layer: boolean;
  /** (clip, mediaTime) of every frame the stage on screen presented. */
  presented: [number, number][];
  /** (clip, output time) of every frame the workers of both stages drew. */
  drawn: [number, number | null][];
  renderMs: number[];
  rafIntervals: number[];
  focused: boolean;
  visible: boolean;
}

/** One frame of the stage on screen, with its layers and its sounds. */
interface Sample {
  clip: number;
  /** The clip each layer of the stage has: subtitles, colour, voice. */
  layers: [number, number, number, number];
  /** The opacity of each stage (`style.opacity`), and the stage of the sample. */
  opacity: string[];
  element: number;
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
  /** `expectedDisplayTime` and the `now` of the callback of the frame, in ms. */
  displayTime: number;
  callbackTime: number | null;
  /** When the still over the jump of a cut that covered this frame went away, in ms. */
  revealTime?: number;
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
  const read = useAppStore((state) => state.sequencePreview);
  // The control of the layers: one clip whose voice cannot load.
  const preview = useMemo(() => {
    const broken = config.breakVoice;
    if (read === null || broken === null || broken === undefined) return read;
    return {
      ...read,
      clips: read.clips.map((clip, index) =>
        index === broken
          ? { ...clip, voiceUrl: `${clip.voiceUrl ?? "http://stream.localhost/"}-sem-arquivo` }
          : clip,
      ),
    };
  }, [read, config.breakVoice]);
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
  const sequenceRef = useRef(sequence);
  useEffect(() => {
    sequenceRef.current = sequence;
  }, [sequence]);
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
      // The subtitles probe has videos without a voice chain; the project
      // of the colour (S14-A3) has neither voices nor subtitles.
      const dump = config.dump === true;
      const voices = (config.captions === null || config.captions === undefined) && !dump;
      let reason = notReady(voices, !dump);
      while (reason !== null && performance.now() - started < READY_TIMEOUT_MS) {
        await pause(500);
        if (cancelled) return;
        reason = notReady(voices, !dump);
      }
      if (reason !== null) {
        await commands.sequenceProbeReport(
          JSON.stringify({ project: true, ready: false, reason, finished: false }),
        );
        return;
      }
      if (dump) {
        // What the player of the sequence reads, as the app read it: the
        // measurement of S14-A3 gives it to the same player in a page.
        const state = useAppStore.getState();
        await commands.sequenceProbeReport(
          JSON.stringify({
            project: true,
            ready: true,
            dump: true,
            sequence: state.sequence,
            assets: state.assets,
            preview: state.sequencePreview,
          }),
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
    if (!ready || (config.captions !== null && config.captions !== undefined)) return;
    let cancelled = false;
    const silence = (): void => {
      // The probe runs unattended: no sound. The volume, never `muted`:
      // that is what "Antes/Depois" changes and the stages read.
      for (const element of container.current?.querySelectorAll("video, audio") ?? [])
        (element as HTMLMediaElement).volume = 0;
      player.current?.silenceMusic();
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

  // The subtitles of the sequence: captured, then played (S14-A1, S14-A5).
  useEffect(() => {
    const plan = config.captions;
    if (!ready || plan === null || plan === undefined) return;
    let cancelled = false;
    const run = async (): Promise<void> => {
      for (const element of container.current?.querySelectorAll("video, audio") ?? [])
        (element as HTMLMediaElement).volume = 0;
      await pause(3000);
      const handle = player.current;
      const sequenceNow = sequenceRef.current;
      if (cancelled || handle === null || sequenceNow === null) return;
      const video = (element: number): HTMLVideoElement | null =>
        container.current?.querySelector<HTMLVideoElement>(
          `[data-testid="sequence-video-${element}"]`,
        ) ?? null;
      /** The stage on screen holds `clip`, has drawn its subtitles and rests. */
      const settledOn = (clip: number): boolean => {
        const { active, tags } = handle.stages();
        const shown = video(active);
        return (
          tags[active].picture === clip &&
          tags[active].captions === clip &&
          shown !== null &&
          !shown.seeking &&
          shown.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA
        );
      };
      const captured: CaptionSampleReport[] = [];
      for (const sample of plan.samples) {
        const at = toSequence(sequenceNow, sample.clip, sample.sourceUs);
        if (at === null) {
          captured.push({ clip: sample.clip, sourceUs: sample.sourceUs, error: "outside" });
          continue;
        }
        handle.seek(at);
        await pause(100);
        const settled = await waitFor(() => settledOn(sample.clip), 10_000);
        // The frame the seek presented reaches the worker, and is drawn.
        await pause(300);
        if (cancelled) return;
        const { active } = handle.stages();
        const layer = handle.captions()[active];
        if (!settled || layer === null) {
          captured.push({ clip: sample.clip, sourceUs: sample.sourceUs, error: "not settled" });
          continue;
        }
        const capture = await layer.capture();
        captured.push({
          clip: sample.clip,
          sourceUs: sample.sourceUs,
          sequenceUs: at,
          mediaTime: video(active)?.currentTime ?? null,
          atUs: capture.atUs,
          x: capture.x,
          y: capture.y,
          width: capture.width,
          height: capture.height,
          pixels: base64(capture.pixels),
        });
      }

      const passes: CaptionPass[] = [];
      for (const layerOn of CAPTION_PASSES) {
        handle.freezeCaptions(!layerOn);
        handle.seek(plan.playFromUs);
        await pause(1000);
        if (cancelled) return;
        const stats = handle.captionStats();
        for (const counts of stats) {
          counts.drawnAtUs.length = 0;
          counts.drawnTags.length = 0;
          counts.renderMs.length = 0;
        }
        frames.current = [];
        const rafIntervals: number[] = [];
        let lastRaf = 0;
        const raf = { handle: 0 };
        const onRaf = (now: number): void => {
          if (lastRaf !== 0) rafIntervals.push(now - lastRaf);
          lastRaf = now;
          raf.handle = requestAnimationFrame(onRaf);
        };
        raf.handle = requestAnimationFrame(onRaf);
        handle.play();
        await pause(plan.playMs);
        handle.pause();
        cancelAnimationFrame(raf.handle);
        // The last frames asked for reach the worker.
        await pause(200);
        passes.push({
          layer: layerOn,
          presented: frames.current
            .filter((frame) => frame.shown === true)
            .map((frame) => [frame.clip, frame.mediaTime]),
          drawn: ([0, 1] as const).flatMap((element) =>
            stats[element].drawnAtUs.map((atUs, index): [number, number | null] => [
              handle.clipOfScene(element, stats[element].drawnTags[index] ?? -1),
              atUs,
            ]),
          ),
          renderMs: [...stats[0].renderMs, ...stats[1].renderMs],
          rafIntervals,
          focused: document.hasFocus(),
          visible: document.visibilityState === "visible",
        });
      }
      handle.freezeCaptions(false);
      if (cancelled) return;
      await commands.sequenceProbeReport(
        JSON.stringify({
          project: true,
          ready: true,
          captions: true,
          clips: clipsNow.current.map((clip) => ({
            fps: clip.fps,
            firstFrame: clip.firstFrame,
            lastFrame: clip.lastFrame,
            skips: clip.skips,
          })),
          samples: captured,
          passes,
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
    callbackTime?: number,
    presentation?: { time: number; frames: number },
    covered?: boolean,
  ): void => {
    const handle = player.current;
    const active = handle?.stages().active;
    frames.current.push({
      element,
      clip,
      mediaTime,
      displayTime,
      callbackTime: callbackTime ?? null,
      presentationTime: presentation?.time ?? null,
      presentedFrames: presentation?.frames ?? null,
      // A cut frame under the still of a jump is never on screen (ADR 0031,
      // item 19): it is neither a frame shown nor a sample.
      shown: element === active && covered !== true,
      ...(covered === true ? { covered: true } : {}),
    });
    if (handle === null || covered === true) return;
    const { tags } = handle.stages();
    if (element !== active) return;
    const seen = (counted.current[clip] ?? 0) + 1;
    counted.current[clip] = seen;
    const settled = seen > SETTLED_FRAMES;
    const stage = tags[element];
    // What the screen shows: the opacity of each stage, not the element the
    // engine calls active.
    const opacity = ([0, 1] as const).map(
      (index) =>
        container.current?.querySelector<HTMLElement>(`[data-testid="sequence-stage-${index}"]`)
          ?.style.opacity ?? "",
    );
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
    // The time of the context at which this frame is on screen, read by the
    // probe itself from the output of the context (ADR 0027, item 13).
    const out = probe?.out ?? null;
    // The frame of a jump is expected before its own callback: it is on
    // screen from the callback at the earliest (item 13).
    const onScreen = Math.max(displayTime, callbackTime ?? displayTime);
    const heardTime = out === null ? null : contextAt(out, onScreen);
    for (const piece of probe?.scheduled ?? []) {
      if (!musicSeen.current.has(piece.url)) {
        musicSeen.current.add(piece.url);
        note(
          `music scheduled at clip ${clip} ${mediaTime.toFixed(3)}; ` +
            `baseLatency ${out?.baseLatency ?? "?"} s, outputLatency ${out?.outputLatency ?? "?"} s`,
        );
      }
    }
    const music = musicNow.current
      .map((piece) => {
        const position = exportSeconds === null ? null : filePosition(piece, exportSeconds * 1000);
        if (position === null) return undefined;
        if (heardTime === null) return null;
        // The last piece scheduled that is heard by then: one put back plays
        // on until the new one starts.
        const scheduled = (probe?.scheduled ?? [])
          .filter((playing) => playing.id === piece.id && playing.when <= heardTime)
          .at(-1);
        if (scheduled === undefined) return null;
        const heard = heardAt(scheduled, heardTime);
        return heard === null ? null : heard - position;
      })
      .filter((delta): delta is number | null => delta !== undefined);
    samples.current.push({
      settled,
      clip,
      layers: [stage.picture, stage.captions, stage.colour, stage.voice],
      opacity,
      element,
      voice:
        voice === null || voice === undefined || voice.paused
          ? null
          : voice.currentTime - mediaTime,
      music,
      mediaTime,
      voiceRate: voice?.playbackRate ?? null,
      voiceSeeking: voice?.seeking ?? null,
      musicRate: (probe?.scheduled ?? []).map((piece) => piece.rate),
      now: performance.now(),
      musicClock: heardTime,
      // The frame's own times, for the bound of the frame of a jump (item 13).
      displayTime,
      callbackTime: callbackTime ?? null,
    });
  };

  // The frame a still covered can be seen from when the still went away
  // (ADR 0031, item 20): its sample keeps that instant.
  const onRevealed = (element: number, clip: number, mediaTime: number, time: number): void => {
    const sample = samples.current.findLast(
      (found) =>
        found.element === element &&
        found.clip === clip &&
        Math.abs(found.mediaTime - mediaTime) < 1e-4,
    );
    if (sample !== undefined) sample.revealTime = time;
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
          onRevealed={onRevealed}
          onPlayingChange={(playing) => {
            note(`playing ${playing}`);
            if (!playing) ended.current?.();
          }}
        />
      )}
    </div>
  );
}
