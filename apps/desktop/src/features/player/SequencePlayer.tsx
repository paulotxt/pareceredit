import { Pause, Play } from "lucide-react";
import {
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { useTranslation } from "react-i18next";

import type { SequencePreviewView_Serialize } from "@/bindings";
import { Button } from "@/components/ui/button";
import {
  CaptionLayer,
  newCaptionLayerStats,
  type CaptionLayerHandle,
  type CaptionLayerStats,
} from "@/features/captions/CaptionLayer";
import { EffectsPreview } from "@/features/effects/preview";
import { fitBox, playerFrameOf } from "@/features/frame/stage";
import { frameFrom } from "@/features/frame/types";
import { BufferMusic, sharedOutput } from "@/features/tracks/bufferMusic";
import { musicFrom, overlayFrom, regionFrom } from "@/features/tracks/types";
import type { Sequence } from "@/features/timeline/sequence";
import { reportFailure } from "@/lib/backend";
import { formatTimecode, framesPerSecond } from "@/lib/format";
import { isTyping } from "@/lib/keys";
import type { AssetView } from "@/lib/types";
import { sequencePlayhead } from "@/store/playhead";

import { ClipStage, type ClipLayers, type LayersOf, type StageTags } from "./clipStage";
import { sceneDrawer } from "./sceneSnapshot";
import { previewOverlayFrom, SequenceOverlayLayer } from "./sequenceOverlayLayer";
import { clipMusicOf, SequenceSounds } from "./sequenceSounds";
import { SequenceEngine, type Element } from "./sequenceEngine";
import { playlist, type PlayClip } from "./sequencePlayback";
import type { EntryWindow } from "./transitionPlayback";

export interface SequencePlayerHandle {
  /** Moves the playhead to a sequence instant, in microseconds. */
  seek: (us: number) => void;
  play: () => void;
  pause: () => void;
  /** The element on screen and the clips the layers of each stage have (S14-A2). */
  stages: () => { active: Element; tags: [StageTags, StageTags] };
  /** The subtitle layer of each stage, for the probes. */
  captions: () => [CaptionLayerHandle | null, CaptionLayerHandle | null];
  /** What the subtitle layer of each stage drew, and the clip of a scene, for the probes (S14-A5). */
  captionStats: () => [CaptionLayerStats, CaptionLayerStats];
  clipOfScene: (element: Element, tag: number) => number;
  /** Stops or starts the subtitles following the picture, for the probes (S14-A5). */
  freezeCaptions: (frozen: boolean) => void;
  /** The pieces of the music of the sequence and their elements, for the probes (S14-A4). */
  music: () => ReturnType<SequenceSounds["musicProbe"]>;
  /** Silences the music of the sequence, for the probes. */
  silenceMusic: () => void;
  /**
   * Draws a picture in place of the frame of the stage on screen, or of the
   * other one with `partner` (the side that waits in a dissolve, S16-A4),
   * through the colour of its clip or `table` (the measurement of S14-A3).
   */
  drawSource: (
    rgb: Uint8Array,
    width: number,
    height: number,
    table: { url: string; size: number } | null,
    partner?: boolean,
  ) => Promise<void>;
}

/** The rate of the timecode until the sequence has a format of its own. */
const TIMECODE_FPS = 30;

type Preview = SequencePreviewView_Serialize;

/** The transition into each clip, by its operation, as the export makes it (ADR 0030). */
export function entriesOf(preview: Preview | null): Map<number, EntryWindow> {
  const entries = new Map<number, EntryWindow>();
  if (preview === null) return entries;
  const [num, den] = preview.frameRate;
  if (num <= 0 || den <= 0) return entries;
  const frameUs = (1_000_000 * den) / num;
  for (const clip of preview.clips) {
    if (clip.entry === null) continue;
    entries.set(clip.clipId, { ...clip.entry, frameUs });
  }
  return entries;
}

/** The layers of every clip of `preview`, by clip, as the stages use them. */
function layersOf(preview: Preview | null, wholeFrame: boolean): LayersOf {
  const byClip = new Map<number, ClipLayers>();
  for (const clip of preview?.clips ?? []) {
    byClip.set(clip.clipId, {
      clipId: clip.clipId,
      startUs: clip.startUs ?? 0,
      endUs: clip.endUs ?? 0,
      captions: {
        scene: clip.captions.scene,
        width: clip.captions.width,
        height: clip.captions.height,
        frameRate: clip.captions.frameRate,
        keptFrames: clip.captions.keptFrames,
      },
      frame: playerFrameOf(frameFrom(clip.assetId, "", clip.frame), wholeFrame),
      voiceUrl: clip.voiceUrl,
      exportShiftUs: (clip.exportAtUs ?? 0) - (clip.atUs ?? 0),
      overlays: clip.overlays.map(overlayFrom),
      removed: clip.removed.map((range) => ({ start: range.start ?? 0, end: range.end ?? 0 })),
      effects: clip.effects
        .map((effect) => ({
          id: effect.id,
          start: (effect.sourceMs ?? 0) / 1000,
          url: effect.url,
          offset: (effect.trimStartMs ?? 0) / 1000,
          length: (effect.lengthMs ?? 0) / 1000,
          gain: 10 ** ((effect.volumeDb ?? 0) / 20),
        }))
        .sort((a, b) => a.start - b.start),
    });
  }
  // Layers read for another stretch of the clip (split since) are not its own.
  return (clip: PlayClip) => {
    const layers = byClip.get(clip.clipId);
    return layers !== undefined && layers.startUs === clip.startUs && layers.endUs === clip.endUs
      ? layers
      : null;
  };
}

/**
 * The player of the sequence of several videos: the clips one after the
 * other, without a pause at the seams (ADR 0025, item 12). Each of its two
 * elements is on a stage with the layers of its clip, read as the export
 * reads them (ADR 0027): the framing, the colour, the subtitles and the
 * treated voice. The sound effects of the clip on screen and the music of
 * the sequence, ducked under the speech, play with them.
 */
export function SequencePlayer({
  sequence,
  assets,
  preview = null,
  wholeFrame = false,
  bypass = false,
  overlay,
  fontUrls = [],
  onFrame,
  onPlayingChange,
  onPresented,
  onRevealed,
  standby = true,
  ref,
}: {
  sequence: Sequence;
  assets: readonly Pick<AssetView, "id" | "proxyUrl" | "proxyFrameRate" | "frameRate">[];
  /** The layers of the clips; null shows the pictures as they are. */
  preview?: Preview | null;
  /** Shows the whole source of every clip, without its window. */
  wholeFrame?: boolean;
  /** "Antes/Depois": the sound of the proxies instead of the treated voices. */
  bypass?: boolean;
  /** Drawn over the format of the sequence (the safe areas). */
  overlay?: ReactNode;
  /** Fonts the user imported, for the subtitles. */
  fontUrls?: readonly string[];
  /** Told the video and the instant of every frame shown, playing or seeking. */
  onFrame?: (assetId: number, mediaTime: number) => void;
  /** Told when playback starts and stops. */
  onPlayingChange?: (playing: boolean) => void;
  /** Every frame each element presents (the probe of S13-A1). */
  onPresented?: (
    element: number,
    clip: number,
    mediaTime: number,
    displayTime: number,
    /** The `now` of the frame callback. */
    callbackTime?: number,
    /** `presentationTime` and `presentedFrames` of the frame. */
    presentation?: { time: number; frames: number },
    /** A cut frame presented under the still of a jump, which nobody sees. */
    covered?: boolean,
  ) => void;
  /** The still over the jump of a cut went away (ADR 0031, item 19), for the probes. */
  onRevealed?: (element: number, clip: number, mediaTime: number, time: number) => void;
  /** Off only for the control of the probe: nothing waits on the next clip. */
  standby?: boolean;
  ref?: Ref<SequencePlayerHandle>;
}) {
  const { t } = useTranslation();
  const area = useRef<HTMLDivElement>(null);
  const overlayBox = useRef<HTMLDivElement>(null);
  // The overlays of the sequence, over both stages (ADR 0031, item 14).
  const sequenceLayerHost = useRef<HTMLDivElement>(null);
  const sequenceLayer = useRef<SequenceOverlayLayer | null>(null);
  // Where the export starts each clip, against the sequence.
  const exportShift = useRef<(clip: PlayClip) => number>(() => 0);
  const containers = [useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null)] as const;
  const clipBoxes = [useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null)] as const;
  const videos = [useRef<HTMLVideoElement>(null), useRef<HTMLVideoElement>(null)] as const;
  const colours = [useRef<HTMLCanvasElement>(null), useRef<HTMLCanvasElement>(null)] as const;
  const stills = [useRef<HTMLCanvasElement>(null), useRef<HTMLCanvasElement>(null)] as const;
  const voices = [useRef<HTMLAudioElement>(null), useRef<HTMLAudioElement>(null)] as const;
  const overlayHosts = [useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null)] as const;
  // The sounds that are not on a stage: the effects of the clip on screen,
  // the music of the sequence and that of the video of each clip, the two
  // on one output (ADR 0029, item 22).
  const sounds = useMemo(() => {
    const output = sharedOutput();
    return new SequenceSounds(
      new EffectsPreview(),
      new BufferMusic(output),
      new BufferMusic(output),
    );
  }, []);
  useEffect(() => () => sounds.dispose(), [sounds]);
  useEffect(() => {
    sounds.setMusic(
      (preview?.music ?? []).map(musicFrom),
      (preview?.regions ?? []).map(regionFrom),
    );
    const { music, regions } = clipMusicOf(preview);
    sounds.setClipMusic(music, regions);
  }, [sounds, preview]);
  const captionLayers = [
    useRef<CaptionLayerHandle>(null),
    useRef<CaptionLayerHandle>(null),
  ] as const;
  const stats = useMemo<[CaptionLayerStats, CaptionLayerStats]>(
    () => [newCaptionLayerStats(), newCaptionLayerStats()],
    [],
  );
  const engine = useRef<SequenceEngine | null>(null);
  const stages = useRef<[ClipStage, ClipStage] | null>(null);
  const timecode = useRef<HTMLSpanElement>(null);
  const position = useRef<HTMLInputElement>(null);
  const [playing, setPlaying] = useState(false);
  const [waiting, setWaiting] = useState(false);
  // The error of a colour table stays until other layers are given.
  const [colourError, setColourError] = useState<{ layers: LayersOf; detail: string } | null>(null);
  const listeners = useRef({ onFrame, onPresented, onRevealed, onPlayingChange });
  useEffect(() => {
    listeners.current = { onFrame, onPresented, onRevealed, onPlayingChange };
  }, [onFrame, onPresented, onRevealed, onPlayingChange]);

  const entries = useMemo(() => entriesOf(preview), [preview]);
  const list = useMemo(() => {
    const byId = new Map(assets.map((asset) => [asset.id, asset]));
    return playlist(
      sequence,
      (assetId) => {
        const asset = byId.get(assetId);
        return {
          url: asset?.proxyUrl ?? null,
          fps:
            framesPerSecond(asset?.proxyFrameRate ?? null) ??
            framesPerSecond(asset?.frameRate ?? null) ??
            30,
        };
      },
      (clipId) => entries.get(clipId) ?? null,
    );
  }, [sequence, assets, entries]);
  const layers = useMemo(() => layersOf(preview, wholeFrame), [preview, wholeFrame]);
  const layersNow = useRef(layers);
  useEffect(() => {
    layersNow.current = layers;
  }, [layers]);

  useEffect(() => {
    const parts = [0, 1].map((index) => {
      const container = containers[index]?.current ?? null;
      const clipBox = clipBoxes[index]?.current ?? null;
      const video = videos[index]?.current ?? null;
      const colour = colours[index]?.current ?? null;
      const still = stills[index]?.current ?? null;
      const voice = voices[index]?.current ?? null;
      const overlayHost = overlayHosts[index]?.current ?? null;
      return container === null ||
        clipBox === null ||
        video === null ||
        colour === null ||
        still === null ||
        voice === null ||
        overlayHost === null
        ? null
        : { container, clipBox, video, still, colour, voice, overlayHost };
    });
    const [a, b] = parts;
    if (a === null || b === null || a === undefined || b === undefined) return;
    const made = [a, b].map((part, index) => {
      const stage = new ClipStage({
        ...part,
        captions: () => captionLayers[index]?.current ?? null,
        stats: stats[index] ?? newCaptionLayerStats(),
        onColourError: (detail: string) => setColourError({ layers: layersNow.current, detail }),
      });
      stage.setLayers(layersNow.current);
      return stage;
    }) as [ClipStage, ClipStage];
    stages.current = made;
    const probing = listeners.current.onPresented !== undefined;
    const created = new SequenceEngine(
      [a.video, b.video],
      {
        time: (us: number, clip: PlayClip | null, mediaTime: number, displayTime?: number) => {
          sequencePlayhead.us = us;
          setWaiting(clip !== null && clip.url === null);
          if (timecode.current !== null) {
            timecode.current.textContent = formatTimecode(us / 1_000_000, TIMECODE_FPS);
          }
          if (position.current !== null && document.activeElement !== position.current) {
            position.current.value = String(us / 1_000_000);
          }
          if (clip !== null) listeners.current.onFrame?.(clip.assetId, mediaTime);
          sounds.frame(clip, mediaTime, us, displayTime);
          sequenceLayer.current?.frameAt(
            (us + (clip === null ? 0 : exportShift.current(clip))) / 1_000_000,
          );
        },
        playing: (now: boolean) => {
          sounds.setPlaying(now);
          setPlaying(now);
          listeners.current.onPlayingChange?.(now);
        },
        ...(probing
          ? {
              presented: (
                element: number,
                clip: number,
                mediaTime: number,
                displayTime: number,
                callbackTime?: number,
                presentation?: { time: number; frames: number },
                covered?: boolean,
              ) =>
                listeners.current.onPresented?.(
                  element,
                  clip,
                  mediaTime,
                  displayTime,
                  callbackTime,
                  presentation,
                  covered,
                ),
              revealed: (element: number, clip: number, mediaTime: number, time: number) =>
                listeners.current.onRevealed?.(element, clip, mediaTime, time),
            }
          : {}),
      },
      standby,
      sequencePlayhead.us,
      {
        containers: [a.container, b.container],
        prepare: (element, clip, seconds) => made[element].prepare(clip, seconds),
        still: (element, still) => made[element].setStill(still),
        cover: (element, cover) => made[element].cover(cover),
      },
    );
    engine.current = created;
    return () => {
      created.destroy();
      for (const stage of made) stage.destroy();
      engine.current = null;
      stages.current = null;
    };
    // The refs are stable; the stages and the engine live as long as the player.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [standby]);

  useEffect(() => {
    const host = sequenceLayerHost.current;
    if (host === null) return;
    const drawer = sceneDrawer();
    const layer = new SequenceOverlayLayer(host, drawer.draw, (detail) =>
      reportFailure("sequenceText", detail),
    );
    sequenceLayer.current = layer;
    return () => {
      layer.dispose();
      drawer.dispose();
      sequenceLayer.current = null;
    };
  }, [standby]);
  useEffect(() => {
    sequenceLayer.current?.setOverlays(
      (preview?.overlays ?? []).map(previewOverlayFrom),
      preview?.frameRate ?? [30, 1],
      [preview?.width ?? 0, preview?.height ?? 0],
    );
  }, [preview, standby]);

  // The box of the format of the sequence follows the size of the panel and
  // the format; each clip is placed in it as the export places it.
  const formatWidth = preview?.width ?? 0;
  const formatHeight = preview?.height ?? 0;
  useEffect(() => {
    const element = area.current;
    if (element === null) return;
    const format =
      formatWidth > 0 && formatHeight > 0 ? { width: formatWidth, height: formatHeight } : null;
    const measure = (): void => {
      const width = element.clientWidth;
      const height = element.clientHeight;
      const aspect =
        format === null ? (height > 0 ? width / height : 1) : format.width / format.height;
      const box = fitBox(width, height, aspect);
      for (const stage of stages.current ?? []) stage.setBox(box, format);
      const over = overlayBox.current;
      if (over !== null) {
        over.style.left = `${box.left}px`;
        over.style.top = `${box.top}px`;
        over.style.width = `${box.width}px`;
        over.style.height = `${box.height}px`;
      }
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, [formatWidth, formatHeight, standby]);

  // A new list (an edit, a proxy that got ready) keeps the playhead where it is.
  useEffect(() => {
    for (const stage of stages.current ?? []) stage.setLayers(layersNow.current);
    engine.current?.setSequence(sequence, list);
  }, [sequence, list]);

  // "Antes/Depois" swaps which sound each stage lets through.
  useEffect(() => {
    for (const stage of stages.current ?? []) stage.setBypass(bypass);
  }, [bypass, standby]);

  // New layers (an edit of a video, the whole frame) are drawn without a pause.
  useEffect(() => {
    sounds.setEffects((clip) => layers(clip)?.effects ?? null);
    sounds.setShift((clip) => layers(clip)?.exportShiftUs ?? 0);
    exportShift.current = (clip) => layers(clip)?.exportShiftUs ?? 0;
    for (const stage of stages.current ?? []) stage.setLayers(layers);
    engine.current?.refresh();
  }, [layers, sounds]);

  useImperativeHandle(ref, () => ({
    seek: (us) => void engine.current?.seek(us),
    play: () => engine.current?.play(),
    pause: () => engine.current?.pause(),
    stages: () => {
      const [first, second] = stages.current ?? [];
      const none: StageTags = { picture: -1, captions: -1, colour: -1, voice: -1 };
      return {
        active: engine.current?.activeElement() ?? 0,
        tags: [first?.tags() ?? none, second?.tags() ?? none],
      };
    },
    captions: () => [captionLayers[0].current, captionLayers[1].current],
    captionStats: () => stats,
    clipOfScene: (element, tag) => stages.current?.[element].clipOfScene(tag) ?? -1,
    freezeCaptions: (frozen) => {
      for (const stage of stages.current ?? []) stage.freezeCaptions(frozen);
    },
    music: () => sounds.musicProbe(),
    silenceMusic: () => sounds.silenceMusic(),
    drawSource: async (rgb, width, height, table, partner = false) => {
      const active = engine.current?.activeElement() ?? 0;
      const stage = stages.current?.[partner ? 1 - active : active];
      if (stage === undefined) throw new Error("the player has no stage");
      await stage.drawSource(rgb, width, height, table);
    },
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
        ref={area}
        className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden rounded-lg bg-black"
        onClick={() => engine.current?.toggle()}
      >
        {([0, 1] as const).map((index) => (
          <div
            key={index}
            ref={containers[index]}
            data-testid={`sequence-stage-${index}`}
            // Black under the picture: in a dissolve the upper stage shows
            // its bars as the export mixes them, black, and not the clip
            // under it (ADR 0030, item 9a; S16-A4).
            className="absolute overflow-hidden bg-black"
          >
            <div ref={clipBoxes[index]} className="absolute overflow-hidden">
              <video
                ref={videos[index]}
                // The proxies come from another origin (stream://, which
                // allows any): without CORS the colour canvas could not read
                // their frames.
                crossOrigin="anonymous"
                preload="auto"
                playsInline
                data-testid={`sequence-video-${index}`}
                className="absolute top-0 left-0 max-w-none origin-top-left"
              />
              <canvas
                ref={stills[index]}
                aria-hidden
                data-testid={`sequence-still-${index}`}
                className="pointer-events-none absolute top-0 left-0 hidden origin-top-left"
              />
              <canvas
                ref={colours[index]}
                aria-hidden
                data-testid={`sequence-colour-${index}`}
                className="pointer-events-none absolute top-0 left-0 hidden origin-top-left"
              />
              <div
                ref={overlayHosts[index]}
                aria-hidden
                data-testid={`sequence-overlays-${index}`}
                className="pointer-events-none absolute inset-0 overflow-hidden"
              />
              <audio ref={voices[index]} preload="auto" data-testid={`sequence-voice-${index}`} />
              <CaptionLayer ref={captionLayers[index]} fontUrls={fontUrls} stats={stats[index]} />
            </div>
          </div>
        ))}
        <div ref={overlayBox} className="pointer-events-none absolute">
          <div
            ref={sequenceLayerHost}
            aria-hidden
            data-testid="sequence-layer"
            className="pointer-events-none absolute inset-0 overflow-hidden"
          />
          {overlay}
        </div>
        {waiting && (
          <p className="absolute inset-x-0 text-center text-sm text-muted">
            {t("player.waitingProxy")}
          </p>
        )}
        {colourError !== null && colourError.layers === layers && (
          <p role="alert" className="absolute bottom-2 left-2 text-xs text-danger">
            {t("player.colourError", { detail: colourError.detail })}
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
