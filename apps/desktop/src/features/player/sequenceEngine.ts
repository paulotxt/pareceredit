/**
 * The player of the sequence (ADR 0025, item 12, with the three adjustments
 * of the note on its proof): two `<video>` elements take turns. One plays
 * the clip on screen; the other waits, paused, on the first frame of the
 * next clip. When the playing one presents the last frame of its clip, it
 * pauses, and once that frame has been on screen for its own duration the
 * one that waits appears and plays. The element that went off is parked on
 * the clip after next only after the new one presented two frames: two
 * seeks at once made the decoder drop frames. The cuts inside a clip are
 * jumped over on its own element, as the player of one video does.
 *
 * With stages (ADR 0027, item 3), each element is part of a stage with the
 * layers of its clip: the whole stage fades in and out with it, and an
 * element counts as parked only once its stage is ready too.
 *
 * Plain DOM code, driven by the frame callbacks: nothing of it goes through
 * React.
 */

import { playMedia, reportMediaError } from "@/lib/backend";
import { toSequence, toSource, type Sequence } from "@/features/timeline/sequence";

import { skipTarget } from "./Player";
import {
  entrySeconds,
  handoverDue,
  isLastFrame,
  seekSeconds,
  type PlayClip,
} from "./sequencePlayback";

/** What the engine tells the page. */
export interface EngineListener {
  /**
   * A frame of a clip was shown, or the playhead was moved: the sequence
   * instant, and, for a frame that plays, when it is expected on screen
   * (`expectedDisplayTime`, the clock of `performance.now()`).
   */
  time: (us: number, clip: PlayClip | null, mediaTime: number, displayTime?: number) => void;
  playing: (playing: boolean) => void;
  /** Every frame either element presents, for the probe of S13-A1. */
  presented?: (
    element: number,
    clip: number,
    mediaTime: number,
    displayTime: number,
    callbackTime?: number,
    /** `presentationTime` and `presentedFrames` of the frame, for the probes. */
    presentation?: { time: number; frames: number },
  ) => void;
}

export type Element = 0 | 1;
const other = (element: Element): Element => (element === 0 ? 1 : 0);

/** The stages around the two elements (ADR 0027, item 3). */
export interface EngineStages {
  /** What fades in and out with each element. */
  containers: [HTMLElement, HTMLElement];
  /**
   * Gets the layers of the stage of `element` ready for `clip`, its picture
   * parked at `seconds`. Resolved when they are, or when they cannot be.
   */
  prepare: (element: Element, clip: PlayClip, seconds: number) => Promise<void>;
}

/** Waits for one of `events` on `element`; true when it was the first. */
function next(element: HTMLMediaElement, ...events: string[]): Promise<boolean> {
  return new Promise((resolve) => {
    const done = (event: Event): void => {
      for (const name of events) element.removeEventListener(name, done);
      resolve(event.type === events[0]);
    };
    for (const name of events) element.addEventListener(name, done);
  });
}

export class SequenceEngine {
  private readonly elements: [HTMLVideoElement, HTMLVideoElement];
  private readonly listener: EngineListener;
  /** False only for the control of the probe: nothing waits ready. */
  private readonly standby: boolean;
  private readonly stages: EngineStages | undefined;
  private sequence: Sequence = { clips: [], durationUs: 0, videos: new Map() };
  private list: PlayClip[] = [];
  private active: Element = 0;
  /** The clip of the active element. */
  private index = -1;
  /** The clip each element holds, and whether it is parked on it. */
  private readonly holds: [number, number] = [-1, -1];
  private readonly ready: [boolean, boolean] = [false, false];
  /** Bumped by each load of an element: a load overtaken by another stops. */
  private readonly loads: [number, number] = [0, 0];
  /** Bumped by each seek: the frame callbacks and handovers of before stop. */
  private run = 0;
  private playing = false;
  private atUs = 0;
  /** The last seek, done when its element is parked. */
  private settled: Promise<void> = Promise.resolve();
  private readonly unwatch: (() => void)[] = [];

