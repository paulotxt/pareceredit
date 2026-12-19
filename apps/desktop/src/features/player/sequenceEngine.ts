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
  frameSeconds,
  handoverDue,
  isLastFrame,
  seekSeconds,
  type PlayClip,
} from "./sequencePlayback";
import { pictureWeights, windowFrame, type EntryWindow } from "./transitionPlayback";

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
    /** A cut frame presented under the still of a jump: nobody sees it (ADR 0031, item 19). */
    covered?: boolean,
  ) => void;
  /**
   * The still over the jump of a cut went away (ADR 0031, item 19): the
   * frame at `mediaTime` can be seen from `time`, the first animation frame
   * after it, for the probes.
   */
  revealed?: (element: number, clip: number, mediaTime: number, time: number) => void;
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
  /** Shows the picture of `element` as a still image, or its video again (ADR 0030, item 12). */
  still?: (element: Element, still: boolean) => void;
  /**
   * Covers the video of `element` with a still of its frame while it plays
   * on under it, or uncovers it; whether it did (ADR 0031, item 19).
   */
  cover?: (element: Element, cover: boolean) => boolean;
}

/** A stage covered over the jump of a cut (ADR 0031, item 19). */
interface Covering {
  element: Element;
  /** Where the element jumps to, in seconds of its video. */
  target: number;
  fps: number;
  /** The frame the element got to once presented after the jump. */
  mediaTime: number | null;
}

