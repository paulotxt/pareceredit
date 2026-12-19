/**
 * The sounds of the player of the sequence that are not on a stage (ADR
 * 0027, items 7 and 8): the effects of the clip on screen, played from the
 * time of its video, and the music of the sequence, played from the export
 * time of the frame on screen with the gain of its ducking (item 9a).
 */

import type { PreviewEffect } from "@/features/effects/preview";
import type { BufferMusic } from "@/features/tracks/bufferMusic";
import { musicFrom, regionFrom, type DuckRegion, type MusicClip } from "@/features/tracks/types";
import type { SequencePreviewView_Serialize } from "@/bindings";

import type { PlayClip } from "./sequencePlayback";

/** What is used of `EffectsPreview`. */
export interface EffectsOut {
  setEffects: (effects: PreviewEffect[]) => void;
  setPlaying: (playing: boolean) => void;
  frame: (mediaTime: number) => void;
  dispose: () => void;
}

/** What is used of `BufferMusic`. */
export interface MusicOut {
  setMusic: (clips: MusicClip[], regions: DuckRegion[]) => void;
  setPlaying: (playing: boolean) => void;
  /** A frame at `seconds` of the export, expected on screen at `displayTime`. */
  frame: (seconds: number, rate?: number, displayTime?: number) => void;
  dispose: () => void;
  probe?: BufferMusic["probe"];
  silence?: () => void;
}

/** The effects of each clip, when they were read for it as it is now. */
export type EffectsOf = (clip: PlayClip) => PreviewEffect[] | null;

/** The export time minus the sequence time of the start of each clip, in µs. */
export type ShiftOf = (clip: PlayClip) => number;

export class SequenceSounds {
  private effectsOf: EffectsOf = () => null;
  private shiftOf: ShiftOf = () => 0;
  /** The clip whose effects are given, and from which reading. */
  private given: { clip: number; effectsOf: EffectsOf } | null = null;
  private playing = false;

  constructor(
    private readonly effects: EffectsOut,
    private readonly music: MusicOut,
    /** The music of the video of each clip, kept to its clip (ADR 0029, item 8). */
    private readonly clipMusic: MusicOut | null = null,
  ) {}

  /** The effects of the clips, from now on. */
  setEffects(effectsOf: EffectsOf): void {
    this.effectsOf = effectsOf;
  }

  /** Where the export starts each clip, against the sequence, from now on. */
  setShift(shiftOf: ShiftOf): void {
    this.shiftOf = shiftOf;
  }

  /** The music of the sequence and where it goes down, in the time of the export. */
  setMusic(clips: MusicClip[], regions: DuckRegion[]): void {
    this.music.setMusic(clips, regions);
  }

  /**
   * The music of the videos of the clips, each piece kept to its clip, and
   * where it goes down under the speech of its video, in the time of the
   * export.
   */
  setClipMusic(clips: MusicClip[], regions: DuckRegion[]): void {
    this.clipMusic?.setMusic(clips, regions);
  }

  setPlaying(playing: boolean): void {
    this.playing = playing;
    this.effects.setPlaying(playing);
    this.music.setPlaying(playing);
    this.clipMusic?.setPlaying(playing);
  }

  /**
   * A frame of `clip` at `mediaTime` of its video, at `us` of the sequence.
   * At a seam the effects of the clip before stop, as the export ends them
   * with their clip, and those of the clip that enters are given. The music
   * is at the export time of the frame: where the export starts the clip,
   * plus the time inside it.
   */
  frame(clip: PlayClip | null, mediaTime: number, us: number, displayTime?: number): void {
    if (clip !== null) {
      const given = this.given;
      if (given?.clip !== clip.index || given.effectsOf !== this.effectsOf) {
        this.effects.setPlaying(false);
        this.effects.setEffects(this.effectsOf(clip) ?? []);
        this.given = { clip: clip.index, effectsOf: this.effectsOf };
        if (this.playing) this.effects.setPlaying(true);
      }
      this.effects.frame(mediaTime);
    }
    const exportSeconds = (us + (clip === null ? 0 : this.shiftOf(clip))) / 1_000_000;
    this.music.frame(exportSeconds, 1, displayTime);
    this.clipMusic?.frame(exportSeconds, 1, displayTime);
  }

  /** The pieces of the music and their elements, for the probes (S14-A4). */
  musicProbe(): ReturnType<BufferMusic["probe"]> | null {
    return this.music.probe?.() ?? null;
  }

  /** Silences the music (the probes run unattended). */
  silenceMusic(): void {
    this.music.silence?.();
    this.clipMusic?.silence?.();
  }

  dispose(): void {
    this.effects.dispose();
    this.music.dispose();
    this.clipMusic?.dispose();
  }
}

/**
 * The music of the video of every clip, kept to its clip, and where it goes
 * down, moved from the output time of the clip to the time of the export:
 * where the export starts the clip, plus the time inside it (ADR 0029,
 * item 8).
 */
export function clipMusicOf(preview: SequencePreviewView_Serialize | null): {
  music: MusicClip[];
  regions: DuckRegion[];
} {
  const music: MusicClip[] = [];
  const regions: DuckRegion[] = [];
  for (const clip of preview?.clips ?? []) {
    const at = (clip.exportAtUs ?? 0) / 1000;
    for (const piece of clip.music) {
      const moved = musicFrom(piece);
      music.push({
        ...moved,
        startMs: moved.startMs + at,
        endMs: moved.endMs + at,
        beatsMs: moved.beatsMs.map((beat) => beat + at),
      });
    }
    for (const region of clip.regions) {
      const moved = regionFrom(region);
      regions.push({
        ...moved,
        attackStartMs: moved.attackStartMs + at,
        speechStartMs: moved.speechStartMs + at,
        speechEndMs: moved.speechEndMs + at,
        releaseEndMs: moved.releaseEndMs + at,
      });
    }
  }
  regions.sort((a, b) => a.attackStartMs - b.attackStartMs);
  return { music, regions };
}