  constructor(
    elements: [HTMLVideoElement, HTMLVideoElement],
    listener: EngineListener,
    standby = true,
    /** Where the playhead starts, once the sequence is given. */
    startUs = 0,
    stages?: EngineStages,
  ) {
    this.atUs = startUs;
    this.elements = elements;
    this.listener = listener;
    this.standby = standby;
    this.stages = stages;
    for (const [number, element] of elements.entries()) {
      const onError = (): void => reportMediaError(element);
      element.addEventListener("error", onError);
      this.unwatch.push(() => element.removeEventListener("error", onError));
      if (listener.presented !== undefined) {
        // Every frame the element presents, with the clip it holds then.
        let handle = 0;
        const onFrame = (now: number, metadata: VideoFrameCallbackMetadata): void => {
          listener.presented?.(
            number,
            this.holds[number as Element],
            metadata.mediaTime,
            metadata.expectedDisplayTime,
            now,
            { time: metadata.presentationTime, frames: metadata.presentedFrames },
          );
          handle = element.requestVideoFrameCallback(onFrame);
        };
        handle = element.requestVideoFrameCallback(onFrame);
        this.unwatch.push(() => element.cancelVideoFrameCallback(handle));
      }
    }
    this.show(0);
  }

  destroy(): void {
    this.run += 1;
    for (const element of this.elements) element.pause();
    for (const stop of this.unwatch) stop();
  }

  /** The sequence changed: the playhead stays where it was, paused. */
  setSequence(sequence: Sequence, list: PlayClip[]): void {
    this.sequence = sequence;
    this.list = list;
    this.holds[0] = -1;
    this.holds[1] = -1;
    this.ready[0] = false;
    this.ready[1] = false;
    void this.seek(Math.min(this.atUs, Math.max(0, sequence.durationUs - 1)));
  }

  /**
   * The layers of the clips changed (an edit of a video, a new preview):
   * each stage gets ready again for the clip it holds, without pausing.
   */
  refresh(): void {
    if (this.stages === undefined) return;
    for (const element of [0, 1] as const) {
      const clip = this.list[this.holds[element]];
      if (clip === undefined) continue;
      void this.stages.prepare(element, clip, this.elements[element].currentTime);
    }
  }

  /** The element on screen. */
  activeElement(): Element {
    return this.active;
  }

  /** The clip on screen. */
  current(): PlayClip | null {
    return this.list[this.index] ?? null;
  }

  isPlaying(): boolean {
    return this.playing;
  }

  private show(element: Element): void {
    const shown = this.stages?.containers ?? this.elements;
    shown[element].style.opacity = "1";
    shown[other(element)].style.opacity = "0";
  }

  private setPlaying(playing: boolean): void {
    if (this.playing === playing) return;
    this.playing = playing;
    this.listener.playing(playing);
  }

  /** Puts `element` on clip `clip` at `seconds`; false when overtaken or impossible. */
  private async load(element: Element, clip: PlayClip, seconds: number): Promise<boolean> {
    const video = this.elements[element];
    this.loads[element] += 1;
    const load = this.loads[element];
    this.holds[element] = clip.index;
    this.ready[element] = false;
    if (clip.url === null) return false;
    if (video.getAttribute("src") !== clip.url) {
      video.src = clip.url;
      if (!(await next(video, "loadeddata", "error"))) return false;
      if (load !== this.loads[element]) return false;
    }
    if (Math.abs(video.currentTime - seconds) > 1e-6 || video.seeking) {
      video.currentTime = seconds;
      await next(video, "seeked", "error");
      if (load !== this.loads[element]) return false;
    }
    if (this.stages !== undefined) {
      await this.stages.prepare(element, clip, seconds);
      if (load !== this.loads[element]) return false;
    }
    this.ready[element] = true;
    return true;
  }

  /** Moves the playhead to a sequence instant, paused. */
  seek(us: number): Promise<void> {
    this.settled = this.seekNow(us);
    return this.settled;
  }

  private async seekNow(us: number): Promise<void> {
    this.run += 1;
    const run = this.run;
    this.setPlaying(false);
    for (const element of this.elements) element.pause();
    const at = Math.min(Math.max(0, us), Math.max(0, this.sequence.durationUs - 1));
    const point = toSource(this.sequence, at);
    const clip = point === null ? undefined : this.list[point.index];
    this.atUs = at;
    if (point === null || clip === undefined) {
      this.index = -1;
      this.listener.time(at, null, 0);
      return;
    }
    this.index = clip.index;
    // The element already holding the clip, if one does, saves a load.
    if (this.holds[other(this.active)] === clip.index && this.holds[this.active] !== clip.index) {
      this.active = other(this.active);
    }
    this.show(this.active);
    const seconds = seekSeconds(clip, point.sourceUs);
    this.listener.time(at, clip, seconds);
    const loaded = await this.load(this.active, clip, seconds);
    if (!loaded || run !== this.run) return;
    const after = this.list[clip.index + 1];
    if (this.standby && after !== undefined) {
      void this.load(other(this.active), after, entrySeconds(after));
    }
  }