/** A sequence instant inside the window of a transition. */
interface InWindow {
  leaving: PlayClip;
  coming: PlayClip;
  window: EntryWindow;
  /** The frame of the window, from 0. */
  k: number;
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
  /** The stages show weights of a transition instead of one on, one off. */
  private mixed = false;
  /** The clip leaving that plays on through its handle after the cut. */
  private tailing: { element: Element; coming: number } | null = null;
  /**
   * The stage covered over the jump of a cut (ADR 0031, item 19): where it
   * jumps to, and the frame it got to once presented.
   */
  private covering: Covering | null = null;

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
            this.underStill(number as Element, metadata.mediaTime),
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
    if (this.mixed) {
      this.stages?.still?.(0, false);
      this.stages?.still?.(1, false);
    }
    this.mixed = false;
  }

  /**
   * The transition `atUs` is in, given the clip on screen: after the cut of
   * its own entry, or before the cut of the next clip's entry.
   */
  private windowAt(atUs: number): InWindow | null {
    const current = this.list[this.index];
    if (current === undefined) return null;
    const previous = this.list[this.index - 1];
    if (current.entry !== null && previous !== undefined) {
      const k = windowFrame(current.entry, current.atUs, atUs);
      if (k !== null && k >= current.entry.before) {
        return { leaving: previous, coming: current, window: current.entry, k };
      }
    }
    const next = this.list[this.index + 1];
    if (next?.entry !== null && next?.entry !== undefined) {
      const k = windowFrame(next.entry, next.atUs, atUs);
      if (k !== null && k < next.entry.before) {
        return { leaving: current, coming: next, window: next.entry, k };
      }
    }
    return null;
  }

  /** The element that holds the other clip of the window, parked or playing on it. */
  private partnerOf(found: InWindow): Element | null {
    const before = found.k < found.window.before;
    const partner = other(this.active);
    const clip = before ? found.coming : found.leaving;
    return this.holds[partner] === clip.index && this.ready[partner] ? partner : null;
  }

  /**
   * Shows each stage by its weight in the picture at the sequence instant
   * `atUs` (ADR 0030, items 9a and 12), and ends the hold of the clip that
   * left once the window is over. The sound is not mixed: each voice plays
   * at its own level, the one of the clip on the clock (item 12).
   */
  private mix(atUs: number): void {
    const found = this.windowAt(atUs);
    if (this.tailing !== null && (found === null || found.coming.index !== this.tailing.coming)) {
      this.endTail();
    }
    if (found === null) {
      if (this.mixed) this.show(this.active);
      return;
    }
    const shown = this.stages?.containers ?? this.elements;
    const before = found.k < found.window.before;
    const partner = this.partnerOf(found);
    const leaving: Element = before ? this.active : other(this.active);
    const coming = other(leaving);
    const picture = pictureWeights(found.window, found.k);
    this.mixed = true;
    if (found.window.kind === "black") {
      shown[leaving].style.opacity = String(picture.leaving);
      shown[coming].style.opacity = String(picture.coming);
    } else if (partner === null) {
      // The other clip is not there (yet): the one on screen alone.
      shown[this.active].style.opacity = "1";
      shown[other(this.active)].style.opacity = "0";
    } else {
      // The upper stage (the second) takes its own weight over the lower
      // one, whole: the two add up to the mix of the export.
      this.stages?.still?.(partner, true);
      shown[leaving].style.opacity = String(leaving === 1 ? picture.leaving : 1);
      shown[coming].style.opacity = String(coming === 1 ? picture.coming : 1);
    }
  }

  /** The handle of the clip that left is over: its element waits on the clip after next. */
  private endTail(): void {
    const tail = this.tailing;
    if (tail === null) return;
    this.tailing = null;
    this.elements[tail.element].pause();
    const later = this.list[this.index + 1];
    if (this.standby && later !== undefined && this.holds[tail.element] !== later.index) {
      void this.load(tail.element, later, entrySeconds(later));
    }
  }

  /**
   * Leaves `element` still on the last frame of its clip until the window
   * into clip `coming` is over. Both sides of a dissolve are still in the
   * preview (ADR 0030, item 12): with two videos decoding together, the
   * jumps over the cuts of the clip coming in landed a frame early and its
   * voice drifted by 40 ms (the second run of the proof); a seek of the
   * clip leaving to its handle on the cut made the passage a refresh late
   * (the third).
   */
  private holdTail(element: Element, coming: number): void {
    this.tailing = { element, coming };
    this.elements[element].pause();
  }

  /**
   * Where the other clip of the window shows while it is on frame `k`: the
   * entry of the clip coming in, before the cut, and the last frame of the
   * clip leaving, after it; both still (ADR 0030, item 12).
   */
  private partnerSeconds(found: InWindow): { clip: PlayClip; seconds: number } {
    if (found.k < found.window.before) {
      return { clip: found.coming, seconds: entrySeconds(found.coming) };
    }
    const clip = found.leaving;
    return { clip, seconds: frameSeconds(clip, clip.lastFrame) };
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
    this.uncover();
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
    this.tailing = null;
    // Inside a dissolve, the other element shows the other clip of it
    // (ADR 0030, item 11); elsewhere it waits on the next clip.
    const found = this.windowAt(at);
    if (found !== null && found.window.kind === "dissolve") {
      const partner = this.partnerSeconds(found);
      const parked = await this.load(other(this.active), partner.clip, partner.seconds);
      if (!parked || run !== this.run) return;
      this.mix(at);
      return;
    }
    this.mix(at);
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
    // Inside the second half of a dissolve, the clip that left holds its
    // last frame until the window is over.
    const found = this.windowAt(this.atUs);
    if (found !== null && found.window.kind === "dissolve" && found.k >= found.window.before) {
      const partner = this.partnerOf(found);
      if (partner !== null) this.tailing = { element: partner, coming: found.coming.index };
    }
  }

  pause(): void {
    this.uncover();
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
      const covering = this.covering;
      if (covering?.element === element) {
        // A cut frame the element still presents under the still before the
        // jump: it is not of the sequence, and nobody sees it.
        if (this.underStill(element, metadata.mediaTime)) {
          video.requestVideoFrameCallback(onFrame);
          return;
        }
        covering.mediaTime ??= metadata.mediaTime;
      }
      const sourceUs = Math.round(metadata.mediaTime * 1_000_000);
      const at = toSequence(this.sequence, clip.index, sourceUs);
      if (at !== null) this.atUs = at;
      this.mix(this.atUs);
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
      if (target !== null) {
        // The last frame before the cut stays on screen, as a still, for its
        // own duration, while the element jumps under it once that frame is
        // on screen (ADR 0031, item 19, the second approach).
        if (this.covering === null && this.stages?.cover?.(element, true) === true) {
          this.jumpUnderStill(element, clip, target, metadata.expectedDisplayTime, run);
        } else {
          video.currentTime = target;
        }
      }
      video.requestVideoFrameCallback(onFrame);
    };
    video.requestVideoFrameCallback(onFrame);
  }

  /** The last frame of `clip` is on screen: the next clip takes over. */
  /**
   * The jump of a cut under the still of the frame before it (ADR 0031, item
   * 19, the second approach). The seek waits for the first animation frame
   * from the instant that frame is on screen: a seek takes about two
   * refreshes, so the frame after the cut is presented in its own place in
   * the cadence, and so are the ones after it (a seek in the callback put
   * them a refresh early, the first approach). The still goes at the first
   * animation frame once that frame was on screen for its own duration
   * (`handoverDue`, as a passage waits) and the frame after the cut was
   * presented under it.
   */
  private jumpUnderStill(
    element: Element,
    clip: PlayClip,
    target: number,
    shownAt: number,
    run: number,
  ): void {
    const covering: Covering = { element, target, fps: clip.fps, mediaTime: null };
    this.covering = covering;
    const due = handoverDue(shownAt, clip.fps);
    let seeked = false;
    const step = (now: number): void => {
      if (run !== this.run || this.covering !== covering) return;
      if (!seeked && now >= shownAt - 2) {
        seeked = true;
        this.elements[element].currentTime = target;
      }
      const mediaTime = covering.mediaTime;
      if (mediaTime === null || now < due) {
        requestAnimationFrame(step);
        return;
      }
      this.covering = null;
      this.stages?.cover?.(element, false);
      requestAnimationFrame((time) =>
        this.listener.revealed?.(element, clip.index, mediaTime, time),
      );
    };
    requestAnimationFrame(step);
  }

  /** Whether `element` presents, under the still of a jump, a frame before where it jumps to. */
  private underStill(element: Element, mediaTime: number): boolean {
    const covering = this.covering;
    return (
      covering?.element === element &&
      covering.mediaTime === null &&
      mediaTime < covering.target - 0.5 / covering.fps
    );
  }

  /** Takes the still of a jump away at once (a seek or a pause). */
  private uncover(): void {
    const covering = this.covering;
    this.covering = null;
    if (covering !== null) this.stages?.cover?.(covering.element, false);
  }

  private handover(clip: PlayClip, displayedAt: number, run: number): void {
    const leaving = this.active;
    const after = this.list[clip.index + 1];
    const coming = other(leaving);
    const dissolves = after?.entry?.kind === "dissolve";
    this.elements[leaving].pause();
    if (after === undefined) {
      this.setPlaying(false);
      return;
    }
    const go = (): void => {
      if (run !== this.run || !this.playing) return;
      this.active = coming;
      this.index = after.index;
      this.show(coming);
      // The first frame after the cut of a transition has its weight at once.
      if (after.entry !== null) this.mix(after.atUs);
      playMedia(this.elements[coming]);
      this.watch(coming, run);
      if (dissolves) {
        // It holds its last frame under the clip coming in, and waits on
        // the clip after next once the window is over.
        this.holdTail(leaving, after.index);
        return;
      }
      this.elements[leaving].pause();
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
