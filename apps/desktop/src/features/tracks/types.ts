/**
 * The tracks of one asset as the interface uses them. The generated
 * bindings type every float as `number | null` (a NaN would be sent as
 * null); Rust never sends one here, and a null becomes the neutral value.
 */
import type { DuckRegionView, MusicView, SequenceTracksView, TracksView } from "@/bindings";

export interface MusicClip {
  id: number;
  /** Output time. */
  startMs: number;
  endMs: number;
  /** Part of the file skipped at its start. */
  trimMs: number;
  fileMs: number;
  volumeDb: number;
  fadeInMs: number;
  fadeOutMs: number;
  ducked: boolean;
  name: string;
  path: string;
  missing: boolean;
  url: string;
  /** The beats heard in the piece, in output time; empty without a steady beat. */
  beatsMs: number[];
  bpm: number | null;
}

export interface OverlayClip {
  id: number;
  /** Output time. */
  startMs: number;
  endMs: number;
  trimMs: number;
  /** Zero for a still picture, which lasts as long as wanted. */
  fileMs: number;
  image: boolean;
  /** Centre, as fractions of the picture. */
  x: number;
  y: number;
  /** Width as a fraction of the picture's width. */
  width: number;
  opacity: number;
  layer: number;
  /** Height over width of the file's picture. */
  aspect: number;
  name: string;
  path: string;
  missing: boolean;
  url: string;
}

/** A stretch where the music goes down, in output milliseconds. */
export interface DuckRegion {
  sourceAtUs: number;
  attackStartMs: number;
  speechStartMs: number;
  speechEndMs: number;
  releaseEndMs: number;
  /** Zero when turned off. */
  depthDb: number;
  adjusted: boolean;
}

export interface Ducking {
  enabled: boolean;
  depthDb: number;
  attackMs: number;
  releaseMs: number;
}

export interface Tracks {
  assetId: number;
  revision: number;
  music: MusicClip[];
  overlays: OverlayClip[];
  ducking: Ducking;
  regions: DuckRegion[];
  waitingForAnalysis: boolean;
  inOnedrive: boolean;
}

/** Default depth of the ducking, as in ADR 0019, item 8. */
export const DEFAULT_DEPTH_DB = 15;

export function musicFrom(clip: MusicView): MusicClip {
  return { ...clip, volumeDb: clip.volumeDb ?? 0, bpm: clip.bpm ?? null };
}

export function regionFrom(region: DuckRegionView): DuckRegion {
  return {
    sourceAtUs: region.sourceAtUs ?? 0,
    attackStartMs: region.attackStartMs ?? 0,
    speechStartMs: region.speechStartMs ?? 0,
    speechEndMs: region.speechEndMs ?? 0,
    releaseEndMs: region.releaseEndMs ?? 0,
    depthDb: region.depthDb ?? 0,
    adjusted: region.adjusted,
  };
}

/**
 * A region of the ducking of the music of the sequence, on its timeline:
 * its adjustment is held to the video whose speech starts it and to the
 * instant of that speech in the video (ADR 0029, item 17).
 */
export interface SequenceRegion extends DuckRegion {
  assetId: number;
}

/**
 * An overlay of the sequence (ADR 0031): a picture or a text, in
 * milliseconds of the sequence, placed by fractions of its frame.
 */
export interface SequenceOverlayClip {
  id: number;
  startMs: number;
  endMs: number;
  /** As the export makes them: shared out when they do not fit. */
  fadeInMs: number;
  fadeOutMs: number;
  x: number;
  y: number;
  width: number;
  opacity: number;
  layer: number;
  image: { name: string; path: string; missing: boolean; url: string; aspect: number } | null;
  text: { content: string; template: string; size: number } | null;
}

export function sequenceOverlayFrom(
  view: SequenceTracksView["overlays"][number],
): SequenceOverlayClip {
  return {
    id: view.id,
    startMs: view.startMs,
    endMs: view.endMs,
    fadeInMs: view.fadeInMs,
    fadeOutMs: view.fadeOutMs,
    x: view.x ?? 0.5,
    y: view.y ?? 0.5,
    width: view.width ?? 1,
    opacity: view.opacity ?? 1,
    layer: view.layer,
    image:
      view.image === null || view.image === undefined
        ? null
        : {
            name: view.image.name ?? "",
            path: view.image.path ?? "",
            missing: view.image.missing ?? false,
            url: view.image.url ?? "",
            aspect: view.image.aspect ?? 1,
          },
    text:
      view.text === null || view.text === undefined
        ? null
        : {
            content: view.text.content ?? "",
            template: view.text.template ?? "",
            size: view.text.size ?? 0.06,
          },
  };
}

/** The music of the sequence and its ducking (ADR 0025, item 18), and its overlays (ADR 0031). */
export interface SequenceTracks {
  revision: number;
  /** Sequence time. */
  music: MusicClip[];
  /** Sequence time, from the lowest layer up. */
  overlays: SequenceOverlayClip[];
  ducking: Tracks["ducking"];
  /** Where the music goes down, in milliseconds of the timeline of the sequence. */
  regions: SequenceRegion[];
  inOnedrive: boolean;
}

export function sequenceTracksFrom(view: SequenceTracksView): SequenceTracks {
  return {
    revision: view.revision,
    music: view.music.map(musicFrom),
    overlays: view.overlays.map(sequenceOverlayFrom),
    ducking: { ...view.ducking, depthDb: view.ducking.depthDb ?? DEFAULT_DEPTH_DB },
    regions: view.regions.map((found) => ({ ...regionFrom(found.region), assetId: found.assetId })),
    inOnedrive: view.inOnedrive,
  };
}

/** An overlay as the interface uses it, the defaults filled in. */
export function overlayFrom(clip: TracksView["overlays"][number]): OverlayClip {
  return {
    ...clip,
    x: clip.x ?? 0.5,
    y: clip.y ?? 0.5,
    width: clip.width ?? 1,
    opacity: clip.opacity ?? 1,
    aspect: clip.aspect ?? 1,
  };
}

export function tracksFrom(view: TracksView): Tracks {
  return {
    assetId: view.assetId,
    revision: view.revision,
    music: view.music.map(musicFrom),
    overlays: view.overlays.map(overlayFrom),
    ducking: { ...view.ducking, depthDb: view.ducking.depthDb ?? DEFAULT_DEPTH_DB },
    regions: view.regions.map(regionFrom),
    waitingForAnalysis: view.waitingForAnalysis,
    inOnedrive: view.inOnedrive,
  };
}