  /** Plays from the playhead, once the last seek is done. */
  play(): void {
    const run = this.run;
    void this.settled.then(() => {
      if (run === this.run) this.playNow();
    });
  }

  private playNow(): void {
    const clip = this.list[this.index];
    if (clip === undefined) return;
    const video = this.elements[this.active];
    // At the end of the sequence, play starts it again.
    if (
      this.index === this.list.length - 1 &&
      isLastFrame(clip, video.currentTime) &&
      this.atUs >= this.sequence.durationUs - 1_000_000 / clip.fps
    ) {
      void this.seek(0).then(() => this.play());
      return;
    }
    if (!this.ready[this.active]) return;
    const run = this.run;
    this.setPlaying(true);
    this.watch(this.active, run);
    playMedia(video);
  }

  pause(): void {
    this.setPlaying(false);
    for (const element of this.elements) element.pause();
  }

  toggle(): void {
    if (this.playing) this.pause();
    else this.play();
  }

  /** Follows the frames of the active element while it plays. */
  private watch(element: Element, run: number): void {
    const video = this.elements[element];
    const onFrame = (now: number, metadata: VideoFrameCallbackMetadata): void => {
      if (run !== this.run || element !== this.active || !this.playing) return;
      const clip = this.list[this.index];
      if (clip === undefined) return;
      const sourceUs = Math.round(metadata.mediaTime * 1_000_000);
      const at = toSequence(this.sequence, clip.index, sourceUs);
      if (at !== null) this.atUs = at;
      // The frame of a jump says it was expected before its own callback,
      // and before the frame before it: it is on screen from the callback
      // at the earliest (ADR 0027, item 13).
      this.listener.time(
        this.atUs,
        clip,
        metadata.mediaTime,
        Math.max(metadata.expectedDisplayTime, now),
      );
      if (isLastFrame(clip, metadata.mediaTime)) {
        this.handover(clip, metadata.expectedDisplayTime, run);
        return;
      }
      const target = skipTarget(clip.skips, metadata.mediaTime, clip.fps);
      if (target !== null) video.currentTime = target;
      video.requestVideoFrameCallback(onFrame);
    };
    video.requestVideoFrameCallback(onFrame);
  }

  /** The last frame of `clip` is on screen: the next clip takes over. */
  private handover(clip: PlayClip, displayedAt: number, run: number): void {
    const leaving = this.active;
    this.elements[leaving].pause();
    const after = this.list[clip.index + 1];
    if (after === undefined) {
      this.setPlaying(false);
      return;
    }
    const coming = other(leaving);
    const go = (): void => {
      if (run !== this.run || !this.playing) return;
      this.show(coming);
      playMedia(this.elements[coming]);
      this.elements[leaving].pause();
      this.active = coming;
      this.index = after.index;
      this.watch(coming, run);
      // The element that went off waits on the clip after next, once the
      // new one presented two frames.
      const later = this.list[after.index + 1];
      if (this.standby && later !== undefined) {
        let frames = 0;
        const settle = (): void => {
          if (run !== this.run) return;
          frames += 1;
          if (frames >= 2) void this.load(leaving, later, entrySeconds(later));
          else this.elements[coming].requestVideoFrameCallback(settle);
        };
        this.elements[coming].requestVideoFrameCallback(settle);
      }
    };
    if (this.holds[coming] === after.index && this.ready[coming]) {
      const due = handoverDue(displayedAt, clip.fps);
      const wait = (now: number): void => {
        if (now >= due) go();
        else requestAnimationFrame(wait);
      };
      requestAnimationFrame(wait);
      return;
    }
    // Nothing waits ready (a seek just before the end, or the control of
    // the probe): the next clip loads now, and playback goes on after it.
    void this.load(coming, after, entrySeconds(after)).then((loaded) => {
      if (loaded) go();
      else if (run === this.run) this.setPlaying(false);
    });
  }
}
