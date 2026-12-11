import { readFileSync, writeFileSync } from "node:fs";

import { expect, test, type Page } from "@playwright/test";

const PT = JSON.parse(
  readFileSync(new URL("../src/i18n/locales/pt-BR.json", import.meta.url), "utf8"),
) as {
  player: { play: string };
  tools: { audio: string };
  audio: { before: string; after: string; meter: { label: string } };
};

const SECONDS = 6;

/**
 * Simulates the Rust side with one asset whose proxy is a video recorded
 * here from a canvas, and the voice chain on with its treated voice ready:
 * a tone made here as a WAV file.
 */
async function openWithTreatedVoice(page: Page): Promise<void> {
  await page.addInitScript((seconds) => {
    const proxy = new Promise<string>((resolve) => {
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
          paint.fillStyle = `rgb(40 ${40 + (frame % 60)} 40)`;
          paint.fillRect(0, 0, 320, 180);
        }
        frame += 1;
        if (frame < seconds * 30) setTimeout(draw, 1000 / 30);
        else recorder.stop();
      };
      recorder.start();
      draw();
    });

    // The treated voice: a 220 Hz tone, 48 kHz mono, 16 bits.
    const rate = 48_000;
    const samples = rate * seconds;
    const wav = new DataView(new ArrayBuffer(44 + samples * 2));
    const text = (offset: number, value: string): void => {
      for (let index = 0; index < value.length; index += 1)
        wav.setUint8(offset + index, value.charCodeAt(index));
    };
    text(0, "RIFF");
    wav.setUint32(4, 36 + samples * 2, true);
    text(8, "WAVE");
    text(12, "fmt ");
    wav.setUint32(16, 16, true);
    wav.setUint16(20, 1, true);
    wav.setUint16(22, 1, true);
    wav.setUint32(24, rate, true);
    wav.setUint32(28, rate * 2, true);
    wav.setUint16(32, 2, true);
    wav.setUint16(34, 16, true);
    text(36, "data");
    wav.setUint32(40, samples * 2, true);
    for (let index = 0; index < samples; index += 1) {
      wav.setInt16(
        44 + index * 2,
        Math.round(8000 * Math.sin((2 * Math.PI * 220 * index) / rate)),
        true,
      );
    }
    const voiceUrl = URL.createObjectURL(new Blob([wav.buffer], { type: "audio/wav" }));
    const points = seconds * 10;

    const asset = (proxyUrl: string) => ({
      id: 1,
      fileName: "entrevista.mp4",
      originalPath: "C:\\vídeos\\entrevista.mp4",
      missing: false,
      sizeKib: 2048,
      durationMs: seconds * 1000,
      container: "mp4",
      videoCodec: "h264",
      width: 1920,
      height: 1080,
      frameRate: [30, 1],
      audio: [{ codec: "aac", sampleRate: 48_000, channels: 1, language: null }],
      voiceTrack: 0,
      vfr: false,
      hdr: null,
      rotation: 0,
      mixedSampleRates: false,
      inOnedrive: false,
      proxyUrl,
      proxyFrameRate: [30, 1],
      sprite: null,
      analysed: true,
    });
    let nextCallback = 1;
    const answers: Record<string, () => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: () => null,
      current_project: async () => ({
        id: "p1",
        name: "Áudio",
        path: "C:\\p\\audio.autoedit",
        assets: [asset(await proxy)],
      }),
      tasks_snapshot: () => [],
      transcript_view: () => ({ assetId: 1, model: null, words: [] }),
      captions_view: () => ({
        assetId: 1,
        revision: 1,
        template: null,
        blocks: [],
        scene: null,
        width: 1920,
        height: 1080,
        frameRate: [30, 1],
        keptFrames: [],
      }),
      audio_view: () => ({
        assetId: 1,
        hasAudio: true,
        chain: { preset: "podcast", denoiseDb: 20, targetLufs: null },
        targetLufs: -16,
        preview: {
          url: voiceUrl,
          gainDb: 6,
          beforeLufs: -22,
          afterLufs: -16,
          before: Array.from({ length: points }, () => -22),
          after: Array.from({ length: points }, () => -16),
          stepMs: 100,
        },
      }),
      caption_fonts: () => [],
      recent_projects: () => [],
      "plugin:event|listen": () => 0,
      edit_view: () => ({
        assetId: 1,
        revision: 1,
        operations: [],
        sourceDurationMs: seconds * 1000,
        outputDurationMs: seconds * 1000,
        undo: null,
        redo: null,
      }),
      waveform_window: () => ({ peaksPerKilosecond: 1000, startMs: 0, peaks: [] }),
    };
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: () => nextCallback++,
        unregisterCallback: () => undefined,
        invoke: (command: string) => {
          const answer = answers[command];
          return answer === undefined
            ? Promise.reject(new Error(`command not simulated: ${command}`))
            : Promise.resolve(answer());
        },
      },
    });
  }, SECONDS);
  await page.goto("/");
}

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
  await openWithTreatedVoice(page);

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
