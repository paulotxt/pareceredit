import { readFileSync, writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

import { openWithTreatedVoice } from "./treated-voice";

const PT = JSON.parse(
  readFileSync(new URL("../src/i18n/locales/pt-BR.json", import.meta.url), "utf8"),
) as {
  player: { play: string };
  tools: { audio: string };
  audio: { before: string; after: string; meter: { label: string } };
};

const SECONDS = 6;

interface Sample {
  at: number;
  video: number;
  voice: number;
  videoPaused: boolean;
  voicePaused: boolean;
  videoMuted: boolean;
  voiceMuted: boolean;
}

/**
 * Criterion S5-A4: switching between the voice as recorded and as treated,
 * twice while playing, never pauses, stalls or moves playback, and the two
 * sounds stay together.
 */
test("before and after swap without interrupting playback", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await openWithTreatedVoice(page, SECONDS);

  const video = page.locator("video");
  await expect(video).toBeVisible({ timeout: 20_000 });
  await page.getByRole("tab", { name: PT.tools.audio }).click();
  await expect(page.getByRole("meter", { name: PT.audio.meter.label })).toBeVisible();
  const voice = page.getByTestId("voice");
  await expect(voice).toBeAttached();

  // Started by a click, as a person does.
  await page.getByRole("button", { name: PT.player.play }).click();
  await expect
    .poll(() => video.evaluate((element: HTMLVideoElement) => element.currentTime))
    .toBeGreaterThan(0.5);

  // From here on, what each element does and where both are, every frame.
  await page.evaluate(() => {
    const picture = document.querySelector("video");
    const sound = document.querySelector<HTMLAudioElement>('[data-testid="voice"]');
    if (picture === null || sound === null) throw new Error("no media elements");
    const probe = {
      events: [] as string[],
      samples: [] as Sample[],
      running: true,
      voiceSeeks: 0,
    };
    for (const [name, element] of [
      ["video", picture],
      ["voice", sound],
    ] as const) {
      for (const type of ["pause", "waiting", "stalled", "emptied", "abort", "ended"]) {
        element.addEventListener(type, () => probe.events.push(`${name}:${type}`));
      }
    }
    picture.addEventListener("seeking", () => probe.events.push("video:seeking"));
    // The voice is put back when it drifts: counted apart, it is not a stop.
    sound.addEventListener("seeking", () => (probe.voiceSeeks += 1));
    const sample = (): void => {
      probe.samples.push({
        at: performance.now(),
        video: picture.currentTime,
        voice: sound.currentTime,
        videoPaused: picture.paused,
        voicePaused: sound.paused,
        videoMuted: picture.muted,
        voiceMuted: sound.muted,
      });
      if (probe.running) requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
    Object.assign(window, { __bypassProbe: probe });
  });

  await page.waitForTimeout(300);
  await page.getByRole("button", { name: PT.audio.before }).click();
  await page.waitForTimeout(800);
  await page.getByRole("button", { name: PT.audio.after }).click();
  await page.waitForTimeout(800);

  const probe = await page.evaluate(() => {
    const { __bypassProbe: probe } = window as unknown as {
      __bypassProbe: {
        events: string[];
        samples: Sample[];
        running: boolean;
        voiceSeeks: number;
      };
    };
    probe.running = false;
    return { events: probe.events, samples: probe.samples, voiceSeeks: probe.voiceSeeks };
  });
  const { samples, events, voiceSeeks } = probe;
  const first = samples[0];
  const last = samples.at(-1);
  if (first === undefined || last === undefined) throw new Error("no samples");

  let largestStep = 0;
  let backwards = 0;
  let largestDrift = 0;
  for (let index = 1; index < samples.length; index += 1) {
    const previous = samples[index - 1];
    const current = samples[index];
    if (previous === undefined || current === undefined) continue;
    const step = current.video - previous.video;
    largestStep = Math.max(largestStep, step);
    if (step < 0) backwards += 1;
    largestDrift = Math.max(largestDrift, Math.abs(current.voice - current.video));
  }
  const elapsed = (last.at - first.at) / 1000;
  const advanced = last.video - first.video;
  const heardBefore = samples.some((sample) => !sample.videoMuted && sample.voiceMuted);
  const result = {
    samples: samples.length,
    elapsedS: elapsed,
    advancedS: advanced,
    largestStepS: largestStep,
    backwards,
    largestDriftS: largestDrift,
    // Voice minus picture, on average: a steady offset, not jitter.
    meanDriftS:
      samples.reduce((sum, sample) => sum + sample.voice - sample.video, 0) / samples.length,
    voiceSeeks,
    paused: samples.filter((sample) => sample.videoPaused || sample.voicePaused).length,
    events,
    heardBefore,
    endsTreated: last.videoMuted && !last.voiceMuted,
  };
  const report = process.env.PARECEREDIT_BYPASS_REPORT;
  if (report !== undefined) writeFileSync(report, JSON.stringify(result));

  expect(result.paused).toBe(0);
  expect(events).toEqual([]);
  expect(backwards).toBe(0);
  // No jump: one frame of the animation is well under 0.2 s of media.
  expect(largestStep).toBeLessThan(0.2);
  expect(advanced).toBeGreaterThan(elapsed * 0.8);
  expect(largestDrift).toBeLessThan(0.1);
  // The drift was taken back by the speed, not by seeks that would be heard.
  expect(voiceSeeks).toBe(0);
  expect(heardBefore).toBe(true);
  expect(result.endsTreated).toBe(true);
  expect(errors).toEqual([]);
});
