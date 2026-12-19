/**
 * The music of the sequence in its preview (ADR 0027, item 13, clarification
 * of the audit): each piece is its file, decoded once, played by an
 * `AudioBufferSourceNode` scheduled on the clock of the `AudioContext`.
 *
 * The `<audio>` element the music used before lost time on its start, on
 * every change of speed and on every jump of the picture, and no correction
 * of the element brought S14-A4 within a frame (item 8). The clock of the
 * context follows the wall clock (item 8 measured ± 8 ms), and a source
 * starts on the sample it is given. So a piece is started on the moment
 * its first frame is on screen, and when the picture moves away from it
 * (a seam that comes late, a frame held), it is put back by starting it
 * again at the right place, with a short cross-fade.
 */
import { reportFailure } from "@/lib/backend";

import { musicGain } from "./gain";
import { filePosition } from "./musicPreview";
import type { DuckRegion, MusicClip } from "./types";

/** How long the gain takes to reach the value of a frame: no step, no click. */
const GAIN_GLIDE_SECONDS = 0.03;
/** How far ahead of its start a piece is scheduled, in milliseconds of the export. */
const LOOK_AHEAD_MS = 250;
/** Drift on two frames in a row that puts a piece back; one frame alone moves nothing. */
const REANCHOR_SECONDS = 0.016;
/** The cross-fade between a piece and itself put back. */
const CROSS_FADE_SECONDS = 0.012;
/**
 * How much before its first frame a piece starts: the frames of a 60 Hz
 * screen come a few milliseconds off their slot, and one that came early
 * would be before the music (ADR 0027, item 13). Far inside a frame.
 */
const START_LEAD_SECONDS = 0.008;
/** The least time before the clock of the context that a start can be given. */
const SCHEDULE_MARGIN_SECONDS = 0.01;

/** What the preview needs of the Web Audio API: an `AudioContext`, or a fake in tests. */
export interface BufferOut {
  readonly currentTime: number;
  readonly state: string;
  readonly destination: AudioNode;
  /** Latencies of the output, in seconds, where the browser gives them (the probes note them). */
  readonly baseLatency?: number;
  readonly outputLatency?: number;
  getOutputTimestamp(): AudioTimestamp;
  createBufferSource(): AudioBufferSourceNode;
  createGain(): GainNode;
  decodeAudioData(data: ArrayBuffer): Promise<AudioBuffer>;
  resume(): Promise<void>;
  close(): Promise<void>;
}

/** A piece as it is scheduled: where in its file, from when, at what speed. */
export interface Scheduled {
  /** The piece (`MusicClip.id`). */
  id: number;
  url: string;
  /** Time of the context at which `offset` of the file is heard. */
  when: number;
  offset: number;
  rate: number;
}

interface Playing extends Scheduled {
  source: AudioBufferSourceNode;
  gain: GainNode;
  /** Frames in a row with a drift above `REANCHOR_SECONDS`. */
  off: number;
  /** The piece it replaced, heard until this one starts. */
  replaced: Scheduled | null;
}

/**
 * The time of the context at which a frame expected on screen at
 * `displayTime` (the clock of `performance.now()`) is heard, by the output
 * timestamp of `out`: the sample leaving the device at a known moment.
 * `null` while the context does not play.
 */
export function contextAt(out: BufferOut, displayTime: number): number | null {
  if (out.state !== "running") return null;
  const stamp = out.getOutputTimestamp();
  if (stamp.contextTime === undefined || stamp.performanceTime === undefined) return null;
  if (stamp.performanceTime === 0) return null;
  return stamp.contextTime + (displayTime - stamp.performanceTime) / 1000;
}

/** Where `piece` is heard at `at` (a time of the context), in its file; null before its start. */
export function heardAt(piece: Scheduled, at: number): number | null {
  if (at < piece.when) return null;
  return piece.offset + (at - piece.when) * piece.rate;
}

function describe(error: unknown): string {
  return error instanceof Error ? `${error.name}: ${error.message}` : String(error);
}

/**
 * One output for several `BufferMusic`: each call gives the same context,
 * closed when the last user closes its own (ADR 0029, item 22), so the
 * music of the sequence and that of each clip share one clock of output
 * and one latency.
 */
export function sharedOutput(
  make: () => BufferOut = () => new AudioContext({ latencyHint: "interactive" }),
): () => BufferOut {
  let shared: BufferOut | null = null;
  let users = 0;
  return () => {
    const real = shared ?? make();
    shared = real;
    users += 1;
    let closed = false;
    return new Proxy(real, {
      get(target, key) {
        if (key === "close") {
          return async () => {
            if (closed) return;
            closed = true;
            users -= 1;
            if (users > 0) return;
            shared = null;
            await target.close();
          };
        }
        const value: unknown = Reflect.get(target, key, target);
        return typeof value === "function" ? (value as () => unknown).bind(target) : value;
      },
    });
  };
}

