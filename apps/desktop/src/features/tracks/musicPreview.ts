/**
 * The music heard in the preview (docs/adr/0019-decisoes-da-sprint-8.md,
 * item 14). One `<audio>` per piece, routed through a `GainNode` that
 * applies the volume, the fades and the ducking with the formulas of the
 * export. The pieces follow the picture like the treated voice: a small
 * drift is caught up by the speed, never by a seek while playing.
 */
import { reportFailure } from "@/lib/backend";

import { musicGain } from "./gain";
import { toOutput, type Removed } from "./timemap";
import type { DuckRegion, MusicClip } from "./types";

/** Drift in seconds left alone; above it the piece plays a little faster or slower. */
const DRIFT_SECONDS = 0.04;
/** Drift beyond which the piece is put back by a seek (after a jump or a stall). */
const RESYNC_SECONDS = 0.35;
/** Largest change of speed while catching up. */
const MAX_RATE_CHANGE = 0.05;
/** How long the gain takes to reach the value of a frame: no step, no click. */
const GAIN_GLIDE_SECONDS = 0.03;

/** How a piece of music follows the picture. */
export interface MusicFollow {
  /** Drift left alone, in seconds. */
  driftSeconds: number;
  /** How far ahead the piece starts, to make up for the start of its element. */
  leadSeconds: number;
  /** Whether a change of speed keeps the pitch (a time stretch) or not (a resampling). */
  preservesPitch: boolean;
  /** Frames whose drift is averaged before judging it; 1 judges each frame alone. */
  window: number;
  /** Once the piece is being brought back, the drift it is brought back to, in seconds. */
  settleSeconds: number;
}

/** The values of the player of one video: those of before Sprint 14. */
export const PLAYER_MUSIC: MusicFollow = {
  driftSeconds: DRIFT_SECONDS,
  leadSeconds: 0,
  preservesPitch: true,
  window: 1,
  settleSeconds: DRIFT_SECONDS,
};

/**
 * The values of the player of the sequence (ADR 0027, item 8), measured in
 * the WebView2 of the app (S14-A4 probe): a piece starts about 33 ms late;
 * every change of speed with the pitch kept cost 20 to 60 ms of the time
 * of the element (the time stretch fills its window), so a resampling
 * catches up instead; and a jump of the picture over a cut costs the piece
 * about 16 ms, which a drift left alone up to 40 ms piles up.
 *
 * Measured again in T06, with 51 clips (ADR 0027, item 8, runs r1 to r5):
 * the time of a piece that starts 33 ms ahead runs on, then falls back
 * once the sound comes out, some 50 ms after the start.
 * A drift brought back only to the edge of the quiet zone stayed there, at
 * +10 to +15 ms, and every seam (the picture of the clip that enters comes
 * 0.3 to 0.8 frame late) and the swing of 25 fps on a 60 Hz screen (about
 * 8 ms) were added to it. So the drift is averaged over 6 frames and, once
 * outside the quiet zone, brought back to 3 ms. A clip of 25 fps plays at
 * 0.96 to 0.98 of the clock (2 and 3 refreshes of the screen in turn), and
 * the piece follows it some 18 ms ahead; a stronger correction (6 of speed
 * per second of drift) changed the speed on every frame, and each change
 * cost the element time: worse (ADR 0027, item 8).
 */
export const SEQUENCE_MUSIC: MusicFollow = {
  driftSeconds: 0.015,
  leadSeconds: 0.05,
  preservesPitch: false,
  window: 6,
  settleSeconds: 0.003,
};

/** Speed of a piece that brings back a `drift` (piece minus picture, in seconds). */
export function musicRate(drift: number, driftSeconds = DRIFT_SECONDS): number | null {
  if (Math.abs(drift) > RESYNC_SECONDS) return null;
  if (Math.abs(drift) <= driftSeconds) return 1;
  return 1 - Math.min(MAX_RATE_CHANGE, Math.max(-MAX_RATE_CHANGE, drift * 2));
}

/** What a piece keeps of its drift from frame to frame. */
export interface DriftState {
  /** The last drifts read, the newest last. */
  drifts: number[];
  /** Whether the piece is being brought back. */
  correcting: boolean;
}

/**
 * Speed of a piece whose drift of this frame is `drift`, by `follow`, or
 * `null` when only a seek will do. The drift judged is the average of the
 * last `follow.window` frames; a piece brought back goes on until that
 * average is within `follow.settleSeconds`. With a window of 1 and a settle
 * equal to the quiet zone, it is `musicRate` frame by frame.
 */
export function followRate(state: DriftState, drift: number, follow: MusicFollow): number | null {
  if (Math.abs(drift) > RESYNC_SECONDS) {
    state.drifts.length = 0;
    state.correcting = false;
    return null;
  }
  state.drifts.push(drift);
  if (state.drifts.length > follow.window) state.drifts.shift();
  const average = state.drifts.reduce((sum, value) => sum + value, 0) / state.drifts.length;
  if (Math.abs(average) > follow.driftSeconds) state.correcting = true;
  else if (Math.abs(average) <= follow.settleSeconds) state.correcting = false;
  if (!state.correcting) return 1;
  return 1 - Math.min(MAX_RATE_CHANGE, Math.max(-MAX_RATE_CHANGE, average * 2));
}

/** Where in its file `clip` is at `outputMs`, in seconds; `null` outside it. */
export function filePosition(clip: MusicClip, outputMs: number): number | null {
  if (outputMs < clip.startMs || outputMs >= clip.endMs) return null;
  return (clip.trimMs + outputMs - clip.startMs) / 1000;
}

