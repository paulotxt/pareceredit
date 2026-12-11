/**
 * The sound effects heard in the preview (docs/adr/0017-decisoes-da-sprint-7.md,
 * item 14). The positions come from Rust, already through the cuts; nothing
 * here computes them again. The preview plays what the export plays: the
 * enabled, accepted effects whose sound is in the library. A suggestion is
 * heard from its own play button.
 */
import { reportFailure } from "@/lib/backend";
import type { EffectsView } from "@/lib/types";

/** One effect as the preview plays it, in seconds of the source. */
export interface PreviewEffect {
  id: number;
  /** Where it starts on the source timeline, which the player follows. */
  start: number;
  url: string;
  /** Part of the sound skipped at its start. */
  offset: number;
  length: number;
  /** Linear gain. */
  gain: number;
}

/** A frame further than this from the last one is a seek or a jump over a cut. */
const LARGEST_STEP = 0.5;
/** After a seek or a jump, an effect that started this little before still plays. */
const CATCH_UP = 0.1;

/** The effects the export would play, by start. */
export function audibleEffects(view: EffectsView | null): PreviewEffect[] {
  if (view === null) return [];
  return view.effects
    .filter(
      (effect) =>
        effect.enabled && effect.state === "accepted" && !effect.missing && effect.url !== null,
    )
    .map((effect) => ({
      id: effect.id,
      start: effect.sourceMs / 1000,
      url: effect.url ?? "",
      offset: effect.trimStartMs / 1000,
      length: effect.lengthMs / 1000,
      gain: 10 ** ((effect.volumeDb ?? 0) / 20),
    }))
    .sort((a, b) => a.start - b.start);
}

/**
 * The effects to start on the frame at `now`, when the frame before was at
 * `last` (`null` after a pause or a seek): those that began since the last
 * frame, or, after a jump, those that began a moment ago.
 */
export function dueEffects(
  effects: readonly PreviewEffect[],
  last: number | null,
  now: number,
): PreviewEffect[] {
  const step = last === null ? Number.POSITIVE_INFINITY : now - last;
  const from = step > 0 && step < LARGEST_STEP && last !== null ? last : now - CATCH_UP;
  return effects.filter(
    (effect) => effect.start > from && effect.start <= now && now - effect.start < effect.length,
  );
}

/**
 * The whole file at `url`, asked in ranges: the stream protocol answers a
 * request without a range only for files up to one chunk (4 MiB), and an
 * imported sound of 30 s is about 11 MiB of float samples.
 */
export async function fetchWhole(
  url: string,
  get: (url: string, init: RequestInit) => Promise<Response> = (target, init) =>
    fetch(target, init),
): Promise<ArrayBuffer> {
  const parts: Uint8Array[] = [];
  let received = 0;
  let total: number | null = null;
  while (total === null || received < total) {
    const response = await get(url, { headers: { Range: `bytes=${received}-` } });
    if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
    const part = new Uint8Array(await response.arrayBuffer());
    const range = /\/(\d+)$/.exec(response.headers.get("Content-Range") ?? "");
    // A plain 200 is the whole file.
    total = response.status === 206 && range?.[1] !== undefined ? Number(range[1]) : part.length;
    if (part.length === 0 && received < total) throw new Error(`${url}: empty range`);
    parts.push(part);
    received += part.length;
  }
  const whole = new Uint8Array(received);
  let at = 0;
  for (const part of parts) {
    whole.set(part, at);
    at += part.length;
  }
  return whole.buffer;
}

/** What the engine needs of the Web Audio API: an `AudioContext`, or a fake in tests. */
export interface AudioOut {
  currentTime: number;
  destination: AudioNode;
  decodeAudioData(data: ArrayBuffer): Promise<AudioBuffer>;
  createBufferSource(): AudioBufferSourceNode;
  createGain(): GainNode;
  resume(): Promise<void>;
  close(): Promise<void>;
}

/**
 * Plays the effects as the player shows frames: `frame` with the media time
 * of each frame, `setPlaying` when it starts and stops. The sounds are
 * fetched once and kept decoded.
 */
export class EffectsPreview {
  private effects: PreviewEffect[] = [];
  private playing = false;
  private last: number | null = null;
  private out: AudioOut | null = null;
  private readonly buffers = new Map<string, Promise<AudioBuffer | null>>();
  private readonly sounding = new Set<AudioBufferSourceNode>();
  /** Sounds whose failure was already shown: one notice per sound, not per play. */
  private readonly reported = new Set<string>();

  constructor(
    private readonly makeOut: () => AudioOut | null = () =>
      typeof AudioContext === "undefined" ? null : (new AudioContext() as unknown as AudioOut),
    private readonly load: (url: string) => Promise<ArrayBuffer> = (url) => fetchWhole(url),
    private readonly report: (detail: string) => void = (detail) =>
      reportFailure("playback", detail),
  ) {}

  setEffects(effects: PreviewEffect[]): void {
    this.effects = effects;
    // The sounds of the edit are ready before they are needed.
    for (const effect of effects) void this.buffer(effect.url);
  }

  setPlaying(playing: boolean): void {
    this.playing = playing;
    this.last = null;
    if (!playing) this.stop();
    else void this.output()?.resume();
  }

  frame(mediaTime: number): void {
    if (!this.playing) {
      this.last = null;
      return;
    }
    const due = dueEffects(this.effects, this.last, mediaTime);
    this.last = mediaTime;
    for (const effect of due) void this.play(effect, mediaTime - effect.start);
  }

  dispose(): void {
    this.stop();
    void this.out?.close();
    this.out = null;
  }

  private output(): AudioOut | null {
    this.out ??= this.makeOut();
    return this.out;
  }

  private buffer(url: string): Promise<AudioBuffer | null> {
    let buffer = this.buffers.get(url);
    if (buffer === undefined) {
      const out = this.output();
      buffer =
        out === null
          ? Promise.resolve(null)
          : this.load(url)
              .then((data) => out.decodeAudioData(data))
              .catch((error: unknown) => {
                // Shown and logged once; the next play of the sound tries again.
                this.buffers.delete(url);
                this.fail(url, error);
                return null;
              });
      this.buffers.set(url, buffer);
    }
    return buffer;
  }

  private fail(url: string, error: unknown): void {
    if (this.reported.has(url)) return;
    this.reported.add(url);
    const reason = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
    this.report(`sound effect ${url}: ${reason}`);
  }

  private async play(effect: PreviewEffect, late: number): Promise<void> {
    const out = this.output();
    const buffer = await this.buffer(effect.url);
    if (out === null || buffer === null || !this.playing) return;
    const length = effect.length - late;
    if (length <= 0) return;
    try {
      const source = out.createBufferSource();
      const gain = out.createGain();
      source.buffer = buffer;
      gain.gain.value = effect.gain;
      source.connect(gain);
      gain.connect(out.destination);
      source.onended = () => this.sounding.delete(source);
      this.sounding.add(source);
      source.start(out.currentTime, effect.offset + late, length);
    } catch (error) {
      this.fail(effect.url, error);
    }
  }

  private stop(): void {
    for (const source of this.sounding) {
      try {
        source.stop();
      } catch {
        // Already ended.
      }
    }
    this.sounding.clear();
  }
}
