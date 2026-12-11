import { readFileSync, writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

import { openWithTreatedVoice } from "./treated-voice";

const PT = JSON.parse(
  readFileSync(new URL("../src/i18n/locales/pt-BR.json", import.meta.url), "utf8"),
) as { player: { play: string } };

const SECONDS = 8;
/** Accepted cuts, in milliseconds of the source. */
const CUTS = [
  [1500, 2300],
  [3500, 4400],
  [5500, 6200],
] as const;
/** After a jump, the voice has this long to settle before drift counts. */
const SETTLE_S = 0.3;

interface Sample {
  at: number;
  video: number;
  voice: number;
  voicePaused: boolean;
  voiceSeeking: boolean;
}

/**
 * The treated voice across cuts (Sprint 5 audit, item 5): each jump of the
 * picture over a cut takes the voice along, the voice never stops, and once
 * settled it stays within 0.1 s of the picture, as in S5-A4.
 */
test("the treated voice follows the picture over every cut", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await openWithTreatedVoice(page, SECONDS, CUTS);

  const video = page.locator("video");
  await expect(video).toBeVisible({ timeout: 20_000 });
  const voice = page.getByTestId("voice");
  await expect(voice).toBeAttached();

  await page.evaluate(() => {
    const picture = document.querySelector("video");
    const sound = document.querySelector<HTMLAudioElement>('[data-testid="voice"]');
    if (picture === null || sound === null) throw new Error("no media elements");
    const probe = {
      events: [] as { type: string; at: number }[],
      samples: [] as Sample[],
      running: true,
    };
    for (const type of ["pause", "waiting", "stalled", "emptied", "abort"]) {
      sound.addEventListener(type, () => probe.events.push({ type, at: performance.now() }));
    }
    const sample = (): void => {
      probe.samples.push({
        at: performance.now(),
        video: picture.currentTime,
        voice: sound.currentTime,
        voicePaused: sound.paused,
        voiceSeeking: sound.seeking,
      });
      if (probe.running) requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
    Object.assign(window, { __voiceCutsProbe: probe });
  });

  await page.getByRole("button", { name: PT.player.play }).click();
  // Past the last cut, with time to settle after it.
  await expect
    .poll(() => video.evaluate((element: HTMLVideoElement) => element.currentTime), {
      timeout: 20_000,
    })
    .toBeGreaterThan(CUTS[2][1] / 1000 + 0.8);

  const { samples, events } = await page.evaluate(() => {
    const { __voiceCutsProbe: probe } = window as unknown as {
      __voiceCutsProbe: {
        events: { type: string; at: number }[];
        samples: Sample[];
        running: boolean;
      };
    };
    probe.running = false;
    return { events: probe.events, samples: probe.samples };
  });

  // Jumps: the picture moving forward by more than 0.3 s in one frame.
  const jumps: number[] = [];
  for (let index = 1; index < samples.length; index += 1) {
    const previous = samples[index - 1];
    const current = samples[index];
    if (previous !== undefined && current !== undefined && current.video - previous.video > 0.3)
      jumps.push(index);
  }
  const insideCut = samples.filter((sample) =>
    CUTS.some(
      ([start, end]) => sample.video > start / 1000 + 0.05 && sample.video < end / 1000 - 0.05,
    ),
  ).length;
  // Drift once settled: from SETTLE_S after each jump to the next jump.
  const settledDrift = jumps.map((jump, order) => {
    const from = samples[jump];
    const until = jumps[order + 1] ?? samples.length;
    if (from === undefined) return Infinity;
    let largest = 0;
    for (let index = jump; index < until; index += 1) {
      const sample = samples[index];
      if (sample === undefined || (sample.at - from.at) / 1000 < SETTLE_S) continue;
      largest = Math.max(largest, Math.abs(sample.voice - sample.video));
    }
    return largest;
  });
  // Playing from the first sample where the picture moved.
  const startIndex = samples.findIndex(
    (sample, index) => index > 0 && sample.video > (samples[0]?.video ?? 0),
  );
  const started = samples[startIndex]?.at ?? Infinity;
  // A seek of the voice waits for its data: allowed at the start and right
  // after each jump, which is a seek anyway; anywhere else it is a stop.
  const windows = [started, ...jumps.map((jump) => samples[jump]?.at ?? Infinity)];
  const stops = events.filter(
    (event) =>
      event.type !== "waiting" ||
      !windows.some((at) => event.at >= at - 50 && event.at <= at + SETTLE_S * 1000),
  );
  const result = {
    samples: samples.length,
    jumps: jumps.length,
    insideCut,
    settledDriftS: settledDrift,
    voicePausedWhilePlaying: samples.filter(
      (sample, index) => index > startIndex + 1 && sample.voicePaused,
    ).length,
    waitingAtSeeks: events.length - stops.length,
    stops: stops.map((event) => event.type),
  };
  const report = process.env.PARECEREDIT_VOICE_CUTS_REPORT;
  if (report !== undefined) writeFileSync(report, JSON.stringify(result));

  expect(result.jumps).toBe(CUTS.length);
  expect(insideCut).toBe(0);
  for (const drift of settledDrift) expect(drift).toBeLessThan(0.1);
  expect(result.voicePausedWhilePlaying).toBe(0);
  expect(result.stops).toEqual([]);
  expect(errors).toEqual([]);
});
