/**
 * Plays only the kept pieces of one media file, jumping over the cuts
 * (docs/adr/0004-previa-com-pulos.md).
 *
 * Two <video> elements share the same source. While one plays a piece, the
 * other waits paused on the first frame of the next one. When the playing
 * element presents the last frame of its piece it is paused, so no cut content
 * is ever displayed. One frame later the waiting element, which already holds
 * its first frame decoded, is made visible and starts playing.
 */

/** A kept piece of the source, in seconds of source time. */
export interface Segment {
  start: number;
  end: number;
}

/** What happened at one jump between two pieces. */
export interface Jump {
  /**
   * How late playback resumed, in frames. Measured from the last frame of a
   * piece to the second frame of the next one, minus the ideal two frames.
   */
  delayFrames: number;
  /** Source time of the second frame of the next piece as presented, in seconds. */
  resumedTime: number;
}

export interface CutPlayerOptions {
  frameRate: number;
  /** Master volume from 0 to 1. */
  volume: number;
  onJump?: (jump: Jump) => void;
}

/** Duration of the audio fade at each jump, in seconds. */
const FADE_SECONDS = 0.005;

/** Seek target for a frame: its middle, so rounding cannot land on the frame before. */
export function seekTarget(frameStart: number, frameRate: number): number {
  return frameStart + 0.5 / frameRate;
}

/** True when a presented frame is the last one of a piece that ends at `segmentEnd`. */
export function isLastFrame(mediaTime: number, segmentEnd: number, frameRate: number): boolean {
  return mediaTime >= segmentEnd - 1.5 / frameRate;
}

function once(target: EventTarget, type: string): Promise<void> {
  return new Promise((resolve) => target.addEventListener(type, () => resolve(), { once: true }));
}

async function seek(video: HTMLVideoElement, time: number): Promise<void> {
  const seeked = once(video, "seeked");
  video.currentTime = time;
  await seeked;
}

interface Channel {
  video: HTMLVideoElement;
  gain: GainNode;
}

export class CutPlayer {
  private readonly channels: [Channel, Channel];
  private readonly audio: AudioContext;
  private readonly options: CutPlayerOptions;
  private stopped = false;

  constructor(
    videos: [HTMLVideoElement, HTMLVideoElement],
    source: string,
    options: CutPlayerOptions,
  ) {
    this.options = options;
    this.audio = new AudioContext();
    const master = this.audio.createGain();
    master.gain.value = options.volume;
    master.connect(this.audio.destination);

    const channel = (video: HTMLVideoElement): Channel => {
      // Required for Web Audio to receive samples from the stream protocol.
      video.crossOrigin = "anonymous";
      video.preload = "auto";
      video.src = source;
      const gain = this.audio.createGain();
      gain.gain.value = 0;
      this.audio.createMediaElementSource(video).connect(gain).connect(master);
      return { video, gain };
    };
    this.channels = [channel(videos[0]), channel(videos[1])];
  }

  /** Plays the pieces in order. Resolves when the last one ends or `stop` is called. */
  async play(segments: Segment[]): Promise<void> {
    const { frameRate } = this.options;
    const first = segments[0];
    if (first === undefined) return;

    await Promise.all(
      this.channels.map(({ video }) =>
        video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA ? null : once(video, "loadeddata"),
      ),
    );
    await this.audio.resume();

    let active = 0;
    const prepare = (channel: number, index: number): Promise<void> => {
      const segment = segments[index];
      if (segment === undefined) return Promise.resolve();
      return seek(this.channels[channel as 0 | 1].video, seekTarget(segment.start, frameRate));
    };
    let standbyReady = prepare(1, 1);
    await prepare(0, 0);

    this.show(active);
    this.fade(this.channels[active as 0 | 1].gain, 1);
    await this.channels[active as 0 | 1].video.play();

    for (let index = 0; index < segments.length && !this.stopped; index += 1) {
      const segment = segments[index];
      if (segment === undefined) break;
      const current = this.channels[active as 0 | 1];

      const lastFrame = await this.waitForLastFrame(current.video, segment.end);
      // Hold on the last frame: nothing after the cut may be shown.
      current.video.pause();
      this.fade(current.gain, 0);
      if (index + 1 >= segments.length || this.stopped) break;

      await standbyReady;
      const next = active === 0 ? 1 : 0;
      const incoming = this.channels[next];
      // The last frame stays up for its own duration, then the picture
      // switches to the first frame of the next piece, already decoded.
      await this.animationFrameAt(lastFrame.expectedDisplayTime + 1000 / frameRate);
      this.show(next);
      this.fade(incoming.gain, 1);
      const secondFrame = this.nextFrame(incoming.video);
      void incoming.video.play();
      const resumed = await secondFrame;
      const elapsedFrames =
        ((resumed.expectedDisplayTime - lastFrame.expectedDisplayTime) / 1000) * frameRate;
      this.options.onJump?.({ delayFrames: elapsedFrames - 2, resumedTime: resumed.mediaTime });
      standbyReady = prepare(active, index + 2);
      active = next;
    }
  }

  stop(): void {
    this.stopped = true;
    for (const { video } of this.channels) video.pause();
    void this.audio.close();
  }

  private show(channel: number): void {
    this.channels.forEach(({ video }, index) => {
      video.style.opacity = index === channel ? "1" : "0";
    });
  }

  private fade(gain: GainNode, value: number): void {
    const now = this.audio.currentTime;
    gain.gain.cancelScheduledValues(now);
    gain.gain.setValueAtTime(gain.gain.value, now);
    gain.gain.linearRampToValueAtTime(value, now + FADE_SECONDS);
  }

  /** Resolves in the animation frame that will be displayed at `time` or right after it. */
  private animationFrameAt(time: number): Promise<void> {
    return new Promise((resolve) => {
      const check = (now: number): void => {
        // Half a 60 Hz refresh of tolerance, so a frame due now is not skipped.
        if (this.stopped || now >= time - 8) resolve();
        else requestAnimationFrame(check);
      };
      requestAnimationFrame(check);
    });
  }

  private nextFrame(video: HTMLVideoElement): Promise<VideoFrameCallbackMetadata> {
    return new Promise((resolve) => {
      video.requestVideoFrameCallback((_now, metadata) => resolve(metadata));
    });
  }

  private async waitForLastFrame(
    video: HTMLVideoElement,
    segmentEnd: number,
  ): Promise<VideoFrameCallbackMetadata> {
    for (;;) {
      const metadata = await this.nextFrame(video);
      if (this.stopped || isLastFrame(metadata.mediaTime, segmentEnd, this.options.frameRate)) {
        return metadata;
      }
    }
  }
}