/** What the preview needs of the Web Audio API: an `AudioContext`, or a fake in tests. */
export interface MusicOut {
  currentTime: number;
  destination: AudioNode;
  createMediaElementSource(element: HTMLMediaElement): AudioNode;
  createGain(): GainNode;
  resume(): Promise<void>;
  close(): Promise<void>;
}

interface Voice {
  element: HTMLAudioElement;
  gain: GainNode | null;
  drift: DriftState;
}

export class MusicPreview {
  private clips: MusicClip[] = [];
  private regions: DuckRegion[] = [];
  private removed: Removed[] = [];
  private playing = false;
  private out: MusicOut | null = null;
  private readonly voices = new Map<string, Voice>();
  /** Files whose failure was already shown: one notice per file. */
  private readonly reported = new Set<string>();

  constructor(
    private readonly makeOut: () => MusicOut | null = () =>
      typeof AudioContext === "undefined" ? null : (new AudioContext() as unknown as MusicOut),
    private readonly makeElement: () => HTMLAudioElement = () => new Audio(),
    private readonly report: (detail: string) => void = (detail) =>
      reportFailure("playback", detail),
    private readonly follow: MusicFollow = PLAYER_MUSIC,
  ) {}

  /** The pieces to play, the ducking regions and the cuts, all from Rust. */
  setMusic(clips: MusicClip[], regions: DuckRegion[], removed: Removed[]): void {
    this.clips = clips.filter((clip) => !clip.missing);
    this.regions = regions;
    this.removed = removed;
    const wanted = new Set(this.clips.map((clip) => clip.url));
    for (const [url, voice] of this.voices) {
      if (!wanted.has(url)) {
        voice.element.pause();
        voice.element.removeAttribute("src");
        this.voices.delete(url);
      }
    }
  }

  setPlaying(playing: boolean): void {
    this.playing = playing;
    if (!playing) for (const voice of this.voices.values()) voice.element.pause();
    else void this.output()?.resume();
  }

  /** Called with the source time of every frame shown, and the speed of the picture. */
  frame(mediaTime: number, rate = 1): void {
    const outputMs = toOutput(this.removed, mediaTime * 1000);
    for (const clip of this.clips) {
      const position = filePosition(clip, outputMs);
      const voice = position === null ? this.voices.get(clip.url) : this.voice(clip);
      if (voice === undefined) continue;
      const element = voice.element;
      if (position === null || !this.playing) {
        if (!element.paused) element.pause();
        continue;
      }
      this.setGain(voice, musicGain(clip, this.regions, outputMs));
      if (element.paused) {
        element.currentTime = position + this.follow.leadSeconds;
        element.playbackRate = rate;
        voice.drift = { drifts: [], correcting: false };
        this.start(clip, element);
        continue;
      }
      const speed = followRate(voice.drift, element.currentTime - position, this.follow);
      if (speed === null) element.currentTime = position;
      else element.playbackRate = speed * rate;
    }
  }

  /** The pieces and the element of each file, for the probes (S14-A4). */
  probe(): {
    clips: readonly MusicClip[];
    elements: Map<string, HTMLAudioElement>;
    clock: number | null;
  } {
    const elements = new Map<string, HTMLAudioElement>();
    for (const [url, voice] of this.voices) elements.set(url, voice.element);
    return { clips: this.clips, elements, clock: this.out?.currentTime ?? null };
  }

  dispose(): void {
    for (const voice of this.voices.values()) {
      voice.element.pause();
      voice.element.removeAttribute("src");
    }
    this.voices.clear();
    void this.out?.close();
    this.out = null;
  }

  private output(): MusicOut | null {
    this.out ??= this.makeOut();
    return this.out;
  }

  private voice(clip: MusicClip): Voice {
    let voice = this.voices.get(clip.url);
    if (voice === undefined) {
      const element = this.makeElement();
      // The stream protocol allows any origin; without this the element
      // would be silent once routed through the Web Audio graph.
      element.crossOrigin = "anonymous";
      element.preload = "auto";
      element.preservesPitch = this.follow.preservesPitch;
      element.src = clip.url;
      element.addEventListener("error", () => this.fail(clip, element.error?.message ?? ""));
      let gain: GainNode | null = null;
      const out = this.output();
      if (out !== null) {
        try {
          gain = out.createGain();
          out.createMediaElementSource(element).connect(gain);
          gain.connect(out.destination);
        } catch (error) {
          gain = null;
          this.fail(clip, error instanceof Error ? error.message : String(error));
        }
      }
      voice = { element, gain, drift: { drifts: [], correcting: false } };
      this.voices.set(clip.url, voice);
    }
    return voice;
  }

  private setGain(voice: Voice, value: number): void {
    const out = this.out;
    if (voice.gain === null || out === null) {
      // Without Web Audio the element's own volume is the best there is.
      voice.element.volume = Math.min(1, Math.max(0, value));
      return;
    }
    const param = voice.gain.gain;
    const now = out.currentTime;
    param.cancelScheduledValues(now);
    param.setValueAtTime(param.value, now);
    param.linearRampToValueAtTime(value, now + GAIN_GLIDE_SECONDS);
  }

  private start(clip: MusicClip, element: HTMLAudioElement): void {
    const started = element.play() as Promise<void> | undefined;
    started?.catch((error: unknown) => {
      // A pause before the start resolves is not a failure.
      if (error instanceof DOMException && error.name === "AbortError") return;
      this.fail(clip, error instanceof Error ? `${error.name}: ${error.message}` : String(error));
    });
  }

  private fail(clip: MusicClip, reason: string): void {
    if (this.reported.has(clip.path)) return;
    this.reported.add(clip.path);
    this.report(`music ${clip.name} (${clip.path}): ${reason}`);
  }
}