export class BufferMusic {
  private clips: MusicClip[] = [];
  private regions: DuckRegion[] = [];
  private playing = false;
  private out: BufferOut | null = null;
  private master: GainNode | null = null;
  private readonly buffers = new Map<string, AudioBuffer>();
  private readonly loading = new Set<string>();
  private readonly pieces = new Map<number, Playing>();
  private readonly reported = new Set<string>();
  /** The context could not be made: said once, not tried again on every frame. */
  private unavailable = false;

  constructor(
    private readonly makeOut: () => BufferOut = () =>
      new AudioContext({ latencyHint: "interactive" }),
    private readonly load: (url: string) => Promise<ArrayBuffer> = async (url) => {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      return response.arrayBuffer();
    },
    private readonly report: (detail: string) => void = (detail) =>
      reportFailure("playback", detail),
  ) {}

  /** The pieces to play and the ducking regions, in the time of the export. */
  setMusic(clips: MusicClip[], regions: DuckRegion[]): void {
    this.clips = clips.filter((clip) => !clip.missing);
    this.regions = regions;
    const wanted = new Set(this.clips.map((clip) => clip.id));
    for (const id of [...this.pieces.keys()]) if (!wanted.has(id)) this.stop(id, null);
    const urls = new Set(this.clips.map((clip) => clip.url));
    for (const url of [...this.buffers.keys()]) if (!urls.has(url)) this.buffers.delete(url);
    for (const clip of this.clips) this.decode(clip);
  }

  setPlaying(playing: boolean): void {
    this.playing = playing;
    if (!playing) for (const id of [...this.pieces.keys()]) this.stop(id, null);
    else
      this.output()
        ?.resume()
        .catch((error: unknown) => this.report(`music of the sequence: ${describe(error)}`));
  }

  /** Silences every piece (the probes run unattended); the timing is unchanged. */
  silence(): void {
    const out = this.output();
    if (this.master !== null && out !== null) this.master.gain.setValueAtTime(0, out.currentTime);
  }

  /**
   * A frame at `seconds` of the export, expected on screen at `displayTime`
   * (the clock of `performance.now()`), the picture playing at `rate`.
   */
  frame(seconds: number, rate = 1, displayTime = performance.now()): void {
    if (!this.playing) return;
    const out = this.output();
    if (out === null) return;
    const at = contextAt(out, displayTime);
    if (at === null) return;
    const ms = seconds * 1000;
    for (const clip of this.clips) {
      const position = filePosition(clip, ms);
      const piece = this.pieces.get(clip.id);
      if (position === null) {
        const ahead = clip.startMs - ms;
        if (ahead > 0 && ahead <= LOOK_AHEAD_MS) {
          // Scheduled on the moment its first frame is on screen; again if
          // the picture moved since.
          const when = at + ahead / 1000 / rate - START_LEAD_SECONDS;
          if (piece !== undefined && Math.abs(piece.when - when) <= REANCHOR_SECONDS) continue;
          if (piece !== undefined) this.stop(clip.id, null);
          this.start(out, clip, when, clip.trimMs / 1000, rate, null);
        } else if (piece !== undefined) {
          this.stop(clip.id, null);
        }
        continue;
      }
      if (piece === undefined) {
        this.start(out, clip, at, position, rate, null);
        continue;
      }
      this.glide(piece, musicGain(clip, this.regions, ms), out.currentTime);
      const heard = heardAt(piece, at);
      // Not heard yet: it was scheduled on its start, which is still ahead.
      if (heard === null && piece.when - at < 1 / 30) continue;
      const drift = heard === null ? Infinity : heard - position;
      piece.off = Math.abs(drift) > REANCHOR_SECONDS ? piece.off + 1 : 0;
      if (piece.rate !== rate || piece.off >= 2) {
        // Started again where the picture is, faded across.
        this.start(out, clip, at, position, rate, piece);
      }
    }
  }

  /** The pieces as scheduled now and the context, for the probes (S14-A4). */
  probe(): { clips: readonly MusicClip[]; scheduled: Scheduled[]; out: BufferOut | null } {
    // In the order they are heard: a piece put back after the one it replaced.
    const scheduled = [...this.pieces.values()].flatMap(
      ({ id, url, when, offset, rate, replaced }) => [
        ...(replaced === null ? [] : [replaced]),
        { id, url, when, offset, rate },
      ],
    );
    return { clips: this.clips, scheduled, out: this.out };
  }

