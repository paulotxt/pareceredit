/**
 * The treated voice played beside the picture of a proxy, shared by the
 * player of one video and the stages of the sequence (ADR 0027, item 6).
 * The voice starts, stops and seeks with the picture, and plays slightly
 * faster or slower when it drifts: no seek while playing, so nothing is
 * heard.
 */

/**
 * Drift of the treated voice from the picture, in seconds, under which it is
 * left alone. Above it the voice plays slightly faster or slower until it
 * is back: no seek, so nothing is heard. The voice starts about 50 ms late
 * (the start-up of the audio element) and catches up in about a second.
 */
export const VOICE_DRIFT_SECONDS = 0.015;

/** Drift beyond which the voice is put back by a seek, in seconds. */
export const VOICE_RESYNC_SECONDS = 0.25;

/** Largest change of the voice's speed while it catches up. */
const MAX_RATE_CHANGE = 0.05;

/** Frames averaged to judge the drift: one reading jitters by a frame. */
const DRIFT_WINDOW = 10;

/**
 * Speed of the voice that brings back a `drift` (voice minus picture, in
 * seconds) of the average of the last frames, or `null` when only a seek
 * will do.
 */
export function catchUpRate(drift: number, driftSeconds = VOICE_DRIFT_SECONDS): number | null {
  if (Math.abs(drift) > VOICE_RESYNC_SECONDS) return null;
  if (Math.abs(drift) <= driftSeconds) return 1;
  return 1 - Math.min(MAX_RATE_CHANGE, Math.max(-MAX_RATE_CHANGE, drift * 2));
}

/** How the voice follows the picture. */
export interface FollowOptions {
  /**
   * What the voice is kept on: the `currentTime` of the picture (the player
   * of one video), or the `mediaTime` of the frame it presents (the stages
   * of the sequence: what S14-A4 measures).
   */
  aim: "currentTime" | "mediaTime";
  /**
   * How far ahead of the picture the voice starts, to make up for the time
   * the audio element takes to start.
   */
  leadSeconds: number;
  /** How far ahead the voice lands when the picture seeks while it plays (a jump over a cut). */
  seekLeadSeconds: number;
  /** Drift left alone, in seconds. */
  driftSeconds: number;
}

/** The values of the player of one video: those of before Sprint 14. */
export const PLAYER_FOLLOW: FollowOptions = {
  aim: "currentTime",
  leadSeconds: 0,
  seekLeadSeconds: 0,
  driftSeconds: VOICE_DRIFT_SECONDS,
};

/**
 * The values of the stages of the sequence (ADR 0027, item 6), measured in
 * the WebView2 of the app (S14-A4 probe), where the proof in Chromium had
 * found a start of 34 to 47 ms:
 * - a start costs 25 ms, so the voice starts 25 ms ahead;
 * - a seek while playing costs 25 ms too, but the frame the picture lands
 *   on after a jump is shown early and stays up for two frames: 25 ms ahead
 *   left the voice 37 to 42 ms ahead on it, so the voice lands 12 ms ahead;
 * - every change of speed cost about 20 ms of the time of the element for
 *   a few frames, so a drift under 25 ms is left alone.
 */
export const STAGE_FOLLOW: FollowOptions = {
  aim: "mediaTime",
  leadSeconds: 0.025,
  seekLeadSeconds: 0.012,
  driftSeconds: 0.025,
};

/**
 * Makes `sound` follow `picture` until the returned function is called. A
 * sound element without a source is left alone.
 */
export function followVoice(
  picture: HTMLVideoElement,
  sound: HTMLAudioElement,
  options: FollowOptions,
): () => void {
  const drifts: number[] = [];
  const hasVoice = (): boolean => sound.getAttribute("src") !== null;
  const align = (): void => {
    drifts.length = 0;
    if (!hasVoice()) return;
    sound.playbackRate = picture.playbackRate;
    // A seek while playing (a jump over a cut) lands ahead, as a start does.
    const playing = !picture.paused && !sound.paused;
    sound.currentTime = picture.currentTime + (playing ? options.seekLeadSeconds : 0);
  };
  const start = (): void => {
    if (!hasVoice()) return;
    drifts.length = 0;
    sound.playbackRate = picture.playbackRate;
    sound.currentTime = picture.currentTime + options.leadSeconds;
    void sound.play().catch(() => {
      // Refused (no gesture yet): the next play of the video retries.
    });
  };
  const stop = (): void => {
    sound.pause();
    align();
  };
  let handle = 0;
  const check = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
    if (hasVoice() && !picture.paused && !picture.seeking && !sound.seeking) {
      if (sound.paused) start();
      else {
        // Both read now: the time of the frame lags `currentTime`.
        const aim = options.aim === "mediaTime" ? metadata.mediaTime : picture.currentTime;
        drifts.push(sound.currentTime - aim);
        if (drifts.length > DRIFT_WINDOW) drifts.shift();
        const drift = drifts.reduce((sum, value) => sum + value, 0) / drifts.length;
        const rate = drifts.length < DRIFT_WINDOW ? 1 : catchUpRate(drift, options.driftSeconds);
        if (rate === null) {
          // Put back by a seek, as `align` does, on what the voice follows.
          drifts.length = 0;
          sound.playbackRate = picture.playbackRate;
          sound.currentTime = aim;
        } else sound.playbackRate = rate * picture.playbackRate;
      }
    }
    handle = picture.requestVideoFrameCallback(check);
  };
  picture.addEventListener("play", start);
  picture.addEventListener("pause", stop);
  picture.addEventListener("seeking", align);
  picture.addEventListener("ratechange", align);
  handle = picture.requestVideoFrameCallback(check);
  // A voice that arrives while playing joins in.
  if (picture.paused) align();
  else start();
  return () => {
    picture.cancelVideoFrameCallback(handle);
    picture.removeEventListener("play", start);
    picture.removeEventListener("pause", stop);
    picture.removeEventListener("seeking", align);
    picture.removeEventListener("ratechange", align);
    sound.pause();
  };
}
