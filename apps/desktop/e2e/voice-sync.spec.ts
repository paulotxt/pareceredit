import { writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

/**
 * The proof of ADR 0027, item 6, run before the code of the voice of the
 * sequence: how far the treated voice is from the picture from the 3rd
 * frame on after playback starts, with the drift correction of the player
 * of one video as it is (a copy of its loop: 10 frames averaged, ±15 ms
 * left alone, at most 5 % faster or slower, a seek past 250 ms).
 *
 * Four ways are measured, four times each: the voice loaded and parked on
 * the entry, started by the `play` of the picture (what a stage that waits
 * does at a seam), with or without a start `lead` seconds ahead of the
 * picture to make up for its start-up, and with the correction aiming at
 * the `currentTime` of the picture (the player of one video) or at the
 * `mediaTime` of the frame shown (what S14-A4 measures).
 *
 * Run only on purpose: `SPIKE=1 pnpm e2e voice-sync`. The result goes to
 * logs/s14-voice-spike.json.
 */
test.skip(process.env.SPIKE !== "1", "a proof run on purpose, not a test");
test.use({ launchOptions: { args: ["--autoplay-policy=no-user-gesture-required"] } });

interface Run {
  lead: number;
  /** What the correction aims at: the time of the element, or of the frame shown. */
  reference: "currentTime" | "mediaTime";
  /** Voice minus picture, in seconds, from the 3rd frame on. */
  gaps: number[];
}

test("the voice follows the picture from the 3rd frame on", async ({ page }) => {
  test.setTimeout(180_000);
  await page.goto("about:blank");
  const runs = await page.evaluate(async (): Promise<Run[]> => {
    // A picture of 4 s at 30 fps, recorded from a canvas.
    const video = await new Promise<string>((resolve) => {
      const canvas = document.createElement("canvas");
      canvas.width = 320;
      canvas.height = 180;
      const paint = canvas.getContext("2d");
      const recorder = new MediaRecorder(canvas.captureStream(30), {
        mimeType: "video/webm;codecs=vp8",
      });
      const chunks: Blob[] = [];
      recorder.ondataavailable = (event) => chunks.push(event.data);
      recorder.onstop = () =>
        resolve(URL.createObjectURL(new Blob(chunks, { type: "video/webm" })));
      let frame = 0;
      const draw = (): void => {
        if (paint !== null) {
          paint.fillStyle = `rgb(${(frame * 7) % 255} 80 80)`;
          paint.fillRect(0, 0, 320, 180);
        }
        frame += 1;
        if (frame < 120) setTimeout(draw, 1000 / 30);
        else recorder.stop();
      };
      recorder.start();
      draw();
    });
    // A voice of 4 s: a WAV of a quiet tone, 48 kHz mono.
    const rate = 48_000;
    const samples = rate * 4;
    const wav = new DataView(new ArrayBuffer(44 + samples * 2));
    const text = (at: number, value: string): void => {
      for (let index = 0; index < value.length; index += 1)
        wav.setUint8(at + index, value.charCodeAt(index));
    };
    text(0, "RIFF");
    wav.setUint32(4, 36 + samples * 2, true);
    text(8, "WAVEfmt ");
    wav.setUint32(16, 16, true);
    wav.setUint16(20, 1, true);
    wav.setUint16(22, 1, true);
    wav.setUint32(24, rate, true);
    wav.setUint32(28, rate * 2, true);
    wav.setUint16(32, 2, true);
    wav.setUint16(34, 16, true);
    text(36, "data");
    wav.setUint32(40, samples * 2, true);
    for (let index = 0; index < samples; index += 1)
      wav.setInt16(
        44 + index * 2,
        Math.round(Math.sin((index * 2 * Math.PI * 440) / rate) * 2000),
        true,
      );
    const voice = URL.createObjectURL(new Blob([wav.buffer], { type: "audio/wav" }));

    const once = (element: HTMLMediaElement, name: string): Promise<void> =>
      new Promise((resolve) => element.addEventListener(name, () => resolve(), { once: true }));
    const results: Run[] = [];
    const ways: [number, "currentTime" | "mediaTime"][] = [];
    for (const lead of [0, 0.05])
      for (const reference of ["currentTime", "mediaTime"] as const)
        for (let time = 0; time < 4; time += 1) ways.push([lead, reference]);
    for (const [lead, reference] of ways) {
      const picture = document.createElement("video");
      const sound = document.createElement("audio");
      picture.volume = 0;
      sound.volume = 0;
      picture.src = video;
      sound.src = voice;
      document.body.append(picture, sound);
      await Promise.all([once(picture, "loadeddata"), once(sound, "canplaythrough")]);
      // Parked on the entry, as a stage that waits.
      picture.currentTime = 0.5;
      sound.currentTime = 0.5;
      await Promise.all([once(picture, "seeked"), once(sound, "seeked")]);
      // The loop of the player of one video, copied.
      const drifts: number[] = [];
      const gaps: number[] = [];
      let frames = 0;
      const done = new Promise<void>((resolve) => {
        const check = (_now: number, metadata: VideoFrameCallbackMetadata): void => {
          frames += 1;
          if (frames >= 3) gaps.push(sound.currentTime - metadata.mediaTime);
          if (!picture.paused && !picture.seeking && !sound.seeking && !sound.paused) {
            const aim = reference === "mediaTime" ? metadata.mediaTime : picture.currentTime;
            drifts.push(sound.currentTime - aim);
            if (drifts.length > 10) drifts.shift();
            const drift = drifts.reduce((sum, value) => sum + value, 0) / drifts.length;
            if (drifts.length >= 10) {
              if (Math.abs(drift) > 0.25) {
                drifts.length = 0;
                sound.currentTime = aim;
              } else if (Math.abs(drift) <= 0.015) sound.playbackRate = 1;
              else sound.playbackRate = 1 - Math.min(0.05, Math.max(-0.05, drift * 2));
            }
          }
          if (frames < 75) picture.requestVideoFrameCallback(check);
          else resolve();
        };
        picture.requestVideoFrameCallback(check);
      });
      sound.currentTime = 0.5 + lead;
      void sound.play();
      void picture.play();
      await done;
      picture.pause();
      sound.pause();
      picture.remove();
      sound.remove();
      results.push({ lead, reference, gaps });
    }
    return results;
  });

  const frame = 1 / 30;
  const summary = runs.map(({ lead, reference, gaps }) => {
    const sorted = gaps.map(Math.abs).sort((a, b) => a - b);
    return {
      lead,
      reference,
      samples: gaps.length,
      firstGapMs: Math.round((gaps[0] ?? 0) * 1000),
      medianMs: Math.round((sorted[Math.floor(sorted.length / 2)] ?? 0) * 1000),
      worstMs: Math.round((sorted.at(-1) ?? 0) * 1000),
      withinFrame: gaps.filter((gap) => Math.abs(gap) <= frame).length / Math.max(1, gaps.length),
    };
  });
  writeFileSync("../../logs/s14-voice-spike.json", JSON.stringify({ summary, runs }, null, 2));
  expect(summary).toHaveLength(16);
});