  dispose(): void {
    for (const id of [...this.pieces.keys()]) this.stop(id, null);
    this.buffers.clear();
    void this.out?.close();
    this.out = null;
    this.master = null;
  }

  private output(): BufferOut | null {
    if (this.out === null && !this.unavailable) {
      try {
        const out = this.makeOut();
        this.master = out.createGain();
        this.master.connect(out.destination);
        this.out = out;
      } catch (error) {
        // Without Web Audio the music of the sequence cannot play (invariant 9).
        this.unavailable = true;
        this.master = null;
        this.report(`music of the sequence: no audio output: ${describe(error)}`);
      }
    }
    return this.out;
  }

  private decode(clip: MusicClip): void {
    if (this.buffers.has(clip.url) || this.loading.has(clip.url)) return;
    const out = this.output();
    if (out === null) return;
    this.loading.add(clip.url);
    // Decoded off the main thread by the browser (invariant 6).
    void this.load(clip.url)
      .then((data) => out.decodeAudioData(data))
      .then((buffer) => {
        if (this.out === out) this.buffers.set(clip.url, buffer);
      })
      .catch((error: unknown) => this.fail(clip, error))
      .finally(() => this.loading.delete(clip.url));
  }

  /**
   * Starts `clip` at `offset` of its file, heard at `when` of the context
   * (moved on, with the offset, if that is already past), replacing
   * `replaced` with a cross-fade.
   */
  private start(
    out: BufferOut,
    clip: MusicClip,
    when: number,
    offset: number,
    rate: number,
    replaced: Playing | null,
  ): void {
    const buffer = this.buffers.get(clip.url);
    const master = this.master;
    if (buffer === undefined || master === null) return;
    const earliest = out.currentTime + SCHEDULE_MARGIN_SECONDS;
    if (when < earliest) {
      offset += (earliest - when) * rate;
      when = earliest;
    }
    if (offset >= buffer.duration) return;
    const source = out.createBufferSource();
    source.buffer = buffer;
    source.playbackRate.value = rate;
    const gain = out.createGain();
    source.connect(gain);
    gain.connect(master);
    const ms = clip.startMs + (offset - clip.trimMs / 1000) * 1000;
    const level = musicGain(clip, this.regions, Math.max(clip.startMs, ms));
    if (replaced === null) {
      gain.gain.setValueAtTime(level, when);
    } else {
      gain.gain.setValueAtTime(0, when);
      gain.gain.linearRampToValueAtTime(level, when + CROSS_FADE_SECONDS);
      replaced.gain.gain.cancelScheduledValues(when);
      replaced.gain.gain.setValueAtTime(replaced.gain.gain.value, when);
      replaced.gain.gain.linearRampToValueAtTime(0, when + CROSS_FADE_SECONDS);
      replaced.source.stop(when + CROSS_FADE_SECONDS);
    }
    source.start(when, Math.max(0, offset));
    // It ends where the piece ends in the export.
    const end = (clip.trimMs + clip.endMs - clip.startMs) / 1000;
    source.stop(when + Math.max(0, end - offset) / rate);
    this.pieces.set(clip.id, {
      id: clip.id,
      url: clip.url,
      when,
      offset: Math.max(0, offset),
      rate,
      source,
      gain,
      off: 0,
      replaced:
        replaced === null
          ? null
          : {
              id: replaced.id,
              url: replaced.url,
              when: replaced.when,
              offset: replaced.offset,
              rate: replaced.rate,
            },
    });
  }

  private stop(id: number, at: number | null): void {
    const piece = this.pieces.get(id);
    if (piece === undefined) return;
    this.pieces.delete(id);
    try {
      if (at === null) piece.source.stop();
      else piece.source.stop(at);
    } catch {
      // A source never started (no buffer yet) has nothing to stop.
    }
    piece.gain.disconnect();
  }

  private glide(piece: Playing, value: number, now: number): void {
    if (now < piece.when) return;
    const param = piece.gain.gain;
    param.cancelScheduledValues(now);
    param.setValueAtTime(param.value, now);
    param.linearRampToValueAtTime(value, now + GAIN_GLIDE_SECONDS);
  }

  private fail(clip: MusicClip, error: unknown): void {
    if (this.reported.has(clip.path)) return;
    this.reported.add(clip.path);
    this.report(`music ${clip.name} (${clip.path}): ${describe(error)}`);
  }
}
