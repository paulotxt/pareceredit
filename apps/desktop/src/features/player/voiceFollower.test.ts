import { describe, expect, it } from "vitest";

import { followVoice, PLAYER_FOLLOW, STAGE_FOLLOW } from "./voiceFollower";

/** Just what `followVoice` uses of a media element. */
class FakeMedia extends EventTarget {
  currentTime = 0;
  playbackRate = 1;
  paused = true;
  seeking = false;
  private source: string | null = "voice.wav";

  getAttribute(name: string): string | null {
    return name === "src" ? this.source : null;
  }

  play(): Promise<void> {
    this.paused = false;
    return Promise.resolve();
  }

  pause(): void {
    this.paused = true;
  }

  requestVideoFrameCallback(): number {
    return 1;
  }

  cancelVideoFrameCallback(): void {}
}

function follow(options: typeof STAGE_FOLLOW) {
  const picture = new FakeMedia();
  const sound = new FakeMedia();
  followVoice(
    picture as unknown as HTMLVideoElement,
    sound as unknown as HTMLAudioElement,
    options,
  );
  return { picture, sound };
}

describe("the voice of a stage", () => {
  it("starts ahead of the picture by the lead", () => {
    const { picture, sound } = follow(STAGE_FOLLOW);
    picture.currentTime = 2;
    picture.paused = false;
    picture.dispatchEvent(new Event("play"));
    expect(sound.currentTime).toBeCloseTo(2 + STAGE_FOLLOW.leadSeconds, 9);
    expect(sound.paused).toBe(false);
  });

  it("lands ahead by the lead when the picture jumps over a cut while playing", () => {
    const { picture, sound } = follow(STAGE_FOLLOW);
    picture.paused = false;
    picture.dispatchEvent(new Event("play"));
    picture.currentTime = 5.3;
    picture.dispatchEvent(new Event("seeking"));
    expect(sound.currentTime).toBeCloseTo(5.3 + STAGE_FOLLOW.seekLeadSeconds, 9);
  });

  it("lands on the picture when it is moved while paused", () => {
    const { picture, sound } = follow(STAGE_FOLLOW);
    picture.currentTime = 7;
    picture.dispatchEvent(new Event("seeking"));
    expect(sound.currentTime).toBe(7);
  });
});

describe("the voice of the player of one video", () => {
  it("keeps the values of before Sprint 14: no lead, at a start or a jump", () => {
    const { picture, sound } = follow(PLAYER_FOLLOW);
    picture.currentTime = 1;
    picture.paused = false;
    picture.dispatchEvent(new Event("play"));
    expect(sound.currentTime).toBe(1);
    picture.currentTime = 4;
    picture.dispatchEvent(new Event("seeking"));
    expect(sound.currentTime).toBe(4);
  });
});
